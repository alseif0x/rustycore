// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.205 integration tests: Combat Melee & Equipment Mechanics Parity
//! - Parry Haste (`Unit::DealMeleeDamage`, `Unit.cpp:1475-1506`) on players, dual-wield
//!   offhand priority, and creatures (`CREATURE_FLAG_EXTRA_NO_PARRY_HASTEN` + Returning).
//! - Rear-attack creature Daze (`SPELL_DAZED = 1604`, `Unit.cpp:1517-1533`) + immunities
//!   (frontal arc, pets/guardians, vehicles, non-hit victim state, `<30` newbie curve).
//! - Live combat durability wear (`DurabilityLossChance.Damage`, aura `473`,
//!   `SPELL_ATTR3_NO_DURABILITY_LOSS`, broken-item stat/equip-spell/enchant stripping
//!   while preserving `ItemSetEff` bonuses per `Player.cpp:8234`).
//! - Live equip/unequip/swap/equipment-set/repair reconciliation for `ItemSet` bonus
//!   auras, `ITEM_SPELLTRIGGER_ON_EQUIP` equip spells, and equipped item enchantments.

use std::sync::Arc;
use std::time::Instant;

use wow_constants::creature::CreatureFlagsExtra;
use wow_constants::item::{EnchantmentSlot, InventoryType, ItemBondingType, ItemContext};
use wow_constants::{
    ClientOpcodes, DeathState, ServerOpcodes, SpellItemEnchantmentFlags, UnitState,
    WeaponAttackType,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{aura_types, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, ItemEffectEntry, ItemEffectStore, ItemRecord, ItemSetEntry,
    ItemSetSpellEntry, ItemSetSpellStore, ItemSetStore, ItemSparseTemplateEntry, ItemStatsStore,
    ItemStore, SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesStore,
    SpellClassOptionsStore, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store,
    SpellInfo, SpellInterruptsStore, SpellItemEnchantmentEntry, SpellItemEnchantmentStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, Creature, CreatureAiState, EQUIPMENT_SLOT_CHEST,
    EQUIPMENT_SLOT_HANDS, EQUIPMENT_SLOT_MAINHAND, EQUIPMENT_SLOT_OFFHAND, INVENTORY_SLOT_BAG_0,
    INVENTORY_SLOT_ITEM_START, Item, ItemCreateInfo, MapObjectRecord, Player,
    PlayerDeathOperationContext, PlayerInventoryItem,
};
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_packet::packets::combat::{VICTIM_STATE_HIT, VICTIM_STATE_PARRY};
use wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP;
use wow_persistence::{
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, PlayerInventoryPersistencePortLikeCpp,
    PlayerInventoryPersistenceRequestLikeCpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager, WorldSession,
};
use wow_world_application::{
    apply_combat_durability_wear_for_slot_like_cpp, apply_player_damage_with_native_death_like_cpp,
    on_player_direct_damage_taken_like_cpp, roll_combat_durability_wear_like_cpp,
    snapshot_equipped_items_like_cpp, sync_live_equipped_item_auras_and_sets_like_cpp,
};
use wow_world_character::CharacterLoginHostLikeCpp;
use wow_world_core::session::{DeathPolicyLikeCpp, SessionHubHostLikeCpp};
use wow_world_creature::RepresentedMeleeSwingLikeCpp;
use wow_world_creature::melee_parry_haste::{
    SPELL_DAZED_LIKE_CPP, apply_creature_parry_haste_for_swings_like_cpp,
    apply_creature_rear_daze_on_player_with_roll_like_cpp, apply_parry_haste_to_creature_like_cpp,
    apply_parry_haste_to_player_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_test_support::map_objects::shared_map_manager;

const ITEM_SET_ID: u32 = 9_205;
const ITEM_CHEST_ENTRY: u32 = 91_205;
const ITEM_HANDS_ENTRY: u32 = 91_206;

const SPELL_CHEST_EQUIP: i32 = 98_205;
const SPELL_HANDS_EQUIP: i32 = 98_206;
const SPELL_SET_2PC_BONUS: i32 = 98_207;
const SPELL_ENCH_EQUIP_AURA: i32 = 98_208;
const SPELL_PREVENT_COMBAT_DURABILITY: i32 = 98_209;
const ENCH_CHEST_EQUIP_SPELL: u32 = 5_205;

fn db2_eff(id: u32, spell_id: i32, aura: i16, bp: i32, misc0: i32) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        difficulty_id: 0,
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura: aura,
        effect_aura_period: 0,
        effect_base_points: bp,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_die_sides: 0,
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
        effect_misc_value: [misc0, 0],
        effect_radius_index: [0, 0],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
        spell_id: spell_id as u32,
    }
}

fn db2_misc(id: u32, spell_id: i32) -> SpellMiscEntry {
    SpellMiscEntry {
        id,
        attributes: [0; 15],
        difficulty_id: 0,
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
        spell_id: spell_id as u32,
    }
}

fn armor_sparse(inventory_type: InventoryType, max_durability: u16) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [0; 4],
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
        price_random_value: 0.0,
        max_durability: u32::from(max_durability),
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

fn armor_record(id: u32, inventory_type: InventoryType) -> ItemRecord {
    ItemRecord {
        id,
        class_id: 4,
        subclass_id: 0, // Misc armor (no proficiency prerequisite)
        material: 0,
        inventory_type: inventory_type as i8,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

fn build_auto_equip_packet(pack_slot: u8, slot: u8) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_bits(1, 2);
    w.flush_bits();
    w.write_uint8(pack_slot);
    w.write_uint8(slot);
    w.write_uint8(pack_slot);
    w.write_uint8(slot);
    WorldPacket::from_bytes(w.data())
}

fn build_swap_inv_packet(dst_slot: u8, src_slot: u8) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_bits(2, 2);
    w.flush_bits();
    w.write_uint8(INVENTORY_SLOT_BAG_0);
    w.write_uint8(dst_slot);
    w.write_uint8(INVENTORY_SLOT_BAG_0);
    w.write_uint8(src_slot);
    w.write_uint8(dst_slot);
    w.write_uint8(src_slot);
    WorldPacket::from_bytes(w.data())
}

fn build_use_equipment_set_packet(
    items: &[(ObjectGuid, u8, u8); EQUIPMENT_SET_SLOTS_LIKE_CPP],
    guid: u64,
) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_bits(0, 2);
    w.flush_bits();
    for &(item_guid, container_slot, slot) in items {
        w.write_packed_guid(&item_guid);
        w.write_uint8(container_slot);
        w.write_uint8(slot);
    }
    w.write_uint64(guid);
    WorldPacket::from_bytes(w.data())
}

struct AcceptInventoryPersistencePort;

impl PlayerInventoryPersistencePortLikeCpp for AcceptInventoryPersistencePort {
    fn persist_inventory_mutation_like_cpp(
        &self,
        _request: PlayerInventoryPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

struct P2205Harness {
    session: WorldSession,
    rx_inst: flume::Receiver<Vec<u8>>,
    canonical: SharedCanonicalMapManager,
    player_guid: ObjectGuid,
    creature_guid: ObjectGuid,
    chest_guid: ObjectGuid,
    hands_guid: ObjectGuid,
    catalogs: SessionHandlerCatalogsLikeCpp,
    item_gen: ObjectGuidGenerator,
    spawns: CreatureSpawnCatalogsLikeCpp,
}

impl P2205Harness {
    fn new(player_level: u8, creature_level: u8) -> Self {
        let all_spells = [
            SPELL_CHEST_EQUIP,
            SPELL_HANDS_EQUIP,
            SPELL_SET_2PC_BONUS,
            SPELL_ENCH_EQUIP_AURA,
            SPELL_PREVENT_COMBAT_DURABILITY,
        ];
        let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
            all_spells.into_iter().map(|id| (id as u32, 0u8)),
        );
        for sid in all_spells {
            base.insert(
                sid,
                SpellInfo {
                    spell_id: sid,
                    cast_time_ms: 0,
                    cooldown_ms: 0,
                    recovery_time_ms: 0,
                    effect_type: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    effect_base_points: 10,
                    effect_bonus_coefficient: 0.0,
                    aura_type: Some(aura_types::SPELL_AURA_MOD_STAT as i32),
                    display_flags: 0,
                    requires_spell_focus: 0,
                    power_costs: Vec::new(),
                    effects: Vec::new(),
                },
            );
        }
        let db2_effects = vec![
            db2_eff(
                1,
                SPELL_CHEST_EQUIP,
                aura_types::SPELL_AURA_MOD_STAT as i16,
                12,
                0,
            ),
            db2_eff(
                2,
                SPELL_HANDS_EQUIP,
                aura_types::SPELL_AURA_MOD_STAT as i16,
                8,
                1,
            ),
            db2_eff(
                3,
                SPELL_SET_2PC_BONUS,
                aura_types::SPELL_AURA_MOD_STAT as i16,
                25,
                2,
            ),
            db2_eff(
                4,
                SPELL_ENCH_EQUIP_AURA,
                aura_types::SPELL_AURA_MOD_STAT as i16,
                10,
                3,
            ),
            db2_eff(
                5,
                SPELL_PREVENT_COMBAT_DURABILITY,
                aura_types::SPELL_AURA_PREVENT_DURABILITY_LOSS_FROM_COMBAT as i16,
                1,
                0,
            ),
        ];
        let misc_entries = all_spells
            .iter()
            .enumerate()
            .map(|(i, &sid)| db2_misc((i + 1) as u32, sid))
            .collect::<Vec<_>>();
        let spell_store = Arc::new(base.hydrate_effective_core_db2_like_cpp(
            EffectiveCoreSpellDb2StoresLikeCpp::new(
                SpellCategoriesStore::from_entries([]),
                SpellMiscStore::from_entries(misc_entries),
                SpellEffectDb2Store::from_entries(db2_effects),
                SpellShapeshiftStore::from_entries([]),
                SpellInterruptsStore::from_entries([]),
                SpellCastTimesStore::from_entries([]),
                SpellCooldownsStore::from_entries([]),
                SpellCastingRequirementsStore::from_entries([]),
                SpellPowerStore::from_entries([]),
                SpellPowerDifficultyStore::from_entries([]),
            ),
        ));

        let item_store = Arc::new(ItemStore::from_records([
            armor_record(ITEM_CHEST_ENTRY, InventoryType::Chest),
            armor_record(ITEM_HANDS_ENTRY, InventoryType::Hands),
        ]));
        let item_stats_store = Arc::new(ItemStatsStore::from_sparse_and_random_property_templates(
            [
                (ITEM_CHEST_ENTRY, armor_sparse(InventoryType::Chest, 100)),
                (ITEM_HANDS_ENTRY, armor_sparse(InventoryType::Hands, 100)),
            ],
            [],
        ));
        let item_effect_store = Arc::new(ItemEffectStore::from_entries([
            ItemEffectEntry {
                id: 1,
                legacy_slot_index: 0,
                trigger_type: 1, // ITEM_SPELLTRIGGER_ON_EQUIP
                charges: 0,
                cooldown_msec: -1,
                category_cooldown_msec: -1,
                spell_category_id: 0,
                spell_id: SPELL_CHEST_EQUIP,
                chr_specialization_id: 0,
                parent_item_id: ITEM_CHEST_ENTRY,
            },
            ItemEffectEntry {
                id: 2,
                legacy_slot_index: 0,
                trigger_type: 1, // ITEM_SPELLTRIGGER_ON_EQUIP
                charges: 0,
                cooldown_msec: -1,
                category_cooldown_msec: -1,
                spell_category_id: 0,
                spell_id: SPELL_HANDS_EQUIP,
                chr_specialization_id: 0,
                parent_item_id: ITEM_HANDS_ENTRY,
            },
        ]));
        let item_set_store = Arc::new(ItemSetStore::from_entries([ItemSetEntry {
            id: ITEM_SET_ID,
            name: "P2.205 Parity Regalia".to_string(),
            set_flags: 0,
            required_skill: 0,
            required_skill_rank: 0,
            item_id: std::array::from_fn(|i| match i {
                0 => ITEM_CHEST_ENTRY,
                1 => ITEM_HANDS_ENTRY,
                _ => 0,
            }),
        }]));
        let item_set_spell_store = Arc::new(ItemSetSpellStore::from_entries([ItemSetSpellEntry {
            id: 205,
            chr_spec_id: 0,
            spell_id: SPELL_SET_2PC_BONUS as u32,
            threshold: 2,
            item_set_id: ITEM_SET_ID,
        }]));
        let enchant_store = Arc::new(SpellItemEnchantmentStore::from_entries([
            SpellItemEnchantmentEntry {
                id: ENCH_CHEST_EQUIP_SPELL,
                effect_arg: [SPELL_ENCH_EQUIP_AURA as u32, 0, 0],
                effect_scaling_points: [0.0; 3],
                effect_points_min: [0; 3],
                item_visual: 0,
                flags: SpellItemEnchantmentFlags::empty(),
                required_skill_id: 0,
                required_skill_rank: 0,
                item_level: 0,
                charges: 0,
                effect: [3, 0, 0], // ITEM_ENCHANTMENT_TYPE_EQUIP_SPELL
                condition_id: 0,
                min_level: 0,
                max_level: 0,
            },
        ]));

        let (tx_inst, rx_inst) = flume::bounded(512);
        let (tx_realm, _rx_realm) = flume::bounded(512);
        let (_pkt_tx, pkt_rx) = flume::bounded(8);
        let canonical = shared_map_manager();
        canonical.lock().unwrap().create_world_map(0, 0);

        let player_guid = ObjectGuid::create_player(1, 20_501);
        let creature_guid = ObjectGuid::create_creature_like_cpp(1, 0, 20_502, 20_502);
        let chest_guid = ObjectGuid::create_item(1, 20_511);
        let hands_guid = ObjectGuid::create_item(1, 20_512);
        let player_pos = Position::new(10.0, 10.0, 0.0, 0.0);

        let mut player = Player::new(Some(1), false);
        let u = player.unit_mut();
        u.world_mut().object_mut().create(player_guid);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(player_pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(player_level);
        u.set_max_health(10_000);
        u.set_health(10_000);
        u.set_death_state(DeathState::Alive);
        u.set_faction(1);
        u.set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 2_000);
        u.set_base_attack_time_like_cpp(WeaponAttackType::OffAttack, 1_500);
        u.world_mut().object_mut().add_to_world();

        let bag_slot_0 = INVENTORY_SLOT_ITEM_START;
        let bag_slot_1 = INVENTORY_SLOT_ITEM_START + 1;
        let mut chest_item = Item::new(0);
        chest_item.initialize_created_state(ItemCreateInfo {
            guid: chest_guid,
            item_id: ITEM_CHEST_ENTRY,
            context: ItemContext::None,
            owner: Some(player_guid),
            max_durability: 100,
            expiration: 0,
            spell_charges: [0; 5],
        });
        chest_item.set_contained_in(player_guid);
        chest_item.set_slot(bag_slot_0);
        chest_item.set_enchantment(
            EnchantmentSlot::EnhancementPermanent,
            ENCH_CHEST_EQUIP_SPELL as i32,
            0,
            0,
        );

        let mut hands_item = Item::new(0);
        hands_item.initialize_created_state(ItemCreateInfo {
            guid: hands_guid,
            item_id: ITEM_HANDS_ENTRY,
            context: ItemContext::None,
            owner: Some(player_guid),
            max_durability: 100,
            expiration: 0,
            spell_charges: [0; 5],
        });
        hands_item.set_contained_in(player_guid);
        hands_item.set_slot(bag_slot_1);

        player
            .inventory_runtime_mut_like_cpp()
            .store_item_in_slot_like_cpp(
                bag_slot_0,
                PlayerInventoryItem {
                    guid: chest_guid,
                    entry_id: ITEM_CHEST_ENTRY,
                    db_guid: 20_511,
                    inventory_type: Some(InventoryType::Chest as u8),
                },
            );
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_in_slot_like_cpp(
                bag_slot_1,
                PlayerInventoryItem {
                    guid: hands_guid,
                    entry_id: ITEM_HANDS_ENTRY,
                    db_guid: 20_512,
                    inventory_type: Some(InventoryType::Hands as u8),
                },
            );
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(chest_item);
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(hands_item);
        player.set_inventory_slot_count(16);
        player
            .inventory_runtime_mut_like_cpp()
            .set_carried_inventory_loaded_like_cpp(true);
        player
            .inventory_runtime_mut_like_cpp()
            .set_equipment_inventory_authority_complete_like_cpp(true);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .set_persisted_player_aura_authority_complete_like_cpp(true);
        let mut spells = player.spell_runtime_like_cpp().clone();
        spells.set_row_authority_like_cpp(true, true);
        player.replace_spell_runtime_like_cpp(spells);
        player
            .gameplay_state_mut()
            .quests
            .set_status_authority_complete_like_cpp(true);

        let handle = {
            let mut guard = canonical.lock().unwrap();
            let handle = guard
                .install_detached_player_like_cpp(Box::new(player))
                .unwrap();
            guard
                .attach_player_like_cpp(handle, MapKey::new(0, 0), player_pos)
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
                .relocate(Position::new(8.0, 10.0, 0.0, 0.0));
            creature.unit_mut().set_level(creature_level);
            creature.unit_mut().set_max_health(5_000);
            creature.unit_mut().set_health(5_000);
            creature.unit_mut().set_death_state(DeathState::Alive);
            creature.unit_mut().set_faction(14);
            creature.unit_mut().world_mut().object_mut().add_to_world();
            let map = guard.find_map_mut(0, 0).unwrap().map_mut();
            map.insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
                .unwrap();
            handle
        };

        let mut session = WorldSession::new(
            205,
            "P2205TEST".to_string(),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".to_string(),
            pkt_rx,
            tx_inst,
            build_dispatch_table(),
        );
        session.set_canonical_map_manager(Arc::clone(&canonical));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
            core.current_map_id = 0;
            core.install_realm_send_channel_for_test(tx_realm);
        }
        session.set_state(SessionState::LoggedIn);
        CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
            .set_player_inventory_persistence_port_like_cpp(Arc::new(
                AcceptInventoryPersistencePort,
            ));
        session.set_spell_store(spell_store);
        session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
        session.set_item_store(item_store);
        session.set_item_stats_store(item_stats_store);
        session.set_item_effect_store(item_effect_store);
        session.set_item_set_store(item_set_store);
        session.set_item_set_spell_store(item_set_spell_store);
        session.set_spell_item_enchantment_store(enchant_store);

        Self {
            session,
            rx_inst,
            canonical,
            player_guid,
            creature_guid,
            chest_guid,
            hands_guid,
            catalogs: SessionHandlerCatalogsLikeCpp::default(),
            item_gen: ObjectGuidGenerator::new(HighGuid::Item, 30_000),
            spawns: CreatureSpawnCatalogsLikeCpp::default(),
        }
    }

    fn drain_opcodes(&self) -> Vec<ServerOpcodes> {
        let mut out = Vec::new();
        while let Ok(bytes) = self.rx_inst.try_recv() {
            if let Some(op) = WorldPacket::from_bytes(&bytes).server_opcode() {
                out.push(op);
            }
        }
        out
    }

    fn player_has_aura(&self, spell_id: i32) -> bool {
        self.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(spell_id)
            == Some(true)
    }

    fn item_durability(&self, guid: ObjectGuid) -> u32 {
        let guard = self.canonical.lock().unwrap();
        let player = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(self.player_guid)
            .unwrap();
        player
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&guid)
            .unwrap()
            .data()
            .durability
    }

    fn set_item_durability(&self, guid: ObjectGuid, value: u32) {
        let mut guard = self.canonical.lock().unwrap();
        let player = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(self.player_guid)
            .unwrap();
        player
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&guid)
            .unwrap()
            .set_durability(value);
    }

    async fn dispatch(&mut self, opcode: ClientOpcodes, pkt: WorldPacket) {
        let entry = registered_handler_entries_like_cpp()
            .find(|e| e.opcode == opcode)
            .unwrap_or_else(|| panic!("missing handler for {opcode:?}"));
        (entry.handler)(&mut self.session, &self.catalogs, pkt).await;
    }

    fn try_daze(&self, pos: Position, state: u8, roll: f32) -> Option<Vec<u8>> {
        let mut g = self.canonical.lock().unwrap();
        apply_creature_rear_daze_on_player_with_roll_like_cpp(
            &mut g,
            0,
            0,
            self.creature_guid,
            pos,
            self.player_guid,
            state,
            roll,
        )
    }

    fn with_player_mut<R>(&self, f: impl FnOnce(&mut Player) -> R) -> R {
        let mut g = self.canonical.lock().unwrap();
        f(g.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(self.player_guid)
            .unwrap())
    }

    fn with_creature_mut<R>(&self, f: impl FnOnce(&mut Creature) -> R) -> R {
        let mut g = self.canonical.lock().unwrap();
        f(g.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(self.creature_guid)
            .unwrap())
    }
}

#[test]
fn parry_haste_matches_cpp_thresholds_dual_wield_and_creature_flags() {
    let h = P2205Harness::new(80, 80);
    let mut guard = h.canonical.lock().unwrap();
    let map = guard.find_map_mut(0, 0).unwrap().map_mut();

    {
        let player = map.get_typed_player_mut(h.player_guid).unwrap();
        player
            .unit_mut()
            .set_attack_timer(WeaponAttackType::BaseAttack, 1_800);
        assert!(apply_parry_haste_to_player_like_cpp(player));
        assert_eq!(
            player.unit().attack_timer(WeaponAttackType::BaseAttack),
            1_000
        );

        assert!(apply_parry_haste_to_player_like_cpp(player));
        assert_eq!(
            player.unit().attack_timer(WeaponAttackType::BaseAttack),
            400
        );

        assert!(!apply_parry_haste_to_player_like_cpp(player));
        assert_eq!(
            player.unit().attack_timer(WeaponAttackType::BaseAttack),
            400
        );

        // Dual-wield offhand priority (`offtime < basetime`): base=1800/2000, off=1200/1500.
        let mh_guid = ObjectGuid::create_item(1, 20_599);
        let oh_guid = ObjectGuid::create_item(1, 20_598);
        let mut oh_item = Item::new(0);
        oh_item.initialize_created_state(ItemCreateInfo {
            guid: oh_guid,
            item_id: 2,
            context: ItemContext::None,
            owner: Some(h.player_guid),
            max_durability: 50,
            expiration: 0,
            spell_charges: [0; 5],
        });
        oh_item.set_slot(EQUIPMENT_SLOT_OFFHAND);
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(oh_item);
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_in_slot_like_cpp(
                EQUIPMENT_SLOT_MAINHAND,
                PlayerInventoryItem {
                    guid: mh_guid,
                    entry_id: 1,
                    db_guid: 1,
                    inventory_type: Some(InventoryType::WeaponMainhand as u8),
                },
            );
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_in_slot_like_cpp(
                EQUIPMENT_SLOT_OFFHAND,
                PlayerInventoryItem {
                    guid: oh_guid,
                    entry_id: 2,
                    db_guid: 2,
                    inventory_type: Some(InventoryType::WeaponOffhand as u8),
                },
            );
        player
            .unit_mut()
            .set_attack_timer(WeaponAttackType::BaseAttack, 1_800);
        player
            .unit_mut()
            .set_attack_timer(WeaponAttackType::OffAttack, 1_200);
        assert!(apply_parry_haste_to_player_like_cpp(player));
        assert_eq!(
            player.unit().attack_timer(WeaponAttackType::BaseAttack),
            1_800
        );
        assert_eq!(player.unit().attack_timer(WeaponAttackType::OffAttack), 600);

        player
            .unit_mut()
            .add_unit_state(UnitState::IN_FLIGHT.bits());
        player
            .unit_mut()
            .set_attack_timer(WeaponAttackType::BaseAttack, 1_800);
        assert!(!apply_parry_haste_to_player_like_cpp(player));
        player
            .unit_mut()
            .clear_unit_state(UnitState::IN_FLIGHT.bits());
    }

    {
        let creature = map.get_typed_creature_mut(h.creature_guid).unwrap();
        creature
            .unit_mut()
            .set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 2_000);
        creature.apply_parry_haste_timer_like_cpp(1_800);
        let parry_swing = RepresentedMeleeSwingLikeCpp {
            damage: 0,
            original_damage: 100,
            blocked: 0,
            hit_info: 0,
            victim_state: VICTIM_STATE_PARRY,
        };
        assert_eq!(
            apply_creature_parry_haste_for_swings_like_cpp(
                creature,
                &[RepresentedMeleeSwingLikeCpp::hit_like_cpp(50), parry_swing]
            ),
            1
        );
        assert_eq!(creature.remaining_swing_timer_ms_like_cpp(), 1_000);

        creature.set_flags_extra_runtime_like_cpp(CreatureFlagsExtra::NO_PARRY_HASTEN.bits());
        assert!(!apply_parry_haste_to_creature_like_cpp(creature));
        assert_eq!(creature.remaining_swing_timer_ms_like_cpp(), 1_000);

        creature.set_flags_extra_runtime_like_cpp(0);
        creature.set_ai_state(CreatureAiState::Returning);
        assert!(!apply_parry_haste_to_creature_like_cpp(creature));
        assert_eq!(creature.remaining_swing_timer_ms_like_cpp(), 1_000);
    }
}

#[test]
fn creature_rear_attack_daze_applies_1604_and_enforces_cpp_immunities() {
    let h = P2205Harness::new(80, 80);
    let rear_pos = Position::new(8.0, 10.0, 0.0, 0.0);
    let front_pos = Position::new(12.0, 10.0, 0.0, 0.0);

    // 1. Frontal attack and non-hit parry state are immune.
    assert!(h.try_daze(front_pos, VICTIM_STATE_HIT, 0.0).is_none());
    assert!(h.try_daze(rear_pos, VICTIM_STATE_PARRY, 0.0).is_none());

    // 2. Controlled creature (pet/guardian) and player on vehicle are immune.
    h.with_creature_mut(|c| c.unit_mut().subsystems_mut().control.owner_guid = Some(h.player_guid));
    assert!(h.try_daze(rear_pos, VICTIM_STATE_HIT, 0.0).is_none());
    h.with_creature_mut(|c| c.unit_mut().subsystems_mut().control.owner_guid = None);

    h.with_player_mut(|p| {
        p.unit_mut().subsystems_mut().vehicle.vehicle_guid =
            Some(ObjectGuid::create_creature_like_cpp(1, 0, 999, 999));
    });
    assert!(h.try_daze(rear_pos, VICTIM_STATE_HIT, 0.0).is_none());
    h.with_player_mut(|p| p.unit_mut().subsystems_mut().vehicle.vehicle_guid = None);

    // 3. Level-10 newbie curve (`7.0% * 0.16 = 1.12%`) rejects roll 2.0; level-80 (`3.2%`) applies Daze 1604!
    h.with_player_mut(|p| p.unit_mut().set_level(10));
    h.with_creature_mut(|c| c.unit_mut().set_level(10));
    assert!(h.try_daze(rear_pos, VICTIM_STATE_HIT, 2.0).is_none());

    h.with_player_mut(|p| p.unit_mut().set_level(80));
    h.with_creature_mut(|c| c.unit_mut().set_level(80));
    let aura_pkt_bytes = h
        .try_daze(rear_pos, VICTIM_STATE_HIT, 2.0)
        .expect("rear hit must apply SPELL_DAZED 1604 and return AuraUpdate bytes");
    assert_eq!(
        WorldPacket::from_bytes(&aura_pkt_bytes).server_opcode(),
        Some(ServerOpcodes::AuraUpdate)
    );
    assert!(h.player_has_aura(SPELL_DAZED_LIKE_CPP));
}

#[tokio::test]
async fn live_equip_unequip_equipment_set_and_combat_durability_break_reconcile_auras() {
    let mut h = P2205Harness::new(80, 80);
    let bag_slot_0 = INVENTORY_SLOT_ITEM_START;
    let bag_slot_1 = INVENTORY_SLOT_ITEM_START + 1;

    // 1. Live equip Chest via AutoEquipItem: applies chest equip aura + enchant equip aura.
    h.drain_opcodes();
    h.dispatch(
        ClientOpcodes::AutoEquipItem,
        build_auto_equip_packet(INVENTORY_SLOT_BAG_0, bag_slot_0),
    )
    .await;
    let chest_slot = {
        let guard = h.canonical.lock().unwrap();
        guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(h.player_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&h.chest_guid)
            .unwrap()
            .slot()
    };
    let opcodes_1 = h.drain_opcodes();
    assert_eq!(
        chest_slot, EQUIPMENT_SLOT_CHEST,
        "AutoEquipItem must equip chest (opcodes={opcodes_1:?})"
    );
    assert!(
        h.player_has_aura(SPELL_CHEST_EQUIP),
        "chest equip aura missing after equip (opcodes={opcodes_1:?})"
    );
    assert!(h.player_has_aura(SPELL_ENCH_EQUIP_AURA));
    assert!(!h.player_has_aura(SPELL_SET_2PC_BONUS));
    assert!(opcodes_1.contains(&ServerOpcodes::AuraUpdate));

    // 2. Live equip Hands via AutoEquipItem: applies hands equip aura AND 2pc ItemSet aura!
    h.dispatch(
        ClientOpcodes::AutoEquipItem,
        build_auto_equip_packet(INVENTORY_SLOT_BAG_0, bag_slot_1),
    )
    .await;
    assert!(h.player_has_aura(SPELL_CHEST_EQUIP));
    assert!(h.player_has_aura(SPELL_ENCH_EQUIP_AURA));
    assert!(h.player_has_aura(SPELL_HANDS_EQUIP));
    assert!(h.player_has_aura(SPELL_SET_2PC_BONUS));
    assert!(h.drain_opcodes().contains(&ServerOpcodes::AuraUpdate));

    // 3. Aura 473 (`SPELL_AURA_PREVENT_DURABILITY_LOSS_FROM_COMBAT`) blocks combat wear.
    h.set_item_durability(h.chest_guid, 2);
    h.with_player_mut(|player| {
        let auras = &mut player.unit_mut().subsystems_mut().auras;
        auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
            spell_id: SPELL_PREVENT_COMBAT_DURABILITY,
            difficulty_id: 0,
            caster_guid: h.player_guid,
            slot: 40,
            duration_total: -1,
            duration_remaining: -1,
            stack_count: 1,
            aura_flags: 0x0100,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 1,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        });
        auras.applied_auras.push(AppliedAuraRef {
            spell_id: SPELL_PREVENT_COMBAT_DURABILITY as u32,
            caster_guid: h.player_guid,
            slot: 40,
            effect_mask: 1,
        });
    });
    assert!(
        apply_combat_durability_wear_for_slot_like_cpp(&mut h.session, EQUIPMENT_SLOT_CHEST)
            .is_none()
    );
    assert_eq!(h.item_durability(h.chest_guid), 2);

    // Remove aura 473 -> wear decrements chest 2 -> 1 (not broken, auras intact).
    h.with_player_mut(|player| {
        let auras = &mut player.unit_mut().subsystems_mut().auras;
        auras.remove_runtime_application_like_cpp(40);
        auras.applied_auras.retain(|a| a.slot != 40);
    });
    let wear1 =
        apply_combat_durability_wear_for_slot_like_cpp(&mut h.session, EQUIPMENT_SLOT_CHEST)
            .expect("wear must decrement chest 2 -> 1");
    assert!(wear1.changed && !wear1.became_broken);
    assert_eq!(h.item_durability(h.chest_guid), 1);

    // 4. Breaking chest (1 -> 0) strips equip & enchant auras while preserving 2pc ItemSet bonus!
    h.drain_opcodes();
    let wear2 =
        apply_combat_durability_wear_for_slot_like_cpp(&mut h.session, EQUIPMENT_SLOT_CHEST)
            .expect("wear must break chest 1 -> 0");
    assert!(wear2.changed && wear2.became_broken);
    assert_eq!(h.item_durability(h.chest_guid), 0);
    assert!(!h.player_has_aura(SPELL_CHEST_EQUIP));
    assert!(!h.player_has_aura(SPELL_ENCH_EQUIP_AURA));
    assert!(
        h.player_has_aura(SPELL_SET_2PC_BONUS),
        "ItemSetEff bonus must persist while broken set piece stays equipped (Player.cpp:8234)"
    );
    let break_opcodes = h.drain_opcodes();
    assert!(break_opcodes.contains(&ServerOpcodes::UpdateObject));
    assert!(break_opcodes.contains(&ServerOpcodes::AuraUpdate));

    // 5. Repairing broken chest (0 -> 100) + live sync restores equip & enchant auras!
    let before_repair = snapshot_equipped_items_like_cpp(&h.session);
    h.set_item_durability(h.chest_guid, 100);
    assert!(sync_live_equipped_item_auras_and_sets_like_cpp(&mut h.session, &before_repair) >= 2);
    assert!(h.player_has_aura(SPELL_CHEST_EQUIP));
    assert!(h.player_has_aura(SPELL_ENCH_EQUIP_AURA));
    assert!(h.player_has_aura(SPELL_SET_2PC_BONUS));

    // 6. Roll honors `SPELL_ATTR3_NO_DURABILITY_LOSS`, environmental `durability_loss = false`,
    //    and 100% `durability_loss_damage_chance` on direct combat damage taken!
    h.session.set_death_policy_like_cpp(DeathPolicyLikeCpp {
        durability_loss_damage_chance: 100.0,
        ..DeathPolicyLikeCpp::default()
    });
    assert!(roll_combat_durability_wear_like_cpp(&mut h.session, true).is_none());

    let env_dmg = apply_player_damage_with_native_death_like_cpp(
        &mut h.session,
        50,
        PlayerDeathOperationContext::new(h.player_guid, false),
        &h.spawns,
        &h.item_gen,
    )
    .await
    .unwrap();
    assert_eq!(env_dmg.applied_damage, 50);
    assert_eq!(h.item_durability(h.chest_guid), 100);
    assert_eq!(h.item_durability(h.hands_guid), 100);

    for _ in 0..40 {
        on_player_direct_damage_taken_like_cpp(&mut h.session, h.creature_guid, 10);
    }
    assert!(h.item_durability(h.chest_guid) < 100 || h.item_durability(h.hands_guid) < 100);
    h.session
        .set_death_policy_like_cpp(DeathPolicyLikeCpp::default());

    // 7. Live unequip Hands (`SwapInvItem`): removes hands equip aura AND 2pc ItemSet bonus!
    h.drain_opcodes();
    h.dispatch(
        ClientOpcodes::SwapInvItem,
        build_swap_inv_packet(bag_slot_1, EQUIPMENT_SLOT_HANDS),
    )
    .await;
    assert!(h.player_has_aura(SPELL_CHEST_EQUIP));
    assert!(h.player_has_aura(SPELL_ENCH_EQUIP_AURA));
    assert!(!h.player_has_aura(SPELL_HANDS_EQUIP));
    assert!(!h.player_has_aura(SPELL_SET_2PC_BONUS));
    assert!(h.drain_opcodes().contains(&ServerOpcodes::AuraUpdate));

    // 8. Live `UseEquipmentSet` re-equips Hands and restores hands equip aura + 2pc ItemSet aura!
    let ignored_guid = ObjectGuid::new(0x0C00_0400_0000_0000_i64, -1_i64);
    let mut items = [(ignored_guid, 0u8, 0u8); EQUIPMENT_SET_SLOTS_LIKE_CPP];
    items[EQUIPMENT_SLOT_HANDS as usize] = (h.hands_guid, INVENTORY_SLOT_BAG_0, bag_slot_1);
    h.dispatch(
        ClientOpcodes::UseEquipmentSet,
        build_use_equipment_set_packet(&items, 1),
    )
    .await;
    assert!(h.player_has_aura(SPELL_CHEST_EQUIP));
    assert!(h.player_has_aura(SPELL_ENCH_EQUIP_AURA));
    assert!(h.player_has_aura(SPELL_HANDS_EQUIP));
    assert!(h.player_has_aura(SPELL_SET_2PC_BONUS));
}
