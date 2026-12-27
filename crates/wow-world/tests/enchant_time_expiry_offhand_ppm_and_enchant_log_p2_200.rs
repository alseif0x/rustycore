// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.200 integration tests:
//! 1. `SPELL_EFFECT_ENCHANT_ITEM` (53), `ENCHANT_ITEM_TEMPORARY` (54), and
//!    `ENCHANT_HELD_ITEM` (92) duration precedence (`SpellDurationStore` ->
//!    `base_points` -> `10_000 ms`, Venomhide `14792` -> `300_000 ms`),
//!    `ApplyEnchantment(false/true)`, `add_enchantment_duration`,
//!    `SMSG_ENCHANTMENT_LOG` (`0x2713`, `INSTANCE`, honoring `DO_NOT_LOG`),
//!    `SMSG_ITEM_ENCHANT_TIME_UPDATE` (`0x2755`, `INSTANCE`), and `UpdateObject`
//!    `ItemData::Enchantment` VALUES emission.
//! 2. Live `tick_player_enchant_time_like_cpp` (`Player::UpdateEnchantTime`)
//!    partial countdown, expiry cleanup + VALUES update, and `CancelTempEnchantment`
//!    VALUES + duration cleanup.
//! 3. Offhand PPM fix (`base_attack_speed()[1]` / `ItemStatsStore::item_delay`),
//!    full `Player::CastItemCombatSpell` parity (broken-weapon guard,
//!    `ENCHANT_PROC_ATTR_WHITE_HIT`, Shiv `5938` 100% temp-enchant proc, positive
//!    self-targeting, `ENCHANT_PROC_ATTR_LIMIT_60` scaling, single-roll contract).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::item::{EnchantmentSlot, ItemContext, SpellItemEnchantmentFlags};
use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes, WeaponAttackType};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{
    PROC_FLAG_DEAL_MELEE_ABILITY_LIKE_CPP, PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP,
    PROC_FLAG_MAIN_HAND_WEAPON_SWING_LIKE_CPP, PROC_FLAG_OFF_HAND_WEAPON_SWING_LIKE_CPP,
    PROC_HIT_MISS_LIKE_CPP, PROC_HIT_NORMAL_LIKE_CPP, PROC_SPELL_PHASE_HIT_LIKE_CPP,
    PROC_SPELL_TYPE_DAMAGE_LIKE_CPP, aura_types, spell_effect_types,
};
use wow_data::spell_item_enchantment::{
    SpellEnchantProcEntryLikeCpp, SpellEnchantProcRowLikeCpp, SpellEnchantProcStoreLikeCpp,
    SpellItemEnchantmentEntry, SpellItemEnchantmentStore,
};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, ItemStatsStore, ItemWeaponTemplateEntry,
    ServersideSpellStoreLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesStore, SpellCooldownsStore, SpellDurationEntry, SpellDurationStore,
    SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore,
};
use wow_entities::{
    Creature, CreatureCombatLogStatsLikeCpp, EQUIPMENT_SLOT_MAINHAND, EQUIPMENT_SLOT_OFFHAND, Item,
    ItemCreateInfo, MapObjectRecord, Player, PlayerInventoryItem, SpellCastMetadata,
};
use wow_map::MapKey;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_packet::world_packet::WorldPacket;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_inventory::tick_player_enchant_time_like_cpp;
use wow_world_spell::{
    ProcEventRuntimeInfoLikeCpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    trigger_auras_proc_on_event_with_clock_and_roller_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const ITEM_MH_ENTRY: u32 = 90_201;
const ITEM_OH_ENTRY: u32 = 90_202;

const ENCH_PERM_OLD: u32 = 5_101;
const ENCH_PERM_NEW: u32 = 5_102;
const ENCH_DO_NOT_LOG: u32 = 5_103;
const ENCH_TEMP_POISON: u32 = 5_104;
const ENCH_CRUSADER_BUFF: u32 = 5_105;
const ENCH_OFFHAND_PPM: u32 = 5_106;
const ENCH_LIMIT_60: u32 = 5_107;

const SPELL_APPLY_PERM_OLD: i32 = 98_501;
const SPELL_APPLY_PERM_NEW: i32 = 98_502;
const SPELL_APPLY_NO_LOG: i32 = 98_503;
const SPELL_APPLY_TEMP_POISON: i32 = 98_504;
const SPELL_HELD_WITH_DB2_DUR: i32 = 98_505;
const SPELL_HELD_WITH_BP_DUR: i32 = 98_506;
const SPELL_HELD_DEFAULT_DUR: i32 = 98_507;
const SPELL_VENOMHIDE_POISON: i32 = 14_792;

const SPELL_PROC_HOSTILE_POISON: i32 = 98_511;
const SPELL_PROC_POSITIVE_BUFF: i32 = 98_512;
const SPELL_PROC_OFFHAND_STRIKE: i32 = 98_513;
const SPELL_PROC_LIMIT_60_DMG: i32 = 98_514;
const SPELL_ROGUE_SHIV: i32 = 5_938;

fn db2_eff(
    id: u32,
    spell_id: i32,
    effect: u32,
    aura: i16,
    bp: i32,
    misc0: i32,
    implicit0: i16,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        difficulty_id: 0,
        effect_index: 0,
        effect,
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
        implicit_target: [implicit0, 0],
        spell_id: spell_id as u32,
    }
}

fn db2_misc(id: u32, spell_id: i32, dur_idx: u16) -> SpellMiscEntry {
    SpellMiscEntry {
        id,
        attributes: [0; 15],
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index: dur_idx,
        range_index: 0,
        school_mask: 0x01,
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

fn ench_entry(
    id: u32,
    flags: SpellItemEnchantmentFlags,
    effect0: u8,
    arg0: u32,
    pts0: i16,
) -> SpellItemEnchantmentEntry {
    SpellItemEnchantmentEntry {
        id,
        effect_arg: [arg0, 0, 0],
        effect_scaling_points: [0.0; 3],
        effect_points_min: [pts0, 0, 0],
        item_visual: 0,
        flags,
        required_skill_id: 0,
        required_skill_rank: 0,
        item_level: 0,
        charges: 0,
        effect: [effect0, 0, 0],
        condition_id: 0,
        min_level: 0,
        max_level: 0,
    }
}

struct P2200Harness {
    session: WorldSession,
    rx_inst: flume::Receiver<Vec<u8>>,
    player_guid: ObjectGuid,
    creature_guid: ObjectGuid,
    mh_guid: ObjectGuid,
    oh_guid: ObjectGuid,
    item_gen: ObjectGuidGenerator,
    spawns: CreatureSpawnCatalogsLikeCpp,
}

impl P2200Harness {
    fn new(player_level: u32, creature_level: u32) -> Self {
        use aura_types as at;
        use spell_effect_types as et;

        let all_ids = [
            SPELL_APPLY_PERM_OLD,
            SPELL_APPLY_PERM_NEW,
            SPELL_APPLY_NO_LOG,
            SPELL_APPLY_TEMP_POISON,
            SPELL_HELD_WITH_DB2_DUR,
            SPELL_HELD_WITH_BP_DUR,
            SPELL_HELD_DEFAULT_DUR,
            SPELL_VENOMHIDE_POISON,
            SPELL_PROC_HOSTILE_POISON,
            SPELL_PROC_POSITIVE_BUFF,
            SPELL_PROC_OFFHAND_STRIKE,
            SPELL_PROC_LIMIT_60_DMG,
            SPELL_ROGUE_SHIV,
        ];
        let misc_entries = vec![
            db2_misc(1, SPELL_APPLY_PERM_OLD, 0),
            db2_misc(2, SPELL_APPLY_PERM_NEW, 0),
            db2_misc(3, SPELL_APPLY_NO_LOG, 0),
            db2_misc(4, SPELL_APPLY_TEMP_POISON, 0),
            db2_misc(5, SPELL_HELD_WITH_DB2_DUR, 2), // 45_000 ms
            db2_misc(6, SPELL_HELD_WITH_BP_DUR, 0),
            db2_misc(7, SPELL_HELD_DEFAULT_DUR, 0),
            db2_misc(8, SPELL_VENOMHIDE_POISON, 2),
            db2_misc(9, SPELL_PROC_HOSTILE_POISON, 0),
            db2_misc(10, SPELL_PROC_POSITIVE_BUFF, 1),
            db2_misc(11, SPELL_PROC_OFFHAND_STRIKE, 0),
            db2_misc(12, SPELL_PROC_LIMIT_60_DMG, 0),
            db2_misc(13, SPELL_ROGUE_SHIV, 0),
        ];
        let db2_effects = vec![
            db2_eff(
                1,
                SPELL_APPLY_PERM_OLD,
                et::SPELL_EFFECT_ENCHANT_ITEM,
                0,
                0,
                ENCH_PERM_OLD as i32,
                0,
            ),
            db2_eff(
                2,
                SPELL_APPLY_PERM_NEW,
                et::SPELL_EFFECT_ENCHANT_ITEM,
                0,
                0,
                ENCH_PERM_NEW as i32,
                0,
            ),
            db2_eff(
                3,
                SPELL_APPLY_NO_LOG,
                et::SPELL_EFFECT_ENCHANT_ITEM,
                0,
                0,
                ENCH_DO_NOT_LOG as i32,
                0,
            ),
            db2_eff(
                4,
                SPELL_APPLY_TEMP_POISON,
                et::SPELL_EFFECT_ENCHANT_ITEM_TEMPORARY,
                0,
                60,
                ENCH_TEMP_POISON as i32,
                0,
            ),
            db2_eff(
                5,
                SPELL_HELD_WITH_DB2_DUR,
                et::SPELL_EFFECT_ENCHANT_HELD_ITEM,
                0,
                12_000,
                ENCH_TEMP_POISON as i32,
                1,
            ),
            db2_eff(
                6,
                SPELL_HELD_WITH_BP_DUR,
                et::SPELL_EFFECT_ENCHANT_HELD_ITEM,
                0,
                25_000,
                ENCH_TEMP_POISON as i32,
                1,
            ),
            db2_eff(
                7,
                SPELL_HELD_DEFAULT_DUR,
                et::SPELL_EFFECT_ENCHANT_HELD_ITEM,
                0,
                0,
                ENCH_TEMP_POISON as i32,
                1,
            ),
            db2_eff(
                8,
                SPELL_VENOMHIDE_POISON,
                et::SPELL_EFFECT_ENCHANT_HELD_ITEM,
                0,
                0,
                ENCH_TEMP_POISON as i32,
                1,
            ),
            // Proc spells: hostile damage (target 6) vs positive self aura (target 1)
            db2_eff(
                9,
                SPELL_PROC_HOSTILE_POISON,
                et::SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                120,
                0,
                6,
            ),
            db2_eff(
                10,
                SPELL_PROC_POSITIVE_BUFF,
                et::SPELL_EFFECT_APPLY_AURA,
                at::SPELL_AURA_DUMMY as i16,
                0,
                0,
                1,
            ),
            db2_eff(
                11,
                SPELL_PROC_OFFHAND_STRIKE,
                et::SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                80,
                0,
                6,
            ),
            db2_eff(
                12,
                SPELL_PROC_LIMIT_60_DMG,
                et::SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                100,
                0,
                6,
            ),
            db2_eff(
                13,
                SPELL_ROGUE_SHIV,
                et::SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                50,
                0,
                6,
            ),
        ];
        let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
            all_ids.iter().map(|&sid| (sid as u32, 0u8)),
        );
        for sid in all_ids {
            base.insert(
                sid,
                wow_data::SpellInfo {
                    spell_id: sid,
                    cast_time_ms: 0,
                    cooldown_ms: 0,
                    recovery_time_ms: 0,
                    effect_type: 0,
                    effect_base_points: 0,
                    effect_bonus_coefficient: 0.0,
                    aura_type: None,
                    display_flags: 0,
                    requires_spell_focus: 0,
                    power_costs: Vec::new(),
                    effects: Vec::new(),
                },
            );
        }
        let spell = Arc::new(base.hydrate_effective_core_db2_like_cpp(
            EffectiveCoreSpellDb2StoresLikeCpp::new(
                SpellCategoriesStore::from_entries([]),
                SpellMiscStore::from_entries(misc_entries.clone()),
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
        let duration = Arc::new(SpellDurationStore::from_entries([
            SpellDurationEntry {
                id: 1,
                duration: 15_000,
                duration_per_level: 0,
                max_duration: 15_000,
            },
            SpellDurationEntry {
                id: 2,
                duration: 45_000,
                duration_per_level: 0,
                max_duration: 45_000,
            },
        ]));
        let enchant_store = Arc::new(SpellItemEnchantmentStore::from_entries([
            ench_entry(ENCH_PERM_OLD, SpellItemEnchantmentFlags::empty(), 2, 0, 5),
            ench_entry(ENCH_PERM_NEW, SpellItemEnchantmentFlags::empty(), 2, 0, 10),
            ench_entry(
                ENCH_DO_NOT_LOG,
                SpellItemEnchantmentFlags::DO_NOT_LOG,
                2,
                0,
                7,
            ),
            // Combat spell enchants (effect = 1)
            ench_entry(
                ENCH_TEMP_POISON,
                SpellItemEnchantmentFlags::empty(),
                1,
                SPELL_PROC_HOSTILE_POISON as u32,
                20,
            ),
            ench_entry(
                ENCH_CRUSADER_BUFF,
                SpellItemEnchantmentFlags::empty(),
                1,
                SPELL_PROC_POSITIVE_BUFF as u32,
                100,
            ),
            ench_entry(
                ENCH_OFFHAND_PPM,
                SpellItemEnchantmentFlags::empty(),
                1,
                SPELL_PROC_OFFHAND_STRIKE as u32,
                0,
            ),
            ench_entry(
                ENCH_LIMIT_60,
                SpellItemEnchantmentFlags::empty(),
                1,
                SPELL_PROC_LIMIT_60_DMG as u32,
                100,
            ),
        ]));
        let enchant_proc_store = Arc::new(SpellEnchantProcStoreLikeCpp {
            entries_by_enchant_id: [
                // ENCH_CRUSADER_BUFF: WHITE_HIT only (0x01), 100% chance
                (
                    ENCH_CRUSADER_BUFF,
                    SpellEnchantProcEntryLikeCpp {
                        chance: 100.0,
                        procs_per_minute: 0.0,
                        hit_mask: 0,
                        attributes_mask: 0x01,
                    },
                ),
                // ENCH_OFFHAND_PPM: 6.0 PPM
                (
                    ENCH_OFFHAND_PPM,
                    SpellEnchantProcEntryLikeCpp {
                        chance: 0.0,
                        procs_per_minute: 6.0,
                        hit_mask: 0,
                        attributes_mask: 0,
                    },
                ),
                // ENCH_LIMIT_60: 100% chance, ENCHANT_PROC_ATTR_LIMIT_60 (0x02)
                (
                    ENCH_LIMIT_60,
                    SpellEnchantProcEntryLikeCpp {
                        chance: 100.0,
                        procs_per_minute: 0.0,
                        hit_mask: 0,
                        attributes_mask: 0x02,
                    },
                ),
            ]
            .into_iter()
            .collect(),
        });
        let _ = SpellEnchantProcRowLikeCpp {
            enchant_id: 0,
            chance: 0.0,
            procs_per_minute: 0.0,
            hit_mask: 0,
            attributes_mask: 0,
        };

        let item_stats = Arc::new(ItemStatsStore::from_weapon_templates([
            (
                ITEM_MH_ENTRY,
                ItemWeaponTemplateEntry {
                    dmg_variance: 0.0,
                    item_delay: 2_600,
                    min_damage: [100, 0, 0, 0, 0],
                    max_damage: [200, 0, 0, 0, 0],
                    damage_damage_type: 0,
                },
            ),
            (
                ITEM_OH_ENTRY,
                ItemWeaponTemplateEntry {
                    dmg_variance: 0.0,
                    item_delay: 1_500,
                    min_damage: [60, 0, 0, 0, 0],
                    max_damage: [120, 0, 0, 0, 0],
                    damage_damage_type: 0,
                },
            ),
        ]));

        let (send_tx, send_rx) = flume::bounded(512);
        let (realm_tx, _realm_rx) = flume::bounded(512);
        let (cmd_tx, _cmd_rx) = flume::bounded(64);
        let (_pkt_tx, pkt_rx) = flume::bounded(8);
        let player_guid = ObjectGuid::create_player(1, 20_001);
        let creature_guid = ObjectGuid::create_creature_like_cpp(1, 0, 20_002, 20_002);
        let mh_guid = ObjectGuid::create_item(1, 20_101);
        let oh_guid = ObjectGuid::create_item(1, 20_102);
        let pos = Position::new(10.0, 10.0, 0.0, 0.0);

        let canonical = shared_map_manager();
        canonical.lock().unwrap().create_world_map(0, 0);

        let mut player = Player::new(Some(1), false);
        let u = player.unit_mut();
        u.world_mut().object_mut().create(player_guid);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_level(player_level as u8);
        u.set_max_health(10_000);
        u.set_health(10_000);
        u.set_death_state(DeathState::Alive);
        u.set_faction(1);
        u.set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 2_600);
        u.set_base_attack_time_like_cpp(WeaponAttackType::OffAttack, 1_500);
        u.world_mut().object_mut().add_to_world();

        let make_equipped_weapon = |guid: ObjectGuid, entry: u32, slot: u8| {
            let mut item = Item::new(0);
            item.initialize_created_state(ItemCreateInfo {
                guid,
                item_id: entry,
                context: ItemContext::None,
                owner: Some(player_guid),
                max_durability: 100,
                expiration: 0,
                spell_charges: [0; 5],
            });
            item.set_slot(slot);
            item
        };
        let mh_item = make_equipped_weapon(mh_guid, ITEM_MH_ENTRY, EQUIPMENT_SLOT_MAINHAND);
        let oh_item = make_equipped_weapon(oh_guid, ITEM_OH_ENTRY, EQUIPMENT_SLOT_OFFHAND);
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_in_slot_like_cpp(
                EQUIPMENT_SLOT_MAINHAND,
                PlayerInventoryItem {
                    guid: mh_guid,
                    entry_id: ITEM_MH_ENTRY,
                    db_guid: 20_101,
                    inventory_type: Some(21),
                },
            );
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_in_slot_like_cpp(
                EQUIPMENT_SLOT_OFFHAND,
                PlayerInventoryItem {
                    guid: oh_guid,
                    entry_id: ITEM_OH_ENTRY,
                    db_guid: 20_102,
                    inventory_type: Some(22),
                },
            );
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(mh_item);
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(oh_item);

        let handle = {
            let mut guard = canonical.lock().unwrap();
            let handle = guard
                .install_detached_player_like_cpp(Box::new(player))
                .unwrap();
            guard
                .attach_player_like_cpp(handle, MapKey::new(0, 0), pos)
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
                .relocate(Position::new(12.0, 10.0, 0.0, 0.0));
            creature.unit_mut().set_level(creature_level as u8);
            creature.unit_mut().set_max_health(5_000);
            creature.unit_mut().set_health(5_000);
            creature.unit_mut().set_death_state(DeathState::Alive);
            creature.unit_mut().set_faction(14);
            creature.unit_mut().world_mut().object_mut().add_to_world();
            creature.set_combat_log_stats_like_cpp(CreatureCombatLogStatsLikeCpp {
                armor: 0,
                ..Default::default()
            });
            let map = guard.find_map_mut(0, 0).unwrap().map_mut();
            map.insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
                .unwrap();
            handle
        };

        let mut session = WorldSession::new(
            200,
            "ENCH_TEST".into(),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".into(),
            pkt_rx,
            send_tx.clone(),
            build_dispatch_table(),
        );
        let registry = Arc::new(PlayerRegistry::new());
        session.set_canonical_map_manager(Arc::clone(&canonical));
        session.set_player_registry(Arc::clone(&registry));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
            core.current_map_id = 0;
            core.install_realm_send_channel_for_test(realm_tx.clone());
        }
        session.set_state(SessionState::LoggedIn);
        {
            let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
            cat.spell_catalogs.spell_store = Some(spell);
            cat.spell_catalogs.spell_misc_store =
                Some(Arc::new(SpellMiscStore::from_entries(misc_entries)));
            cat.spell_catalogs.spell_duration_store = Some(duration);
            cat.spell_catalogs.spell_item_enchantment_store = Some(enchant_store);
            cat.spell_catalogs.spell_enchant_proc_store = Some(enchant_proc_store);
            cat.spell_catalogs.serverside_spell_store =
                Some(Arc::new(ServersideSpellStoreLikeCpp::default()));
            cat.spell_catalogs.spell_area_store =
                Some(Arc::new(wow_data::SpellAreaStoreLikeCpp::default()));
            cat.items.stats_store = Some(item_stats);
            cat.quests.store = Some(Arc::new(wow_data::quest::QuestStore::default()));
        }
        let _ = SessionHubHostLikeCpp::core(&session).with_owned_player_mut_like_cpp(|player| {
            let mut spells = player.spell_runtime_like_cpp().clone();
            spells.set_row_authority_like_cpp(true, true);
            player.replace_spell_runtime_like_cpp(spells);
            player
                .gameplay_state_mut()
                .quests
                .set_status_authority_complete_like_cpp(true);
            player
                .unit_mut()
                .subsystems_mut()
                .auras
                .set_persisted_player_aura_authority_complete_like_cpp(true);
            player
                .inventory_runtime_mut_like_cpp()
                .set_equipment_inventory_authority_complete_like_cpp(true);
        });

        registry.register_or_replace(
            player_guid,
            PlayerSessionRegistrationLikeCpp {
                identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                    "Enchanter",
                    200,
                    0,
                    0,
                    1,
                    4,
                    0,
                    0,
                    "enUS",
                    Some(handle),
                ),
                placement: PlayerDirectoryPlacementLikeCpp {
                    map_id: 0,
                    instance_id: 0,
                    position: pos,
                    is_in_world: true,
                    level: player_level as u8,
                    is_alive: true,
                },
                active_loot_rolls: Vec::new(),
                send_tx,
                realm_send_tx: realm_tx,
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

        Self {
            session,
            rx_inst: send_rx,
            player_guid,
            creature_guid,
            mh_guid,
            oh_guid,
            item_gen: ObjectGuidGenerator::new(HighGuid::Item, 1),
            spawns: CreatureSpawnCatalogsLikeCpp::default(),
        }
    }

    fn drain_inst(&self) -> Vec<(u16, Vec<u8>)> {
        let mut out = Vec::new();
        while let Ok(raw) = self.rx_inst.try_recv() {
            if raw.len() >= 2 {
                out.push((u16::from_le_bytes([raw[0], raw[1]]), raw));
            }
        }
        out
    }

    async fn cast_on_item(&mut self, spell_id: i32, item_guid: ObjectGuid) {
        let mut target_data = SpellTargetData::default();
        target_data.item = item_guid;
        let cast_id = ObjectGuid::create_world_object(
            HighGuid::Cast,
            0,
            1,
            0,
            0,
            spell_id as u32,
            rand::random::<i64>().abs().max(1),
        );
        execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            &mut self.session,
            &self.item_gen,
            &self.spawns,
            spell_id,
            self.player_guid,
            cast_id,
            SpellCastVisual {
                spell_visual_id: 0,
                script_visual_id: 0,
            },
            target_data,
            SpellCastMetadata::default(),
        )
        .await
        .expect("cast enchant spell");
    }

    fn mh_enchant(&self, slot: EnchantmentSlot) -> (i32, u32) {
        self.session
            .core()
            .with_owned_player_like_cpp(|p| {
                let e = p
                    .inventory_runtime_like_cpp()
                    .item_objects()
                    .get(&self.mh_guid)
                    .unwrap()
                    .data()
                    .enchantments[slot as usize];
                (e.id, e.duration)
            })
            .unwrap()
    }
}

fn decode_enchant_logs(
    pkts: &[(u16, Vec<u8>)],
) -> Vec<(ObjectGuid, ObjectGuid, ObjectGuid, i32, i32, i32)> {
    pkts.iter()
        .filter(|(op, _)| *op == ServerOpcodes::EnchantmentLog as u16)
        .map(|(_, raw)| {
            let mut p = WorldPacket::from_bytes(raw);
            assert_eq!(
                p.read_uint16().unwrap(),
                ServerOpcodes::EnchantmentLog as u16
            );
            let owner = p.read_packed_guid().unwrap();
            let caster = p.read_packed_guid().unwrap();
            let item = p.read_packed_guid().unwrap();
            let item_id = p.read_int32().unwrap();
            let enchant = p.read_int32().unwrap();
            let slot = p.read_int32().unwrap();
            (owner, caster, item, item_id, enchant, slot)
        })
        .collect()
}

fn decode_time_updates(pkts: &[(u16, Vec<u8>)]) -> Vec<(ObjectGuid, u32, u32)> {
    pkts.iter()
        .filter(|(op, _)| *op == ServerOpcodes::ItemEnchantTimeUpdate as u16)
        .map(|(_, raw)| {
            let mut p = WorldPacket::from_bytes(raw);
            assert_eq!(
                p.read_uint16().unwrap(),
                ServerOpcodes::ItemEnchantTimeUpdate as u16
            );
            let item = p.read_packed_guid().unwrap();
            let dur = p.read_uint32().unwrap();
            let slot = p.read_uint32().unwrap();
            let _owner = p.read_packed_guid().unwrap();
            (item, dur, slot)
        })
        .collect()
}

#[tokio::test]
async fn enchant_effects_log_values_held_duration_precedence_and_live_expiry() {
    let mut h = P2200Harness::new(80, 80);

    // 1) Permanent enchant apply + replace logs old(EMPTY) + new(player), respects DO_NOT_LOG, sends UpdateObject VALUES.
    h.cast_on_item(SPELL_APPLY_PERM_OLD, h.mh_guid).await;
    let pkts1 = h.drain_inst();
    assert_eq!(
        decode_enchant_logs(&pkts1),
        vec![(
            h.player_guid,
            h.player_guid,
            h.mh_guid,
            ITEM_MH_ENTRY as i32,
            ENCH_PERM_OLD as i32,
            0
        )]
    );
    assert!(
        pkts1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
    );

    h.cast_on_item(SPELL_APPLY_PERM_NEW, h.mh_guid).await;
    let pkts2 = h.drain_inst();
    assert_eq!(
        decode_enchant_logs(&pkts2),
        vec![
            (
                h.player_guid,
                ObjectGuid::EMPTY,
                h.mh_guid,
                ITEM_MH_ENTRY as i32,
                ENCH_PERM_OLD as i32,
                0
            ),
            (
                h.player_guid,
                h.player_guid,
                h.mh_guid,
                ITEM_MH_ENTRY as i32,
                ENCH_PERM_NEW as i32,
                0
            ),
        ]
    );

    // DO_NOT_LOG suppresses new enchant log while still logging removal of old normal enchant.
    h.cast_on_item(SPELL_APPLY_NO_LOG, h.mh_guid).await;
    let pkts3 = h.drain_inst();
    assert_eq!(
        decode_enchant_logs(&pkts3),
        vec![(
            h.player_guid,
            ObjectGuid::EMPTY,
            h.mh_guid,
            ITEM_MH_ENTRY as i32,
            ENCH_PERM_NEW as i32,
            0
        )]
    );

    // 2) SPELL_EFFECT_ENCHANT_HELD_ITEM (92) duration precedence: DB2 duration (45s) > base_points (12s) > default (10s); 14792 -> 300s!
    h.cast_on_item(SPELL_HELD_WITH_DB2_DUR, ObjectGuid::EMPTY)
        .await;
    let pkts_db2 = h.drain_inst();
    assert_eq!(
        h.mh_enchant(EnchantmentSlot::EnhancementTemporary),
        (ENCH_TEMP_POISON as i32, 45_000)
    );
    assert_eq!(decode_time_updates(&pkts_db2), vec![(h.mh_guid, 45, 1)]);

    // Partial tick (20s) keeps enchant active with 25s left; expiry tick (30s) clears item & emits UpdateObject VALUES.
    assert_eq!(tick_player_enchant_time_like_cpp(&mut h.session, 20_000), 0);
    assert_eq!(
        h.mh_enchant(EnchantmentSlot::EnhancementTemporary).0,
        ENCH_TEMP_POISON as i32
    );
    let _ = h.drain_inst();
    assert_eq!(tick_player_enchant_time_like_cpp(&mut h.session, 30_000), 1);
    assert_eq!(h.mh_enchant(EnchantmentSlot::EnhancementTemporary), (0, 0));
    let pkts_exp = h.drain_inst();
    assert!(
        pkts_exp
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16),
        "expired temp enchant must emit ItemData::Enchantment UpdateObject VALUES"
    );

    // Base points fallback (25s), default fallback (10s), and Venomhide Poison 14792 (300s).
    h.cast_on_item(SPELL_HELD_WITH_BP_DUR, ObjectGuid::EMPTY)
        .await;
    assert_eq!(
        h.mh_enchant(EnchantmentSlot::EnhancementTemporary),
        (ENCH_TEMP_POISON as i32, 25_000)
    );
    assert_eq!(tick_player_enchant_time_like_cpp(&mut h.session, 25_000), 1);

    h.cast_on_item(SPELL_HELD_DEFAULT_DUR, ObjectGuid::EMPTY)
        .await;
    assert_eq!(
        h.mh_enchant(EnchantmentSlot::EnhancementTemporary),
        (ENCH_TEMP_POISON as i32, 10_000)
    );
    assert_eq!(tick_player_enchant_time_like_cpp(&mut h.session, 10_000), 1);

    h.cast_on_item(SPELL_VENOMHIDE_POISON, ObjectGuid::EMPTY)
        .await;
    assert_eq!(
        h.mh_enchant(EnchantmentSlot::EnhancementTemporary),
        (ENCH_TEMP_POISON as i32, 300_000)
    );
    let _ = h.drain_inst();

    // CancelTempEnchantment clears the temp enchant, removes its tracked duration, and emits UpdateObject VALUES.
    let cancel_entry = registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::CancelTempEnchantment)
        .expect("CancelTempEnchantment registered");
    let mut cancel_pkt = WorldPacket::new_empty();
    cancel_pkt.write_int32(i32::from(EQUIPMENT_SLOT_MAINHAND));
    (cancel_entry.handler)(
        &mut h.session,
        &SessionHandlerCatalogsLikeCpp::default(),
        cancel_pkt,
    )
    .await;
    assert_eq!(h.mh_enchant(EnchantmentSlot::EnhancementTemporary), (0, 0));
    assert_eq!(
        tick_player_enchant_time_like_cpp(&mut h.session, 300_000),
        0
    );
    let pkts_cancel = h.drain_inst();
    assert!(
        pkts_cancel
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16),
        "CancelTempEnchantment must publish ItemData::Enchantment UpdateObject VALUES"
    );
}

#[tokio::test]
async fn offhand_ppm_white_hit_shiv_positive_self_target_limit60_and_broken_guard() {
    let mut h = P2200Harness::new(80, 70);

    // Install OH PPM enchant (6.0 PPM, OH item delay = 1500 ms -> floor(1500 * 6 / 600) = 15.0%, NOT MH 26.0%!)
    h.session.core().with_owned_player_mut_like_cpp(|p| {
        let oh = p
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&h.oh_guid)
            .unwrap();
        oh.set_enchantment(
            EnchantmentSlot::EnhancementPermanent,
            ENCH_OFFHAND_PPM as i32,
            0,
            0,
        );
        // Install MH WHITE_HIT positive buff + temp poison
        let mh = p
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&h.mh_guid)
            .unwrap();
        mh.set_enchantment(
            EnchantmentSlot::EnhancementPermanent,
            ENCH_CRUSADER_BUFF as i32,
            0,
            0,
        );
        mh.set_enchantment(
            EnchantmentSlot::EnhancementTemporary,
            ENCH_TEMP_POISON as i32,
            60_000,
            0,
        );
    });

    // 1) Offhand swing rolls exact OH PPM chance (15.0%), never MH speed (26.0%).
    let mut observed_oh_chances = Vec::new();
    let oh_event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: h.player_guid,
        action_target_guid: h.creature_guid,
        type_mask_actor: [
            PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP | PROC_FLAG_OFF_HAND_WEAPON_SWING_LIKE_CPP,
            0,
        ],
        spell_type_mask: PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
        spell_phase_mask: PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: PROC_HIT_NORMAL_LIKE_CPP,
        school_mask: 1,
        weapon_speed_ms: Some(1_500),
        is_offhand_attack: true,
        damage_amount: 100,
        ..Default::default()
    };
    let oh_summary = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut h.session,
        &h.item_gen,
        &h.spawns,
        &oh_event,
        Instant::now(),
        &mut |chance| {
            observed_oh_chances.push(chance);
            true
        },
    )
    .await;
    assert_eq!(
        observed_oh_chances,
        vec![15.0],
        "OH PPM must use 1500ms delay (15%), not MH 2600ms (26%)"
    );
    assert_eq!(
        oh_summary.triggered_spells,
        vec![SPELL_PROC_OFFHAND_STRIKE],
        "single-roll contract must fire once"
    );

    // 2) MH white swing: positive ENCH_CRUSADER_BUFF casts on SELF (player aura), hostile poison casts on VICTIM; MISS triggers neither.
    let miss_event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: h.player_guid,
        action_target_guid: h.creature_guid,
        type_mask_actor: [
            PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP | PROC_FLAG_MAIN_HAND_WEAPON_SWING_LIKE_CPP,
            0,
        ],
        hit_mask: PROC_HIT_MISS_LIKE_CPP,
        ..Default::default()
    };
    let miss_summary = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut h.session,
        &h.item_gen,
        &h.spawns,
        &miss_event,
        Instant::now(),
        &mut |_| true,
    )
    .await;
    assert!(
        miss_summary.triggered_spells.is_empty(),
        "MISS must not trigger default HitMask enchants"
    );

    let mh_white = ProcEventRuntimeInfoLikeCpp {
        actor_guid: h.player_guid,
        action_target_guid: h.creature_guid,
        type_mask_actor: [
            PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP | PROC_FLAG_MAIN_HAND_WEAPON_SWING_LIKE_CPP,
            0,
        ],
        hit_mask: PROC_HIT_NORMAL_LIKE_CPP,
        ..Default::default()
    };
    let mh_summary = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut h.session,
        &h.item_gen,
        &h.spawns,
        &mh_white,
        Instant::now(),
        &mut |_| true,
    )
    .await;
    assert_eq!(
        mh_summary.triggered_spells,
        vec![SPELL_PROC_POSITIVE_BUFF, SPELL_PROC_HOSTILE_POISON]
    );
    let player_has_buff = h
        .session
        .core()
        .with_owned_player_like_cpp(|p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_PROC_POSITIVE_BUFF)
        })
        .unwrap();
    assert!(
        player_has_buff,
        "positive weapon enchant spell must self-target player"
    );

    // 3) Yellow melee ability (Shiv 5938): skips ENCHANT_PROC_ATTR_WHITE_HIT (Crusader), forces 100% chance on TEMP poison!
    let mut shiv_chances = Vec::new();
    let shiv_event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: h.player_guid,
        action_target_guid: h.creature_guid,
        type_mask_actor: [PROC_FLAG_DEAL_MELEE_ABILITY_LIKE_CPP, 0],
        hit_mask: PROC_HIT_NORMAL_LIKE_CPP,
        triggering_spell_id: Some(SPELL_ROGUE_SHIV),
        ..Default::default()
    };
    let shiv_summary = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut h.session,
        &h.item_gen,
        &h.spawns,
        &shiv_event,
        Instant::now(),
        &mut |c| {
            shiv_chances.push(c);
            c >= 100.0
        },
    )
    .await;
    assert_eq!(
        shiv_chances,
        vec![100.0],
        "Shiv (5938) must skip WHITE_HIT enchant and force 100% on temp poison"
    );
    assert_eq!(
        shiv_summary.triggered_spells,
        vec![SPELL_PROC_HOSTILE_POISON]
    );

    // 4) ENCHANT_PROC_ATTR_LIMIT_60 (0x02) on lvl 70 target scales 100 base dmg -> 60 dmg (40% reduction)!
    h.session.core().with_owned_player_mut_like_cpp(|p| {
        let mh = p
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&h.mh_guid)
            .unwrap();
        mh.set_enchantment(
            EnchantmentSlot::EnhancementPermanent,
            ENCH_LIMIT_60 as i32,
            0,
            0,
        );
        mh.clear_enchantment(EnchantmentSlot::EnhancementTemporary);
    });
    let hp_before = h
        .session
        .core()
        .read_world_creature_like_cpp(h.creature_guid, |c| c.unit().data().health)
        .unwrap();
    let l60_summary = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut h.session,
        &h.item_gen,
        &h.spawns,
        &mh_white,
        Instant::now(),
        &mut |_| true,
    )
    .await;
    assert_eq!(l60_summary.triggered_spells, vec![SPELL_PROC_LIMIT_60_DMG]);
    let hp_after = h
        .session
        .core()
        .read_world_creature_like_cpp(h.creature_guid, |c| c.unit().data().health)
        .unwrap();
    assert_eq!(
        hp_before - hp_after,
        60,
        "ENCHANT_PROC_ATTR_LIMIT_60 must scale 100 base damage to 60 against level 70"
    );

    // 5) Broken weapon (durability == 0, max_durability > 0) suppresses all weapon combat procs.
    h.session.core().with_owned_player_mut_like_cpp(|p| {
        let mh = p
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&h.mh_guid)
            .unwrap();
        mh.set_durability(0);
    });
    let broken_summary = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut h.session,
        &h.item_gen,
        &h.spawns,
        &mh_white,
        Instant::now(),
        &mut |_| true,
    )
    .await;
    assert!(
        broken_summary.triggered_spells.is_empty(),
        "broken weapon must not proc combat enchants"
    );
}
