// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production-linked integration tests for `#55` (`LOOT.2`, `LOOT.4`):
//! - `LOOT.2`: `CMSG_LOOT_UNIT` enforces C++ `Player::isAllowedToLoot`
//!   (`HasPendingBind`, `ROUND_ROBIN`, `GROUP_LOOT` over-threshold / FFA items)
//!   before interrupting casts or emitting `SMSG_LOOT_RESPONSE`.
//! - `LOOT.4`: `CMSG_LOOT_ITEM` (`Player::StoreLootItem` +
//!   `HandleAutostoreLootItemOpcode`) executes guild news (`GUILD_NEWS_ITEM_LOOTED`),
//!   criteria (`LootItem`, `GetLootByType`, `LootAnyItem`), `ApplyItemLootedSpell`
//!   (respecting `ITEM_FLAG_LEGACY`), and `PROC_FLAG_LOOTED` procs in production
//!   WITHOUT `cfg(test)` or `test-fixtures`.

use std::sync::{Arc, Mutex};

use wow_constants::item::{
    InventoryType, ItemBondingType, ItemClass, ItemFlags, ItemFlags3, ItemSpelltriggerType,
};
use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::item::{
    ItemEffectEntry, ItemEffectStore, ItemRandomPropertyTemplateEntry, ItemRecord,
    ItemSparseTemplateEntry, ItemStatsStore, ItemStore,
};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
use wow_data::spell::{
    PROC_FLAG_LOOTED_LIKE_CPP, PROC_SPELL_TYPE_MASK_ALL_LIKE_CPP, SpellEffectInfo, SpellInfo,
    SpellProcEntryLikeCpp, SpellProcStoreLikeCpp,
};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    CurrencyTypesStore, DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, MapEntry, MapStore,
    SpellCastCostStoreLikeCpp, SpellCategoryStore, SpellChainStoreLikeCpp, SpellClassOptionsStore,
    SpellGroupStackRuleStoreLikeCpp, SpellGroupStoreLikeCpp, SpellXSpellVisualStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, Creature, MapObjectRecord, Player, RepresentedPendingBind,
};
use wow_loot::{
    CreatureLoot, LOOT_METHOD_GROUP_LIKE_CPP, LOOT_METHOD_ROUND_ROBIN_LIKE_CPP, LootEntry,
    LootEntryFlags,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::loot::LOOT_TYPE_CORPSE_LIKE_CPP;
use wow_persistence::{
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, PlayerInventoryPersistencePortLikeCpp,
    PlayerInventoryPersistenceRequestLikeCpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_character::CharacterLoginHostLikeCpp;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_loot::{
    GUILD_NEWS_ITEM_LOOTED_LIKE_CPP, RepresentedGuildNewsItemLootedEvent,
    RepresentedStoreLootItemCriteriaEvent,
};
use wow_world_loot_ops::LootSessionHostLikeCpp;

const EPIC_LOOTED_ITEM_ID: u32 = 50_001;
const EPIC_LOW_ILVL_ITEM_ID: u32 = 50_002;
const EPIC_DONT_DISPLAY_ITEM_ID: u32 = 50_003;
const LEGACY_ON_LOOTED_ITEM_ID: u32 = 50_004;

const ON_LOOTED_BUFF_SPELL_ID: i32 = 91_001;
const PROC_SOURCE_AURA_SPELL_ID: i32 = 91_002;
const PROC_TRIGGERED_BUFF_SPELL_ID: i32 = 91_003;

struct AcceptInventoryPersistencePort;

impl PlayerInventoryPersistencePortLikeCpp for AcceptInventoryPersistencePort {
    fn persist_inventory_mutation_like_cpp(
        &self,
        _request: PlayerInventoryPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

fn sparse_template(flags0: u32, flags2: u32) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [flags0, 0, flags2, 0],
        bag_family: 0,
        start_quest_id: 0,
        stackable: 1,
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
        bonding: ItemBondingType::None as u8,
        container_slots: 0,
        inventory_type: InventoryType::NonEquip as i8,
    }
}

fn item_record(id: u32) -> ItemRecord {
    ItemRecord {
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
    }
}

fn aura_spell_info(spell_id: i32, aura_type: i32, trigger_spell: i32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: SPELL_EFFECT_APPLY_AURA,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: Some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: SPELL_EFFECT_APPLY_AURA,
            effect_aura: aura_type,
            effect_trigger_spell: trigger_spell,
            ..Default::default()
        }],
    }
}

fn loot_unit_packet(unit: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&unit);
    pkt.reset_read();
    pkt
}

fn loot_item_packet(loot_obj: ObjectGuid, loot_list_id: u8) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(1);
    pkt.write_packed_guid(&loot_obj);
    pkt.write_uint8(loot_list_id);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

fn test_loot_object_guid(counter: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::LootObject, 0, 1, 0, 0, 0, counter)
}

struct LootParityFixture {
    session: WorldSession,
    catalogs: SessionHandlerCatalogsLikeCpp,
    manager: Arc<Mutex<MapManager>>,
    send_rx: flume::Receiver<Vec<u8>>,
    player_guid: ObjectGuid,
    creature_guid: ObjectGuid,
}

impl LootParityFixture {
    fn new(guild_id: u64, install_proc_aura: bool) -> Self {
        let (_packet_tx, packet_rx) = flume::bounded(16);
        let (send_tx, send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            42,
            "LootTester".into(),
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

        let player_guid = ObjectGuid::create_player(1, 7001);
        let creature_guid =
            ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 1234, 7002);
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
            player.unit_mut().set_level(80);
            player.unit_mut().set_race(1);
            player.unit_mut().set_class(1);
            player.set_inventory_slot_count(16);
            player
                .inventory_runtime_mut_like_cpp()
                .set_equipment_inventory_authority_complete_like_cpp(true);
            player.set_currencies_loaded_like_cpp(true);
            if guild_id != 0 {
                player.set_guild_id_like_cpp(guild_id);
            }
            if install_proc_aura {
                player
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                        spell_id: PROC_SOURCE_AURA_SPELL_ID,
                        difficulty_id: 0,
                        caster_guid: player_guid,
                        slot: 0,
                        duration_total: 60_000,
                        duration_remaining: 60_000,
                        stack_count: 1,
                        aura_flags: 0x01,
                        effect_mask: 0x01,
                        aura_interrupt_flags: 0,
                        aura_interrupt_flags2: 0,
                        represented_effect: None,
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

            let mut creature = Creature::new(false);
            creature
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(creature_guid);
            creature.unit_mut().world_mut().set_map(0, 0).unwrap();
            creature
                .unit_mut()
                .world_mut()
                .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
            creature.unit_mut().world_mut().object_mut().add_to_world();
            creature.unit_mut().set_death_state(DeathState::Corpse);
            creature.unit_mut().set_health(0);
            creature.set_ai_identity_runtime(1234, 14, 0, 0);
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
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
        CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
            .set_player_inventory_persistence_port_like_cpp(Arc::new(
                AcceptInventoryPersistencePort,
            ));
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
            (1u32, ON_LOOTED_BUFF_SPELL_ID, 4i32, 0i32),
            (
                2,
                PROC_SOURCE_AURA_SPELL_ID,
                42, // SPELL_AURA_PROC_TRIGGER_SPELL
                PROC_TRIGGERED_BUFF_SPELL_ID,
            ),
            (3, PROC_TRIGGERED_BUFF_SPELL_ID, 4, 0),
        ];
        let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store(
            specs.iter().map(|(_, sid, ..)| (*sid as u32, 0)),
        );
        let mut categories = Vec::new();
        let mut miscs = Vec::new();
        let mut effects = Vec::new();
        for (idx, sid, aura_type, trigger_spell) in specs {
            spell_store.insert(sid, aura_spell_info(sid, aura_type, trigger_spell));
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
                attributes: [0; 15],
                difficulty_id: 0,
                casting_time_index: 0,
                spell_id: sid as u32,
                ..Default::default()
            });
            effects.push(SpellEffectDb2Entry {
                id: idx,
                difficulty_id: 0,
                effect_index: 0,
                effect: SPELL_EFFECT_APPLY_AURA,
                effect_amplitude: 0.0,
                effect_attributes: 0,
                effect_aura: aura_type as i16,
                effect_aura_period: 0,
                effect_base_points: 0,
                effect_bonus_coefficient: 0.0,
                effect_chain_amplitude: 0.0,
                effect_chain_targets: 0,
                effect_die_sides: 0,
                effect_item_type: 0,
                effect_mechanic: 0,
                effect_points_per_resource: 0.0,
                effect_pos_facing: 0.0,
                effect_real_points_per_level: 0.0,
                effect_trigger_spell: trigger_spell,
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
        }
        let effective = EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries(effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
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
        let mut proc_store = SpellProcStoreLikeCpp::default();
        proc_store.proc_entries_by_spell_and_difficulty.insert(
            wow_data::spell::SpellProcKeyLikeCpp {
                spell_id: PROC_SOURCE_AURA_SPELL_ID as u32,
                difficulty: 0,
            },
            SpellProcEntryLikeCpp {
                school_mask: 0,
                spell_family_name: 0,
                spell_family_mask: [0; 4],
                proc_flags: [PROC_FLAG_LOOTED_LIKE_CPP, 0],
                spell_type_mask: PROC_SPELL_TYPE_MASK_ALL_LIKE_CPP,
                spell_phase_mask: 0,
                hit_mask: 0,
                attributes_mask: 0,
                disable_effects_mask: 0,
                procs_per_minute: 0.0,
                chance: 100.0,
                cooldown_ms: 0,
                charges: 0,
            },
        );
        session.set_spell_proc_store(Arc::new(proc_store));
        assert!(wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true));

        session.set_item_store(Arc::new(ItemStore::from_records([
            item_record(EPIC_LOOTED_ITEM_ID),
            item_record(EPIC_LOW_ILVL_ITEM_ID),
            item_record(EPIC_DONT_DISPLAY_ITEM_ID),
            item_record(LEGACY_ON_LOOTED_ITEM_ID),
        ])));
        session.set_item_stats_store(Arc::new(
            ItemStatsStore::from_sparse_and_random_property_templates(
                [
                    (EPIC_LOOTED_ITEM_ID, sparse_template(0, 0)),
                    (EPIC_LOW_ILVL_ITEM_ID, sparse_template(0, 0)),
                    (
                        EPIC_DONT_DISPLAY_ITEM_ID,
                        sparse_template(0, ItemFlags3::DontDisplayInGuildNews as u32),
                    ),
                    (
                        LEGACY_ON_LOOTED_ITEM_ID,
                        sparse_template(ItemFlags::LEGACY.bits() as u32, 0),
                    ),
                ],
                [
                    (
                        EPIC_LOOTED_ITEM_ID,
                        ItemRandomPropertyTemplateEntry {
                            item_level: 353,
                            quality: 4, // EPIC
                            inventory_type: InventoryType::NonEquip as i8,
                        },
                    ),
                    (
                        EPIC_LOW_ILVL_ITEM_ID,
                        ItemRandomPropertyTemplateEntry {
                            item_level: 352, // below MinNewsItemLevel (353)
                            quality: 4,
                            inventory_type: InventoryType::NonEquip as i8,
                        },
                    ),
                    (
                        EPIC_DONT_DISPLAY_ITEM_ID,
                        ItemRandomPropertyTemplateEntry {
                            item_level: 380,
                            quality: 5, // LEGENDARY but flagged DontDisplayInGuildNews
                            inventory_type: InventoryType::NonEquip as i8,
                        },
                    ),
                    (
                        LEGACY_ON_LOOTED_ITEM_ID,
                        ItemRandomPropertyTemplateEntry {
                            item_level: 200,
                            quality: 3,
                            inventory_type: InventoryType::NonEquip as i8,
                        },
                    ),
                ],
            ),
        ));
        session.set_item_effect_store(Arc::new(ItemEffectStore::from_entries([
            ItemEffectEntry {
                id: 1,
                legacy_slot_index: 0,
                trigger_type: ItemSpelltriggerType::OnLooted as i8,
                charges: 0,
                cooldown_msec: -1,
                category_cooldown_msec: -1,
                spell_category_id: 0,
                spell_id: ON_LOOTED_BUFF_SPELL_ID,
                chr_specialization_id: 0,
                parent_item_id: EPIC_LOOTED_ITEM_ID,
            },
            ItemEffectEntry {
                id: 2,
                legacy_slot_index: 0,
                trigger_type: ItemSpelltriggerType::OnLooted as i8,
                charges: 0,
                cooldown_msec: -1,
                category_cooldown_msec: -1,
                spell_category_id: 0,
                spell_id: ON_LOOTED_BUFF_SPELL_ID,
                chr_specialization_id: 0,
                parent_item_id: LEGACY_ON_LOOTED_ITEM_ID,
            },
        ])));

        Self {
            session,
            catalogs: SessionHandlerCatalogsLikeCpp::default(),
            manager,
            send_rx,
            player_guid,
            creature_guid,
        }
    }

    fn spawn_corpse_with_loot(&self, counter: i64, loot: CreatureLoot) -> ObjectGuid {
        let creature_guid =
            ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 1234, counter);
        let mut mgr = self.manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap();
        let mut creature = Creature::new(false);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(creature_guid);
        creature.unit_mut().world_mut().set_map(0, 0).unwrap();
        creature
            .unit_mut()
            .world_mut()
            .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
        creature.unit_mut().world_mut().object_mut().add_to_world();
        creature.unit_mut().set_death_state(DeathState::Corpse);
        creature.unit_mut().set_health(0);
        creature.set_ai_identity_runtime(1234, 14, 0, 0);
        let _ = creature
            .loot_authority_like_cpp()
            .initialize_shared_like_cpp(loot);
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
            .unwrap();
        creature_guid
    }

    fn install_creature_loot(&self, loot: CreatureLoot) {
        let mut mgr = self.manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap();
        let creature = map
            .map_mut()
            .get_typed_creature_mut(self.creature_guid)
            .unwrap();
        let _ = creature
            .loot_authority_like_cpp()
            .initialize_shared_like_cpp(loot);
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

    async fn dispatch(&mut self, opcode: ClientOpcodes, pkt: WorldPacket) -> Vec<ServerOpcodes> {
        while self.send_rx.try_recv().is_ok() {}
        let entry = registered_handler_entries_like_cpp()
            .find(|e| e.opcode == opcode)
            .unwrap_or_else(|| panic!("{opcode:?} must be registered"));
        (entry.handler)(&mut self.session, &self.catalogs, pkt).await;
        let mut ops = Vec::new();
        while let Ok(bytes) = self.send_rx.try_recv() {
            if let Some(op) = WorldPacket::from_bytes(&bytes).server_opcode() {
                ops.push(op);
            }
        }
        ops
    }
}

fn loot_entry(
    loot_list_id: u8,
    item_id: u32,
    allowed_looters: Vec<ObjectGuid>,
    flags: LootEntryFlags,
) -> LootEntry {
    LootEntry {
        loot_list_id,
        item_id,
        quantity: 1,
        random_properties_id: 0,
        random_properties_seed: 0,
        item_context: 0,
        flags,
        allowed_looters,
        roll_winner: ObjectGuid::EMPTY,
        ffa_looted_by: Vec::new(),
        taken: false,
    }
}

#[tokio::test]
async fn loot_unit_enforces_cpp_is_allowed_to_loot_pending_bind_and_round_robin_gates() {
    let mut fx = LootParityFixture::new(0, false);
    let other_player = ObjectGuid::create_player(1, 7099);
    let loot_obj = test_loot_object_guid(7002);

    // 1. Round-robin corpse assigned to another player with only under-threshold follow_loot_rules item:
    //    player_guid is in allowed_looters, yet C++ Player::isAllowedToLoot rejects them.
    fx.install_creature_loot(CreatureLoot {
        loot_guid: loot_obj,
        coins: 100,
        unlooted_count: 2,
        loot_type: LOOT_TYPE_CORPSE_LIKE_CPP,
        dungeon_encounter_id: 0,
        loot_method: LOOT_METHOD_ROUND_ROBIN_LIKE_CPP,
        loot_master: ObjectGuid::EMPTY,
        round_robin_player: other_player,
        player_ffa_items: Vec::new(),
        players_looting: Vec::new(),
        allowed_looters: vec![other_player, fx.player_guid],
        items: vec![loot_entry(
            0,
            EPIC_LOW_ILVL_ITEM_ID,
            vec![other_player, fx.player_guid],
            LootEntryFlags {
                follow_loot_rules: true,
                under_threshold: true,
                ..Default::default()
            },
        )],
        looted_by_player: false,
    });
    let ops = fx
        .dispatch(ClientOpcodes::LootUnit, loot_unit_packet(fx.creature_guid))
        .await;
    assert!(
        !ops.contains(&ServerOpcodes::LootResponse),
        "non-round-robin player must be denied loot open under ROUND_ROBIN: {ops:?}"
    );

    // 2. Under GROUP_LOOT with an over-threshold item (!under_threshold && !freeforall),
    //    non-round-robin player IS allowed to open (Player.cpp:17998).
    let group_loot_obj = test_loot_object_guid(7003);
    let group_corpse = fx.spawn_corpse_with_loot(
        7003,
        CreatureLoot {
            loot_guid: group_loot_obj,
            coins: 100,
            unlooted_count: 2,
            loot_type: LOOT_TYPE_CORPSE_LIKE_CPP,
            dungeon_encounter_id: 0,
            loot_method: LOOT_METHOD_GROUP_LIKE_CPP,
            loot_master: ObjectGuid::EMPTY,
            round_robin_player: other_player,
            player_ffa_items: Vec::new(),
            players_looting: Vec::new(),
            allowed_looters: vec![other_player, fx.player_guid],
            items: vec![loot_entry(
                0,
                EPIC_LOOTED_ITEM_ID,
                vec![other_player, fx.player_guid],
                LootEntryFlags {
                    follow_loot_rules: true,
                    under_threshold: false,
                    ..Default::default()
                },
            )],
            looted_by_player: false,
        },
    );
    // 2a. Pending instance bind blocks even an eligible player (Player.cpp:17968).
    fx.with_player_mut(|p| {
        p.set_pending_bind_like_cpp(RepresentedPendingBind {
            map_id: 571,
            instance_id: 99,
            completed_mask: 0,
            time_until_lock_ms: 60_000,
        });
    });
    let ops_pending_bind = fx
        .dispatch(ClientOpcodes::LootUnit, loot_unit_packet(group_corpse))
        .await;
    assert!(
        !ops_pending_bind.contains(&ServerOpcodes::LootResponse),
        "player with HasPendingBind() must not open loot: {ops_pending_bind:?}"
    );

    // 2b. Once pending bind clears, GROUP_LOOT over-threshold allows opening.
    fx.with_player_mut(|p| {
        let _ = p.take_pending_bind_like_cpp();
    });
    let ops_allowed = fx
        .dispatch(ClientOpcodes::LootUnit, loot_unit_packet(group_corpse))
        .await;
    assert!(
        ops_allowed.contains(&ServerOpcodes::LootResponse),
        "eligible player after clearing pending bind must receive LootResponse: {ops_allowed:?}"
    );
}

#[tokio::test]
async fn store_loot_item_executes_guild_news_criteria_on_looted_spell_and_proc_flag_looted() {
    let mut fx = LootParityFixture::new(77, true);
    let loot_obj = test_loot_object_guid(7002);
    fx.install_creature_loot(CreatureLoot {
        loot_guid: loot_obj,
        coins: 0,
        unlooted_count: 1,
        loot_type: LOOT_TYPE_CORPSE_LIKE_CPP,
        dungeon_encounter_id: 0,
        loot_method: 0, // FREE_FOR_ALL
        loot_master: ObjectGuid::EMPTY,
        round_robin_player: ObjectGuid::EMPTY,
        player_ffa_items: Vec::new(),
        players_looting: Vec::new(),
        allowed_looters: vec![fx.player_guid],
        items: vec![loot_entry(
            0,
            EPIC_LOOTED_ITEM_ID,
            vec![fx.player_guid],
            LootEntryFlags {
                follow_loot_rules: true,
                ..Default::default()
            },
        )],
        looted_by_player: false,
    });

    let open_ops = fx
        .dispatch(ClientOpcodes::LootUnit, loot_unit_packet(fx.creature_guid))
        .await;
    assert!(open_ops.contains(&ServerOpcodes::LootResponse));

    let loot_ops = fx
        .dispatch(ClientOpcodes::LootItem, loot_item_packet(loot_obj, 0))
        .await;
    assert!(
        loot_ops.contains(&ServerOpcodes::ItemPushResult),
        "stored loot item must emit ItemPushResult: {loot_ops:?}"
    );

    // 1. Guild news: epic item with ilvl 353 >= MinNewsItemLevel (353) emits GUILD_NEWS_ITEM_LOOTED.
    assert_eq!(
        LootSessionHostLikeCpp::loot(&fx.session)
            .represented_guild_news_item_looted_events_like_cpp(),
        &[RepresentedGuildNewsItemLootedEvent {
            guild_id: 77,
            player_guid: fx.player_guid,
            news_type: GUILD_NEWS_ITEM_LOOTED_LIKE_CPP,
            flags: 0,
            item_id: EPIC_LOOTED_ITEM_ID,
        }]
    );

    // 2. Criteria: exact C++ Player::StoreLootItem order (LootItem, GetLootByType, LootAnyItem).
    assert_eq!(
        LootSessionHostLikeCpp::loot(&fx.session)
            .represented_store_loot_item_criteria_events_like_cpp(),
        &[
            RepresentedStoreLootItemCriteriaEvent::LootItem {
                player_guid: fx.player_guid,
                item_id: EPIC_LOOTED_ITEM_ID,
                count: 1,
            },
            RepresentedStoreLootItemCriteriaEvent::GetLootByType {
                player_guid: fx.player_guid,
                item_id: EPIC_LOOTED_ITEM_ID,
                count: 1,
                loot_type: LOOT_TYPE_CORPSE_LIKE_CPP,
            },
            RepresentedStoreLootItemCriteriaEvent::LootAnyItem {
                player_guid: fx.player_guid,
                item_id: EPIC_LOOTED_ITEM_ID,
                count: 1,
            },
        ]
    );

    // 3. ApplyItemLootedSpell (ON_LOOTED_BUFF_SPELL_ID) and PROC_FLAG_LOOTED (PROC_TRIGGERED_BUFF_SPELL_ID)
    //    both executed onto the canonical Player.
    let active_spells: Vec<i32> = fx.with_player(|p| {
        p.unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .map(|a| a.spell_id)
            .collect()
    });
    assert!(
        active_spells.contains(&ON_LOOTED_BUFF_SPELL_ID),
        "ApplyItemLootedSpell must cast ITEM_SPELLTRIGGER_ON_LOOTED spell: {active_spells:?}"
    );
    assert!(
        active_spells.contains(&PROC_TRIGGERED_BUFF_SPELL_ID),
        "HandleAutostoreLootItemOpcode must trigger PROC_FLAG_LOOTED auras: {active_spells:?}"
    );
}

#[tokio::test]
async fn store_loot_item_respects_guild_news_exclusions_and_legacy_on_looted_gate() {
    let mut fx = LootParityFixture::new(77, false);
    let loot_obj = test_loot_object_guid(7002);
    fx.install_creature_loot(CreatureLoot {
        loot_guid: loot_obj,
        coins: 0,
        unlooted_count: 3,
        loot_type: LOOT_TYPE_CORPSE_LIKE_CPP,
        dungeon_encounter_id: 0,
        loot_method: 0,
        loot_master: ObjectGuid::EMPTY,
        round_robin_player: ObjectGuid::EMPTY,
        player_ffa_items: Vec::new(),
        players_looting: Vec::new(),
        allowed_looters: vec![fx.player_guid],
        items: vec![
            loot_entry(
                0,
                EPIC_LOW_ILVL_ITEM_ID,
                vec![fx.player_guid],
                LootEntryFlags {
                    follow_loot_rules: true,
                    ..Default::default()
                },
            ),
            loot_entry(
                1,
                EPIC_DONT_DISPLAY_ITEM_ID,
                vec![fx.player_guid],
                LootEntryFlags {
                    follow_loot_rules: true,
                    ..Default::default()
                },
            ),
            loot_entry(
                2,
                LEGACY_ON_LOOTED_ITEM_ID,
                vec![fx.player_guid],
                LootEntryFlags {
                    follow_loot_rules: true,
                    ..Default::default()
                },
            ),
        ],
        looted_by_player: false,
    });

    let _ = fx
        .dispatch(ClientOpcodes::LootUnit, loot_unit_packet(fx.creature_guid))
        .await;
    for slot in 0..3 {
        let ops = fx
            .dispatch(ClientOpcodes::LootItem, loot_item_packet(loot_obj, slot))
            .await;
        assert!(ops.contains(&ServerOpcodes::ItemPushResult));
    }

    // None of the 3 items qualify for guild news (ilvl 352 < 353, DontDisplayInGuildNews, rare quality).
    assert!(
        LootSessionHostLikeCpp::loot(&fx.session)
            .represented_guild_news_item_looted_events_like_cpp()
            .is_empty()
    );
    // LEGACY item must NOT cast its ITEM_SPELLTRIGGER_ON_LOOTED spell (Player.cpp:8505).
    let has_on_looted_buff = fx.with_player(|p| {
        p.unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .any(|a| a.spell_id == ON_LOOTED_BUFF_SPELL_ID)
    });
    assert!(!has_on_looted_buff);
    // All 3 items still emitted their 3 StoreLootItem criteria events (9 total).
    assert_eq!(
        LootSessionHostLikeCpp::loot(&fx.session)
            .represented_store_loot_item_criteria_events_like_cpp()
            .len(),
        9
    );
}
