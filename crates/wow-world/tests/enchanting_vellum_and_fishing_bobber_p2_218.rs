// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.218 integration tests:
//! 1. Enchanting Vellum scrolls (`Spell::EffectEnchantItemPerm` `Item::IsVellum()`,
//!    `Item::IsFitToSpellRequirements` vellum bypass, `Spell::CheckCast` anti-exploit
//!    `ITEM_FLAG_NO_REAGENT_COST -> TotemCategory`, full-bag `InvFull + DontReport`,
//!    and scroll apply without craft skill-up + clearing `BOP_TRADEABLE`).
//! 2. Canonical `Map` `GAMEOBJECT_TYPE_FISHING_NODE` bobber lifecycle (`SpellEffects.cpp:4450-4471`,
//!    `GameObject.cpp:1297-1310, 1354-1366, 2835-2925`): `NotReady` spawn + `ChannelObjects[0]`
//!    VALUES update, world-loop splash `SMSG_GAME_OBJECT_CUSTOM_ANIM(0)` (`INSTANCE`, packed GUID)
//!    to nearby same-phase viewers, ready-click catch clearing `spell_id` & keeping bobber open,
//!    early-click `SMSG_FISH_NOT_HOOKED` (`REALM`), timeout `SMSG_FISH_ESCAPED` (`REALM`),
//!    wrong-owner click rejection, and channel-cancel bobber despawn.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::item::{EnchantmentSlot, ItemFieldFlags};
use wow_constants::{
    DeathState, InventoryResult, ServerOpcodes, SpellCastResult, SpellItemEnchantmentFlags,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::item::stats::{
    ITEM_FLAG_NO_REAGENT_COST_LIKE_CPP, ITEM_FLAG3_CAN_STORE_ENCHANTS_LIKE_CPP,
    ItemSparseTemplateEntry,
};
use wow_data::spell::spell_effect_types as et;
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesStore, SpellCooldownsStore,
    SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, GameObjectTemplateLifecycleRecordLikeCpp,
    GameObjectTemplateLifecycleStoreLikeCpp, ItemRecord, ItemStatsStore, ItemStore, MapEntry,
    MapStore, ServersideSpellStoreLikeCpp, SkillLineAbilityRecord, SkillStore, SpellDurationEntry,
    SpellDurationStore, SpellEffectInfo, SpellEquippedItemsEntry, SpellEquippedItemsStore,
    SpellInfo, SpellItemEnchantmentEntry, SpellItemEnchantmentStore, SpellStore,
};
use wow_entities::{
    GAMEOBJECT_TYPE_FISHING_NODE, GoState, Item, LootState, MAX_GAMEOBJECT_DATA, Player,
    PlayerInventoryItem, PlayerSkillLoadState, PlayerSkillRecord, SpellCastMetadata,
};
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::{
    FISHING_BOBBER_READY_TIME_SECS_LIKE_CPP, tick_live_fishing_bobbers_on_maps_at_unix_like_cpp,
};
use wow_world_entities::{
    CreatureSpawnCatalogsLikeCpp, WorldEntitiesHostLikeCpp,
    use_represented_gameobject_fishing_node_like_cpp,
};
use wow_world_spell::{
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    finish_or_cancel_active_channel_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const SPELL_ENCHANT_CHEST: i32 = 44_623;
const SPELL_FISHING: i32 = 7_620;
const ENCHANT_ID_SUPER_STATS: i32 = 3_252;
const ITEM_ARMOR_VELLUM: u32 = 38_682;
const ITEM_ENCHANT_SCROLL: u32 = 38_909;
const ITEM_CHEST_ARMOR: u32 = 40_550;
const ITEM_SWORD_WRONG_CLASS: u32 = 40_551;
const GO_ENTRY_FISHING_BOBBER: u32 = 35_591;

struct TestStores {
    spell_store: Arc<SpellStore>,
    misc_store: Arc<SpellMiscStore>,
    dur_store: Arc<SpellDurationStore>,
    item_store: Arc<ItemStore>,
    stats_store: Arc<ItemStatsStore>,
    equipped_store: Arc<SpellEquippedItemsStore>,
    enchant_store: Arc<SpellItemEnchantmentStore>,
    skill_store: Arc<SkillStore>,
    go_templates: Arc<GameObjectTemplateLifecycleStoreLikeCpp>,
}

fn sparse_tpl(flags0: u32, flags2: u32, stackable: i32, inv_type: i8) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [flags0, 0, flags2, 0],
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
        inventory_type: inv_type,
    }
}

fn item_rec(id: u32, class_id: u8, subclass_id: u8, inv_type: i8) -> ItemRecord {
    ItemRecord {
        id,
        class_id,
        subclass_id,
        material: 0,
        inventory_type: inv_type,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

fn db2_misc(id: u32, spell_id: i32, dur_idx: u16, attr1: u32) -> SpellMiscEntry {
    let mut attributes = [0i32; 15];
    attributes[1] = attr1 as i32;
    SpellMiscEntry {
        id,
        attributes,
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index: dur_idx,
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

fn db2_eff(id: u32, spell_id: i32, effect: u32, misc0: i32, item_type: i32) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura: 0,
        effect_aura_period: 0,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_die_sides: 0,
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
        effect_misc_value: [misc0, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [0; 2],
        spell_id: spell_id as u32,
    }
}

fn build_stores() -> TestStores {
    let misc_entries = vec![
        db2_misc(1, SPELL_ENCHANT_CHEST, 0, 0),
        db2_misc(2, SPELL_FISHING, 1, 0x0000_0004), // SPELL_ATTR1_IS_CHANNELED
    ];
    let eff_entries = vec![
        db2_eff(
            1,
            SPELL_ENCHANT_CHEST,
            et::SPELL_EFFECT_ENCHANT_ITEM,
            ENCHANT_ID_SUPER_STATS,
            ITEM_ENCHANT_SCROLL as i32,
        ),
        db2_eff(
            2,
            SPELL_FISHING,
            et::SPELL_EFFECT_TRANS_DOOR,
            GO_ENTRY_FISHING_BOBBER as i32,
            0,
        ),
    ];
    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_ENCHANT_CHEST as u32, 0u8),
        (SPELL_FISHING as u32, 0u8),
    ]);
    for eff in &eff_entries {
        let sid = eff.spell_id as i32;
        base.insert(
            sid,
            SpellInfo {
                spell_id: sid,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: eff.effect,
                effect_base_points: 0,
                effect_bonus_coefficient: 0.0,
                aura_type: None,
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: eff.effect,
                    effect_misc_value_1: eff.effect_misc_value[0],
                    ..Default::default()
                }],
            },
        );
    }
    let spell_store = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries(misc_entries.clone()),
            SpellEffectDb2Store::from_entries(eff_entries),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    let dur_store = Arc::new(SpellDurationStore::from_entries([SpellDurationEntry {
        id: 1,
        duration: 22_000,
        duration_per_level: 0,
        max_duration: 22_000,
    }]));
    let item_store = Arc::new(ItemStore::from_records([
        item_rec(ITEM_ARMOR_VELLUM, 7, 12, 0),
        item_rec(ITEM_ENCHANT_SCROLL, 0, 6, 0),
        item_rec(ITEM_CHEST_ARMOR, 4, 1, 5),
        item_rec(ITEM_SWORD_WRONG_CLASS, 2, 7, 13),
    ]));
    let stats_store = Arc::new(ItemStatsStore::from_sparse_and_random_property_templates(
        [
            (
                ITEM_ARMOR_VELLUM,
                sparse_tpl(0, ITEM_FLAG3_CAN_STORE_ENCHANTS_LIKE_CPP, 20, 0),
            ),
            (
                ITEM_ENCHANT_SCROLL,
                sparse_tpl(ITEM_FLAG_NO_REAGENT_COST_LIKE_CPP, 0, 20, 0),
            ),
            (ITEM_CHEST_ARMOR, sparse_tpl(0, 0, 1, 5)),
            (ITEM_SWORD_WRONG_CLASS, sparse_tpl(0, 0, 1, 13)),
        ],
        [],
    ));
    let equipped_store = Arc::new(SpellEquippedItemsStore::from_entries([
        SpellEquippedItemsEntry {
            id: 1,
            spell_id: SPELL_ENCHANT_CHEST,
            equipped_item_class: 4,
            equipped_item_inv_types: 1 << 5,
            equipped_item_subclass: 0,
        },
    ]));
    let enchant_store = Arc::new(SpellItemEnchantmentStore::from_entries([
        SpellItemEnchantmentEntry {
            id: ENCHANT_ID_SUPER_STATS as u32,
            effect_arg: [0; 3],
            effect_scaling_points: [0.0; 3],
            effect_points_min: [0; 3],
            item_visual: 0,
            flags: SpellItemEnchantmentFlags::empty(),
            required_skill_id: 0,
            required_skill_rank: 0,
            item_level: 0,
            charges: 0,
            effect: [0; 3],
            condition_id: 0,
            min_level: 0,
            max_level: 0,
        },
    ]));
    let skill_store = Arc::new(SkillStore::from_skill_line_abilities_like_cpp([
        SkillLineAbilityRecord {
            id: 1,
            race_mask: 0,
            skill_line: 333,
            spell: SPELL_ENCHANT_CHEST,
            min_skill_line_rank: 1,
            class_mask: 0,
            supercedes_spell: 0,
            acquire_method: 0,
            trivial_rank_high: 450,
            trivial_rank_low: 450,
            flags: 0,
            num_skill_ups: 1,
            skillup_skill_line_id: 333,
        },
    ]));
    let go_templates = Arc::new(GameObjectTemplateLifecycleStoreLikeCpp::from_templates([
        GameObjectTemplateLifecycleRecordLikeCpp {
            entry: GO_ENTRY_FISHING_BOBBER,
            go_type: GAMEOBJECT_TYPE_FISHING_NODE,
            display_id: 668,
            name: "Fishing Bobber".into(),
            size: 1.0,
            data: [0; MAX_GAMEOBJECT_DATA],
            content_tuning_id: 0,
            ai_name: String::new(),
            script_name: String::new(),
            string_id: String::new(),
            addon: None,
        },
    ]));
    TestStores {
        spell_store,
        misc_store: Arc::new(SpellMiscStore::from_entries(misc_entries)),
        dur_store,
        item_store,
        stats_store,
        equipped_store,
        enchant_store,
        skill_store,
        go_templates,
    }
}

fn spawn_session(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    pos: Position,
    stores: &TestStores,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
) {
    let guid = ObjectGuid::create_player(1, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_faction(1);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
        let tomb = player.non_durable_skill_tombstones_like_cpp().clone();
        player.replace_skill_records_like_cpp(
            vec![PlayerSkillRecord {
                skill_line_id: 333,
                step: 1,
                current_value: 300,
                max_value: 450,
                profession_slot: -1,
                state: PlayerSkillLoadState::Unchanged,
            }],
            true,
            false,
            None,
            tomb,
        );
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };
    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, rx_realm) = flume::bounded(256);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    session.set_item_store(Arc::clone(&stores.item_store));
    session.set_item_stats_store(Arc::clone(&stores.stats_store));
    session.set_skill_store(Arc::clone(&stores.skill_store));
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(Arc::clone(&stores.spell_store));
        cat.spell_catalogs.spell_misc_store = Some(Arc::clone(&stores.misc_store));
        cat.spell_catalogs.spell_duration_store = Some(Arc::clone(&stores.dur_store));
        cat.spell_catalogs.serverside_spell_store =
            Some(Arc::new(ServersideSpellStoreLikeCpp::default()));
        cat.spell_catalogs.spell_equipped_items_store = Some(Arc::clone(&stores.equipped_store));
        cat.spell_catalogs.spell_item_enchantment_store = Some(Arc::clone(&stores.enchant_store));
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
        cat.gameobject_template_lifecycle_store_like_cpp = Some(Arc::clone(&stores.go_templates));
    }
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                account_id,
                0,
                0,
                1,
                1,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: tx_inst,
            realm_send_tx: tx_realm,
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
    (session, rx_inst, rx_realm, guid)
}

fn add_backpack_item(
    session: &mut WorldSession,
    player_guid: ObjectGuid,
    slot: u8,
    entry: u32,
    count: u32,
    guid_counter: i64,
    bop_tradeable: bool,
) -> ObjectGuid {
    let item_guid = ObjectGuid::create_item(1, guid_counter);
    let _ = session.core().mutate_canonical_player_like_cpp(|player| {
        let mut item = Item::new(0);
        item.object_mut().create(item_guid);
        item.object_mut().set_entry(entry);
        item.set_owner_guid(player_guid);
        item.set_contained_in(player_guid);
        item.set_slot(slot);
        item.set_count(count);
        if bop_tradeable {
            item.set_item_flag(ItemFieldFlags::BOP_TRADEABLE);
        }
        let inv = player.inventory_runtime_mut_like_cpp();
        inv.store_item_object_like_cpp(item);
        inv.store_item_in_slot_like_cpp(
            slot,
            PlayerInventoryItem {
                guid: item_guid,
                entry_id: entry,
                db_guid: guid_counter as u64,
                inventory_type: None,
            },
        );
        let _ = player.store_top_level_item(slot, item_guid);
    });
    item_guid
}

fn read_skill(session: &WorldSession, skill_id: u32) -> u16 {
    session
        .core()
        .with_owned_player_like_cpp(|p| {
            p.skill_records_like_cpp()
                .iter()
                .find(|r| r.skill_line_id == skill_id)
                .map(|r| r.current_value)
                .unwrap_or(0)
        })
        .unwrap_or(0)
}

fn cast_guid(spell_id: i32, counter: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, spell_id as u32, counter)
}

#[tokio::test]
async fn enchanting_vellum_scroll_creation_anti_exploit_and_skillup_gates_like_cpp() {
    let stores = build_stores();
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let (mut session, rx_inst, rx_realm, guid) = spawn_session(
        &canonical,
        &registry,
        218_001,
        218_001,
        "Enchanter",
        Position::new(0.0, 0.0, 0.0, 0.0),
        &stores,
    );
    let spawns = CreatureSpawnCatalogsLikeCpp::default();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 50_000);

    let base_slot = wow_entities::INVENTORY_SLOT_ITEM_START;
    let vellum_guid = add_backpack_item(
        &mut session,
        guid,
        base_slot,
        ITEM_ARMOR_VELLUM,
        3,
        218_100,
        false,
    );
    let chest_guid = add_backpack_item(
        &mut session,
        guid,
        base_slot + 1,
        ITEM_CHEST_ARMOR,
        1,
        218_101,
        true,
    );
    let sword_guid = add_backpack_item(
        &mut session,
        guid,
        base_slot + 2,
        ITEM_SWORD_WRONG_CLASS,
        1,
        218_102,
        false,
    );
    while rx_inst.try_recv().is_ok() {}
    while rx_realm.try_recv().is_ok() {}

    // 1. Positive: cast Enchant Chest on Vellum -> consumes 1 vellum (3 -> 2), creates scroll
    //    `38909` with `SMSG_ITEM_PUSH_RESULT`, awards +1 Enchanting skill (300 -> 301), vellum unenchanted.
    let target_vellum = SpellTargetData {
        item: vellum_guid,
        ..Default::default()
    };
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_ENCHANT_CHEST,
        ObjectGuid::EMPTY,
        cast_guid(SPELL_ENCHANT_CHEST, 1),
        SpellCastVisual::default(),
        target_vellum.clone(),
        SpellCastMetadata {
            from_client: true,
            ..Default::default()
        },
    )
    .await;

    let (vellum_count, vellum_enchant, scroll_count) = session
        .core()
        .with_owned_player_like_cpp(|p| {
            let inv = p.inventory_runtime_like_cpp();
            let v = inv.item_objects().get(&vellum_guid).unwrap();
            let scrolls: u32 = inv
                .item_objects()
                .values()
                .filter(|i| i.object().entry() == ITEM_ENCHANT_SCROLL)
                .map(|i| i.count())
                .sum();
            (
                v.count(),
                v.data().enchantments[EnchantmentSlot::EnhancementPermanent as usize].id,
                scrolls,
            )
        })
        .unwrap();
    assert_eq!(vellum_count, 2);
    assert_eq!(vellum_enchant, 0);
    assert_eq!(scroll_count, 1);
    assert_eq!(read_skill(&session, 333), 301);
    assert!(
        std::iter::from_fn(|| rx_realm.try_recv().ok())
            .any(|raw| WorldPacket::from_bytes(&raw).server_opcode()
                == Some(ServerOpcodes::ItemPushResult)),
        "vellum scroll creation must emit SMSG_ITEM_PUSH_RESULT"
    );

    // 2. Anti-exploit negative: casting from the created scroll (`ITEM_FLAG_NO_REAGENT_COST`)
    //    onto a vellum must fail with `SpellCastResult::TotemCategory` and NOT consume vellum!
    let cast_from_scroll = SpellCastMetadata {
        from_client: true,
        cast_item_entry: Some(ITEM_ENCHANT_SCROLL),
        ..Default::default()
    };
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_ENCHANT_CHEST,
        ObjectGuid::EMPTY,
        cast_guid(SPELL_ENCHANT_CHEST, 2),
        SpellCastVisual::default(),
        target_vellum.clone(),
        cast_from_scroll,
    )
    .await;
    let cast_fail_reason = std::iter::from_fn(|| rx_inst.try_recv().ok()).find_map(|raw| {
        let mut p = WorldPacket::from_bytes(&raw);
        if p.read_uint16().ok()? == ServerOpcodes::CastFailed as u16 {
            let _cast_id = p.read_packed_guid().ok()?;
            let _spell_id = p.read_int32().ok()?;
            let _visual = SpellCastVisual::read(&mut p).ok()?;
            let reason = p.read_int32().ok()?;
            Some(reason)
        } else {
            None
        }
    });
    assert_eq!(
        cast_fail_reason,
        Some(SpellCastResult::TotemCategory as i32)
    );
    assert_eq!(
        session.core().with_owned_player_like_cpp(|p| {
            p.inventory_runtime_like_cpp()
                .item_objects()
                .get(&vellum_guid)
                .unwrap()
                .count()
        }),
        Some(2)
    );

    // 3. Scroll onto real Chest armor succeeds WITHOUT granting craft skill-up (stays 301) and clears BOP_TRADEABLE!
    let target_chest = SpellTargetData {
        item: chest_guid,
        ..Default::default()
    };
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_ENCHANT_CHEST,
        ObjectGuid::EMPTY,
        cast_guid(SPELL_ENCHANT_CHEST, 3),
        SpellCastVisual::default(),
        target_chest,
        cast_from_scroll,
    )
    .await;
    let (chest_enchant, chest_bop_tradeable) = session
        .core()
        .with_owned_player_like_cpp(|p| {
            let c = p
                .inventory_runtime_like_cpp()
                .item_objects()
                .get(&chest_guid)
                .unwrap();
            (
                c.data().enchantments[EnchantmentSlot::EnhancementPermanent as usize].id,
                c.has_item_flag(ItemFieldFlags::BOP_TRADEABLE),
            )
        })
        .unwrap();
    assert_eq!(chest_enchant, ENCHANT_ID_SUPER_STATS);
    assert!(!chest_bop_tradeable);
    assert_eq!(read_skill(&session, 333), 301);

    // 4. Non-vellum wrong-class item (Sword) rejected by `Item::IsFitToSpellRequirements` (`BadTargets`).
    while rx_inst.try_recv().is_ok() {}
    while rx_realm.try_recv().is_ok() {}
    let target_sword = SpellTargetData {
        item: sword_guid,
        ..Default::default()
    };
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_ENCHANT_CHEST,
        ObjectGuid::EMPTY,
        cast_guid(SPELL_ENCHANT_CHEST, 4),
        SpellCastVisual::default(),
        target_sword,
        SpellCastMetadata {
            from_client: true,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        session.core().with_owned_player_like_cpp(|p| {
            p.inventory_runtime_like_cpp()
                .item_objects()
                .get(&sword_guid)
                .unwrap()
                .data()
                .enchantments[EnchantmentSlot::EnhancementPermanent as usize]
                .id
        }),
        Some(0)
    );

    // 5. Full backpack rejects enchanting vellum with `InventoryChangeFailure(InvFull)` + `DontReport`.
    let _ = session.core().mutate_canonical_player_like_cpp(|p| {
        for obj in p
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .values_mut()
        {
            if obj.object().entry() == ITEM_ENCHANT_SCROLL {
                obj.set_count(20);
            }
        }
    });
    let backpack_end = base_slot + wow_entities::INVENTORY_DEFAULT_SIZE;
    for slot in (base_slot + 3)..backpack_end {
        if session.core().with_owned_player_like_cpp(|p| {
            p.inventory_runtime_like_cpp()
                .inventory_items()
                .contains_key(&slot)
        }) == Some(false)
        {
            add_backpack_item(
                &mut session,
                guid,
                slot,
                ITEM_CHEST_ARMOR,
                1,
                218_200 + i64::from(slot),
                false,
            );
        }
    }
    while rx_inst.try_recv().is_ok() {}
    while rx_realm.try_recv().is_ok() {}
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_ENCHANT_CHEST,
        ObjectGuid::EMPTY,
        cast_guid(SPELL_ENCHANT_CHEST, 5),
        SpellCastVisual::default(),
        target_vellum,
        SpellCastMetadata {
            from_client: true,
            ..Default::default()
        },
    )
    .await;
    let pkts: Vec<Vec<u8>> = std::iter::from_fn(|| rx_realm.try_recv().ok()).collect();
    assert!(pkts.iter().any(|raw| {
        let mut p = WorldPacket::from_bytes(raw);
        p.read_uint16().ok() == Some(ServerOpcodes::InventoryChangeFailure as u16)
            && p.read_uint8().ok() == Some(InventoryResult::InvFull as u8)
    }));
    assert_eq!(
        session.core().with_owned_player_like_cpp(|p| {
            p.inventory_runtime_like_cpp()
                .item_objects()
                .get(&vellum_guid)
                .unwrap()
                .count()
        }),
        Some(2)
    );
}

#[tokio::test]
async fn canonical_fishing_bobber_spawn_splash_catch_early_escape_and_cancel_like_cpp() {
    let stores = build_stores();
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let fisher_pos = Position::new(10.0, 20.0, 5.0, 0.0);
    let (mut fisher, rx_inst, rx_realm, fisher_guid) = spawn_session(
        &canonical, &registry, 218_010, 218_010, "Fisher", fisher_pos, &stores,
    );
    let (mut bystander, bystander_inst, _bystander_realm, bystander_guid) = spawn_session(
        &canonical,
        &registry,
        218_011,
        218_011,
        "Bystander",
        Position::new(15.0, 20.0, 5.0, 0.0),
        &stores,
    );

    let spawns = CreatureSpawnCatalogsLikeCpp::default();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 60_000);
    let group_fn = |_g: ObjectGuid| None;

    async fn cast_fishing(
        s: &mut WorldSession,
        gen_ref: &ObjectGuidGenerator,
        spawns_ref: &CreatureSpawnCatalogsLikeCpp,
        seq: i64,
    ) {
        let td = SpellTargetData {
            dst_location: Some(wow_packet::packets::spell::TargetLocation {
                transport: ObjectGuid::EMPTY,
                position: Position::new(12.0, 20.0, 4.0, 0.0),
            }),
            ..Default::default()
        };
        let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            s,
            gen_ref,
            spawns_ref,
            SPELL_FISHING,
            ObjectGuid::EMPTY,
            cast_guid(SPELL_FISHING, seq),
            SpellCastVisual::default(),
            td,
            SpellCastMetadata {
                from_client: true,
                ..Default::default()
            },
        )
        .await;
    }

    // 1. Cast Fishing -> canonical bobber spawns in `NotReady` with respawn window, `ChannelObjects[0]` published.
    cast_fishing(&mut fisher, &item_gen, &spawns, 10).await;
    let (bobber_guid, respawn_time) = {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        let nearby = map.nearby_cell_guids_like_cpp(12.0, 20.0, 50.0);
        let guid = nearby
            .grid
            .gameobjects
            .into_iter()
            .find(|&g| {
                map.get_typed_game_object(g)
                    .is_some_and(|go| go.data().type_id == GAMEOBJECT_TYPE_FISHING_NODE as i8)
            })
            .expect("fishing bobber spawned on canonical map");
        let go = map.get_typed_game_object(guid).unwrap();
        assert_eq!(go.owner_guid(), fisher_guid);
        assert_eq!(go.loot_state(), LootState::NotReady);
        assert!(go.respawn_time() > 0);
        (guid, go.respawn_time())
    };
    let saw_channel_values = std::iter::from_fn(|| rx_inst.try_recv().ok()).any(|raw| {
        WorldPacket::from_bytes(&raw).server_opcode() == Some(ServerOpcodes::UpdateObject)
    });
    assert!(
        saw_channel_values,
        "fishing bobber spawn must publish ChannelObjects[0] VALUES update"
    );
    while bystander_inst.try_recv().is_ok() {}

    // 2. Wrong player clicking bobber is rejected.
    assert!(!use_represented_gameobject_fishing_node_like_cpp(
        &mut bystander,
        bobber_guid,
        bystander_guid
    ));

    // 3. World-loop tick past `respawn_time - 5` transitions bobber `NotReady -> Ready` and
    //    broadcasts packed-GUID `SMSG_GAME_OBJECT_CUSTOM_ANIM(0)` to both fisher & bystander!
    let mut dirty = Vec::new();
    let delivered = tick_live_fishing_bobbers_on_maps_at_unix_like_cpp(
        &canonical,
        &registry,
        &group_fn,
        Some(respawn_time - FISHING_BOBBER_READY_TIME_SECS_LIKE_CPP + 1),
        &mut dirty,
    );
    assert_eq!(delivered, 2);
    {
        let mgr = canonical.lock().unwrap();
        let go = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(bobber_guid)
            .unwrap();
        assert_eq!(go.loot_state(), LootState::Ready);
    }
    let check_custom_anim = |rx: &flume::Receiver<Vec<u8>>| {
        std::iter::from_fn(|| rx.try_recv().ok()).any(|raw| {
            let mut p = WorldPacket::from_bytes(&raw);
            p.read_uint16().ok() == Some(ServerOpcodes::GameObjectCustomAnim as u16)
                && p.read_packed_guid().ok() == Some(bobber_guid)
                && p.read_uint32().ok() == Some(0)
                && p.read_bit().ok() == Some(false)
        })
    };
    assert!(
        check_custom_anim(&rx_inst),
        "fisher must receive SMSG_GAME_OBJECT_CUSTOM_ANIM(0)"
    );
    assert!(
        check_custom_anim(&bystander_inst),
        "nearby bystander must receive SMSG_GAME_OBJECT_CUSTOM_ANIM(0)"
    );

    // 4. Clicking while `Ready` activates bobber (`GoState::Active`, `spell_id = 0` so channel end keeps it).
    fisher
        .world_entities_mut()
        .ensure_represented_gameobject_use_state_like_cpp(bobber_guid)
        .fishing_area_level = Some(1);
    fisher
        .world_entities_mut()
        .ensure_represented_gameobject_use_state_like_cpp(bobber_guid)
        .player_fishing_level = Some(450);
    fisher
        .world_entities_mut()
        .ensure_represented_gameobject_use_state_like_cpp(bobber_guid)
        .fishing_roll = Some(1);
    assert!(use_represented_gameobject_fishing_node_like_cpp(
        &mut fisher,
        bobber_guid,
        fisher_guid
    ));
    {
        let mgr = canonical.lock().unwrap();
        let go = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(bobber_guid)
            .unwrap();
        assert_eq!(go.loot_state(), LootState::Activated);
        assert_eq!(go.data().state, GoState::Active as i8);
        assert_eq!(go.spell_id(), 0);
    }
    // Finishing channel after successful catch does NOT delete the caught bobber (`spell_id == 0`)!
    let _ = finish_or_cancel_active_channel_like_cpp(&mut fisher, None);
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(bobber_guid)
            .is_some()
    );
    let _ = canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .remove_from_map_like_cpp(bobber_guid, true);

    // 5. Clicking while `NotReady` sends `SMSG_FISH_NOT_HOOKED` (`REALM`) & marks `JustDeactivated` -> tick despawns.
    cast_fishing(&mut fisher, &item_gen, &spawns, 11).await;
    let bobber2 = {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        map.nearby_cell_guids_like_cpp(12.0, 20.0, 50.0)
            .grid
            .gameobjects
            .into_iter()
            .next()
            .unwrap()
    };
    while rx_realm.try_recv().is_ok() {}
    assert!(use_represented_gameobject_fishing_node_like_cpp(
        &mut fisher,
        bobber2,
        fisher_guid
    ));
    assert!(std::iter::from_fn(|| rx_realm.try_recv().ok()).any(|raw| {
        WorldPacket::from_bytes(&raw).server_opcode() == Some(ServerOpcodes::FishNotHooked)
    }));
    let _ = tick_live_fishing_bobbers_on_maps_at_unix_like_cpp(
        &canonical, &registry, &group_fn, None, &mut dirty,
    );
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(bobber2)
            .is_none()
    );

    // 6. Letting a `Ready` bobber expire sends `SMSG_FISH_ESCAPED` (`0x26D0`, `REALM`) & removes bobber.
    cast_fishing(&mut fisher, &item_gen, &spawns, 12).await;
    let (bobber3, rt3) = {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        let g = map
            .nearby_cell_guids_like_cpp(12.0, 20.0, 50.0)
            .grid
            .gameobjects
            .into_iter()
            .next()
            .unwrap();
        (g, map.get_typed_game_object(g).unwrap().respawn_time())
    };
    while rx_realm.try_recv().is_ok() {}
    let _ = tick_live_fishing_bobbers_on_maps_at_unix_like_cpp(
        &canonical,
        &registry,
        &group_fn,
        Some(rt3 - 4),
        &mut dirty,
    );
    let _ = tick_live_fishing_bobbers_on_maps_at_unix_like_cpp(
        &canonical,
        &registry,
        &group_fn,
        Some(rt3 + 1),
        &mut dirty,
    );
    assert!(std::iter::from_fn(|| rx_realm.try_recv().ok()).any(|raw| {
        WorldPacket::from_bytes(&raw).server_opcode() == Some(ServerOpcodes::FishEscaped)
    }));
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(bobber3)
            .is_none()
    );

    // 7. Canceling active channel before catch despawns the bobber from canonical `Map`.
    cast_fishing(&mut fisher, &item_gen, &spawns, 13).await;
    let bobber4 = {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        map.nearby_cell_guids_like_cpp(12.0, 20.0, 50.0)
            .grid
            .gameobjects
            .into_iter()
            .next()
            .unwrap()
    };
    assert!(finish_or_cancel_active_channel_like_cpp(&mut fisher, None));
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(bobber4)
            .is_none()
    );
}
