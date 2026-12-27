// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.144 end-to-end integration tests (`L3` / `#48`):
//! 1. Batch 6 item/loot consumers:
//!    - `CreateHeirloomItem (222)` reading C++ `metadata.misc[0]`, heirloom ownership gate
//!      (unowned denied; owned creates item + emits `SMSG_ITEM_PUSH_RESULT`).
//!    - `RechargeItem (66)` reading C++ `effect_item_type` (`ItemEffectStore` charge restore).
//!    - `CreateRandomItem (59)` rolling `LootStoreKind::Spell` (`LootStores`) + backpack push.
//!    - Bounded re-queue of `UnlockGuildVaultTab (173)` (with `LaunchQuestChoice (205)`
//!      now consumed live in P2.145).
//! 2. Batch 7 item-replace & world GO consumers:
//!    - `SummonChangeItem (34)` reading C++ `effect_item_type`, preserving permanent & temporary
//!      enchantments and proportional durability loss in-place, plus negative missing-cast-item gate.
//!    - `SummonTransDoor (50)` spawning `GameObject` with caster `PhaseShift` inheritance and
//!      `SPELL_AURA_OVERRIDE_SUMMONED_OBJECT (258)` entry override.
//! 3. Batch 7 `CreateConversation (219)` / `CreatePrivateConversation (267)` (`ConversationScript`
//!    `Create` + `Start` outside `MapManager`, public vs private owner) and Batch 6
//!    `SkinPlayerCorpse (116)` (`Player::RemovedInsignia` BG corpse-to-bones +
//!    `CORPSE_DYNFLAG_LOOTABLE`, plus negative non-BG/non-Wintergrasp gate).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::item::EnchantmentSlot;
use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::map::{MAP_BATTLEGROUND, MAP_COMMON};
use wow_data::spell::aura_types::SPELL_AURA_OVERRIDE_SUMMONED_OBJECT;
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_CREATE_CONVERSATION, SPELL_EFFECT_CREATE_HEIRLOOM_ITEM,
    SPELL_EFFECT_CREATE_PRIVATE_CONVERSATION, SPELL_EFFECT_CREATE_RANDOM_ITEM,
    SPELL_EFFECT_LAUNCH_QUEST_CHOICE, SPELL_EFFECT_RECHARGE_ITEM, SPELL_EFFECT_SKIN_PLAYER_CORPSE,
    SPELL_EFFECT_SUMMON_CHANGE_ITEM, SPELL_EFFECT_TRANS_DOOR, SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB,
};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    ConversationActorRowLikeCpp, ConversationDataStoreLikeCpp, ConversationLineEntryLikeCpp,
    ConversationLineTemplateLikeCpp, ConversationTemplateRowLikeCpp, DifficultyStore,
    EffectiveCoreSpellDb2StoresLikeCpp, GameObjectTemplateLifecycleRecordLikeCpp,
    GameObjectTemplateLifecycleStoreLikeCpp, ItemEffectEntry, ItemEffectStore,
    ItemSparseTemplateEntry, ItemStatsStore, MapEntry, MapStore, SpellCategoryStore,
    SpellClassOptionsStore, SpellDurationStore, SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, CORPSE_DYNFLAG_LOOTABLE, Corpse, CorpseType, Item, Player,
    PlayerInventoryItem, RepresentedAuraEffectAmountLikeCpp, SpellCastMetadata,
};
use wow_loot::{LootStore, LootStoreItem, LootStoreKind, LootStores, LootTemplateRow};
use wow_map::{MapKey, MapManager, PlayerHandle};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData, TargetLocation};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::session::{
    ConversationScriptEventKindLikeCpp, SessionHubHostLikeCpp, SessionState,
    global_conversation_script_registry_like_cpp,
};
use wow_world_spell::{
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    take_and_classify_spell_batch_signals_like_cpp,
};

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn db2_eff(
    id: u32,
    spell_id: i32,
    effect: u32,
    aura: i32,
    bp: i32,
    m1: i32,
    m2: i32,
    item_type: u32,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: aura as i16,
        effect_aura_period: 0,
        effect_attributes: 0,
        effect_amplitude: 0.0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_item_type: item_type as i32,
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
        effect_misc_value: [m1, m2],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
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
                aura_type: (eff.effect_aura != 0).then_some(i32::from(eff.effect_aura)),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: eff.effect,
                    effect_aura: i32::from(eff.effect_aura),
                    effect_base_points: eff.effect_base_points,
                    effect_misc_value_1: eff.effect_misc_value[0],
                    effect_misc_value_2: eff.effect_misc_value[1],
                    ..Default::default()
                }],
            },
        );
        effs.push(eff);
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
            attributes: attrs,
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
            spell_id: sid as u32,
        });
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

fn make_session(
    account_id: u32,
    player_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    map_type: i8,
    spell_store: Arc<wow_data::SpellStore>,
    spell_misc_store: Arc<SpellMiscStore>,
) -> (
    WorldSession,
    Arc<Mutex<MapManager>>,
    PlayerHandle,
    flume::Receiver<Vec<u8>>,
) {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(u32::from(map_id), instance_id);
        let mut player = Box::new(Player::new(Some(u64::from(account_id)), false));
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(10_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(
            h,
            MapKey::new(u32::from(map_id), instance_id),
            Position::new(10.0, 10.0, 0.0, 1.0),
        )
        .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let mut session = WorldSession::new(
        account_id,
        format!("P2144_{account_id}"),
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
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.spell_catalogs.spell_misc_store = Some(spell_misc_store);
        cat.spell_catalogs.spell_duration_store =
            Some(Arc::new(SpellDurationStore::from_entries([])));
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
        cat.maps.store = Some(Arc::new(MapStore::from_entries([MapEntry {
            id: u32::from(map_id),
            instance_type: map_type,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }])));
    }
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
    (session, manager, handle, srx)
}

async fn exec_spell(
    session: &mut WorldSession,
    hc: &SessionHandlerCatalogsLikeCpp,
    spell_id: i32,
    target_guid: ObjectGuid,
    target_data: SpellTargetData,
    metadata: SpellCastMetadata,
) {
    let cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, spell_id as u32, 1);
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        hc.id_generators.item.as_ref(),
        hc.creature_spawns.as_ref(),
        spell_id,
        target_guid,
        cast_id,
        SpellCastVisual::default(),
        target_data,
        metadata,
    )
    .await
    .expect("spell execution succeeds");
}

fn sparse_template(max_stack: i32, max_durability: u32) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [0; 4],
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
        max_durability,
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
        container_slots: 0,
        inventory_type: 0,
    }
}

#[tokio::test]
async fn p2_144_batch6_heirloom_recharge_random_item_and_bounded_requeue() {
    const SPELL_HEIRLOOM: i32 = 144_001;
    const SPELL_RECHARGE: i32 = 144_002;
    const SPELL_RANDOM_LOOT: i32 = 144_003;
    const SPELL_GUILD_TAB: i32 = 144_004;
    const SPELL_QUEST_CHOICE: i32 = 144_005;
    const ITEM_HEIRLOOM: u32 = 42_943;
    const ITEM_CHARGED: u32 = 12_345;
    const ITEM_RANDOM_REWARD: u32 = 33_445;

    let (spell_store, spell_misc_store) = build_spell_store(vec![
        (
            SPELL_HEIRLOOM,
            [0; 15],
            db2_eff(
                1,
                SPELL_HEIRLOOM,
                SPELL_EFFECT_CREATE_HEIRLOOM_ITEM,
                0,
                0,
                0,
                0,
                0,
            ),
        ),
        (
            SPELL_RECHARGE,
            [0; 15],
            db2_eff(
                2,
                SPELL_RECHARGE,
                SPELL_EFFECT_RECHARGE_ITEM,
                0,
                0,
                0,
                0,
                ITEM_CHARGED,
            ),
        ),
        (
            SPELL_RANDOM_LOOT,
            [0; 15],
            db2_eff(
                3,
                SPELL_RANDOM_LOOT,
                SPELL_EFFECT_CREATE_RANDOM_ITEM,
                0,
                0,
                0,
                0,
                0,
            ),
        ),
        (
            SPELL_GUILD_TAB,
            [0; 15],
            db2_eff(
                4,
                SPELL_GUILD_TAB,
                SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB,
                0,
                7,
                0,
                0,
                0,
            ),
        ),
        (
            SPELL_QUEST_CHOICE,
            [0; 15],
            db2_eff(
                5,
                SPELL_QUEST_CHOICE,
                SPELL_EFFECT_LAUNCH_QUEST_CHOICE,
                0,
                0,
                321,
                0,
                0,
            ),
        ),
    ]);

    let p_guid = ObjectGuid::create_player(1, 144_001);
    let (mut session, manager, handle, srx) = make_session(
        144_001,
        p_guid,
        0,
        0,
        MAP_COMMON,
        spell_store,
        spell_misc_store,
    );

    // Install ItemEffectStore for RechargeItem + LootStores(Spell) for CreateRandomItem.
    session.set_item_effect_store(Arc::new(ItemEffectStore::from_entries([ItemEffectEntry {
        id: 1,
        legacy_slot_index: 0,
        trigger_type: 0,
        charges: 5,
        cooldown_msec: 0,
        category_cooldown_msec: 0,
        spell_category_id: 0,
        spell_id: 999,
        chr_specialization_id: 0,
        parent_item_id: ITEM_CHARGED,
    }])));
    let mut spell_loot = LootStore::for_kind_like_cpp(LootStoreKind::Spell);
    spell_loot
        .load_rows_like_cpp(
            [LootTemplateRow {
                entry: SPELL_RANDOM_LOOT as u32,
                item: LootStoreItem {
                    item_id: ITEM_RANDOM_REWARD,
                    reference: 0,
                    chance: 100.0,
                    needs_quest: false,
                    loot_mode: 1,
                    group_id: 0,
                    min_count: 2,
                    max_count: 2,
                },
            }],
            |_| true,
        )
        .unwrap();
    let mut loot_stores = LootStores::new();
    loot_stores.insert(LootStoreKind::Spell, spell_loot);
    session.set_loot_stores(Arc::new(loot_stores));
    session.set_item_stats_store(Arc::new(ItemStatsStore::from_sparse_templates([(
        ITEM_RANDOM_REWARD,
        sparse_template(20, 0),
    )])));

    // Put a depleted ITEM_CHARGED (0 charges) in slot 23.
    let charged_guid = ObjectGuid::create_item(1, 144_901);
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            let mut item = Item::new(0);
            item.object_mut().create(charged_guid);
            item.object_mut().set_entry(ITEM_CHARGED);
            item.set_owner_guid(p_guid);
            item.set_slot(23);
            item.set_count(1);
            item.set_spell_charges(0, 0);
            let inv = p.inventory_runtime_mut_like_cpp();
            inv.store_item_object_like_cpp(item);
            inv.store_item_in_slot_like_cpp(
                23,
                PlayerInventoryItem {
                    guid: charged_guid,
                    entry_id: ITEM_CHARGED,
                    db_guid: 144_901,
                    inventory_type: None,
                },
            );
        })
        .unwrap();

    let hc = SessionHandlerCatalogsLikeCpp::default();
    let heirloom_meta = SpellCastMetadata {
        misc: [ITEM_HEIRLOOM as i32, 0],
        ..Default::default()
    };

    // 1. Negative gate: unowned heirloom creates nothing.
    let _ = drain_opcodes(&srx);
    exec_spell(
        &mut session,
        &hc,
        SPELL_HEIRLOOM,
        p_guid,
        SpellTargetData::default(),
        heirloom_meta,
    )
    .await;
    assert!(
        !drain_opcodes(&srx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ItemPushResult as u16),
        "unowned heirloom must not be created"
    );

    // 2. Grant heirloom ownership -> casting with metadata.misc[0] creates item + emits ItemPushResult.
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.add_heirloom_like_cpp(ITEM_HEIRLOOM as i32, 0);
        })
        .unwrap();
    let _ = drain_opcodes(&srx);
    exec_spell(
        &mut session,
        &hc,
        SPELL_HEIRLOOM,
        p_guid,
        SpellTargetData::default(),
        heirloom_meta,
    )
    .await;
    assert!(
        drain_opcodes(&srx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ItemPushResult as u16),
        "owned heirloom must emit ItemPushResult"
    );
    let has_heirloom = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            p.inventory_runtime_like_cpp()
                .inventory_items()
                .values()
                .any(|r| r.entry_id == ITEM_HEIRLOOM)
        })
        .unwrap();
    assert!(has_heirloom, "created heirloom must be in backpack");

    // 3. RechargeItem (66) restores charges via effect_item_type from 0 -> 5.
    exec_spell(
        &mut session,
        &hc,
        SPELL_RECHARGE,
        p_guid,
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;
    let recharged = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            p.inventory_runtime_like_cpp()
                .item_objects()
                .get(&charged_guid)
                .unwrap()
                .data()
                .spell_charges[0]
        })
        .unwrap();
    assert_eq!(recharged, 5);

    // 4. CreateRandomItem (59) rolls LootStoreKind::Spell and adds 2 items to backpack.
    let _ = drain_opcodes(&srx);
    exec_spell(
        &mut session,
        &hc,
        SPELL_RANDOM_LOOT,
        p_guid,
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;
    assert!(
        drain_opcodes(&srx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ItemPushResult as u16),
        "CreateRandomItem must emit ItemPushResult"
    );
    let reward_qty: u32 = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            let inv = p.inventory_runtime_like_cpp();
            inv.inventory_items()
                .values()
                .filter(|r| r.entry_id == ITEM_RANDOM_REWARD)
                .map(|r| inv.item_objects().get(&r.guid).map_or(0, Item::count))
                .sum()
        })
        .unwrap();
    assert_eq!(reward_qty, 2);

    // 5. Bounded re-queue: UnlockGuildVaultTab (173) stays queued; LaunchQuestChoice (205)
    //    is consumed live in P2.145 (no longer left in remaining_batch6).
    exec_spell(
        &mut session,
        &hc,
        SPELL_GUILD_TAB,
        p_guid,
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;
    exec_spell(
        &mut session,
        &hc,
        SPELL_QUEST_CHOICE,
        p_guid,
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;
    let plan = take_and_classify_spell_batch_signals_like_cpp(p_guid);
    assert_eq!(plan.unlock_guild_vault_tabs, vec![6]);
    assert!(plan.remaining_batch6.is_empty());
}

#[tokio::test]
async fn p2_144_batch7_summon_change_item_and_trans_door_with_override_258() {
    const SPELL_CHANGE_ITEM: i32 = 144_101;
    const SPELL_TRANS_DOOR: i32 = 144_102;
    const AURA_OVERRIDE_GO: i32 = 144_103;
    const OLD_ITEM: u32 = 55_001;
    const NEW_ITEM: u32 = 55_002;
    const BASE_GO: u32 = 180_101;
    const OVERRIDE_GO: u32 = 180_102;

    let (spell_store, spell_misc_store) = build_spell_store(vec![
        (
            SPELL_CHANGE_ITEM,
            [0; 15],
            db2_eff(
                1,
                SPELL_CHANGE_ITEM,
                SPELL_EFFECT_SUMMON_CHANGE_ITEM,
                0,
                0,
                0,
                0,
                NEW_ITEM,
            ),
        ),
        (
            SPELL_TRANS_DOOR,
            [0; 15],
            db2_eff(
                2,
                SPELL_TRANS_DOOR,
                SPELL_EFFECT_TRANS_DOOR,
                0,
                0,
                BASE_GO as i32,
                0,
                0,
            ),
        ),
        (
            AURA_OVERRIDE_GO,
            [0; 15],
            db2_eff(
                3,
                AURA_OVERRIDE_GO,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_OVERRIDE_SUMMONED_OBJECT,
                0,
                BASE_GO as i32,
                OVERRIDE_GO as i32,
                0,
            ),
        ),
    ]);

    let p_guid = ObjectGuid::create_player(1, 144_101);
    let (mut session, manager, handle, srx) = make_session(
        144_101,
        p_guid,
        0,
        0,
        MAP_COMMON,
        spell_store,
        spell_misc_store,
    );
    session.set_item_stats_store(Arc::new(ItemStatsStore::from_sparse_templates([(
        NEW_ITEM,
        sparse_template(1, 80),
    )])));
    let go_tpl = |entry: u32| GameObjectTemplateLifecycleRecordLikeCpp {
        entry,
        go_type: 0,
        display_id: 100,
        name: format!("GO_{entry}"),
        size: 1.0,
        data: [0; wow_entities::MAX_GAMEOBJECT_DATA],
        content_tuning_id: 0,
        ai_name: String::new(),
        script_name: String::new(),
        string_id: String::new(),
        addon: None,
    };
    session.set_gameobject_template_lifecycle_store(Arc::new(
        GameObjectTemplateLifecycleStoreLikeCpp::from_templates([
            go_tpl(BASE_GO),
            go_tpl(OVERRIDE_GO),
        ]),
    ));

    // Seed old item in slot 25 with permanent+temp enchants and 50/100 durability (50% loss).
    let old_guid = ObjectGuid::create_item(1, 144_910);
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.set_player_aura_authority_complete_like_cpp(true);
            let mut item = Item::new(0);
            item.object_mut().create(old_guid);
            item.object_mut().set_entry(OLD_ITEM);
            item.set_owner_guid(p_guid);
            item.set_slot(25);
            item.set_count(1);
            item.set_max_durability(100);
            item.set_durability(50);
            item.set_enchantment(EnchantmentSlot::EnhancementPermanent, 700, 0, 0);
            item.set_enchantment(EnchantmentSlot::EnhancementTemporary, 701, 60_000, 3);
            let inv = p.inventory_runtime_mut_like_cpp();
            inv.store_item_object_like_cpp(item);
            inv.store_item_in_slot_like_cpp(
                25,
                PlayerInventoryItem {
                    guid: old_guid,
                    entry_id: OLD_ITEM,
                    db_guid: 144_910,
                    inventory_type: None,
                },
            );
        })
        .unwrap();

    let hc = SessionHandlerCatalogsLikeCpp::default();
    // 1. Negative gate: SummonChangeItem without cast_item_guid leaves old item intact.
    exec_spell(
        &mut session,
        &hc,
        SPELL_CHANGE_ITEM,
        p_guid,
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .with_player_like_cpp(handle, |p| p
                .inventory_runtime_like_cpp()
                .inventory_items()
                .get(&25)
                .unwrap()
                .entry_id)
            .unwrap(),
        OLD_ITEM
    );

    // 2. SummonChangeItem WITH cast_item_guid replaces in-place, preserving enchants & 50% durability (40/80).
    let _ = drain_opcodes(&srx);
    exec_spell(
        &mut session,
        &hc,
        SPELL_CHANGE_ITEM,
        p_guid,
        SpellTargetData::default(),
        SpellCastMetadata {
            cast_item_guid: Some(old_guid),
            ..Default::default()
        },
    )
    .await;
    assert!(
        drain_opcodes(&srx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ItemPushResult as u16)
    );
    let (new_entry, perm_id, temp_id, dur, max_dur, old_gone) = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            let inv = p.inventory_runtime_like_cpp();
            let rec = inv.inventory_items().get(&25).unwrap();
            let obj = inv.item_objects().get(&rec.guid).unwrap();
            (
                rec.entry_id,
                obj.data().enchantments[EnchantmentSlot::EnhancementPermanent as usize].id,
                obj.data().enchantments[EnchantmentSlot::EnhancementTemporary as usize].id,
                obj.data().durability,
                obj.data().max_durability,
                !inv.item_objects().contains_key(&old_guid),
            )
        })
        .unwrap();
    assert_eq!(
        (new_entry, perm_id, temp_id, dur, max_dur, old_gone),
        (NEW_ITEM, 700, 701, 40, 80, true)
    );

    // 3. SummonTransDoor (50) spawns BASE_GO at dst_location, then with aura 258 spawns OVERRIDE_GO.
    let dst = SpellTargetData {
        dst_location: Some(TargetLocation {
            transport: ObjectGuid::EMPTY,
            position: Position::new(22.0, 33.0, 1.0, 0.0),
        }),
        ..Default::default()
    };
    exec_spell(
        &mut session,
        &hc,
        SPELL_TRANS_DOOR,
        p_guid,
        dst.clone(),
        SpellCastMetadata::default(),
    )
    .await;
    let base_count = {
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        map.nearby_cell_guids_like_cpp(22.0, 33.0, 100.0)
            .all_guids()
            .into_iter()
            .filter(|g| {
                map.get_typed_game_object(*g)
                    .is_some_and(|go| go.world().object().entry() == BASE_GO)
            })
            .count()
    };
    assert_eq!(base_count, 1);

    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.insert_player_visible_aura_like_cpp(AuraApplicationLikeCpp {
                spell_id: AURA_OVERRIDE_GO,
                difficulty_id: 0,
                caster_guid: p_guid,
                slot: 0,
                duration_total: 60_000,
                duration_remaining: 60_000,
                stack_count: 1,
                aura_flags: 0,
                effect_mask: 0x01,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: 0,
                represented_effect_amounts: vec![RepresentedAuraEffectAmountLikeCpp {
                    effect_index: 0,
                    amount: 0,
                }],
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at: Instant::now(),
            });
        })
        .unwrap();
    exec_spell(
        &mut session,
        &hc,
        SPELL_TRANS_DOOR,
        p_guid,
        dst,
        SpellCastMetadata::default(),
    )
    .await;
    let override_count = {
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        map.nearby_cell_guids_like_cpp(22.0, 33.0, 100.0)
            .all_guids()
            .into_iter()
            .filter(|g| {
                map.get_typed_game_object(*g)
                    .is_some_and(|go| go.world().object().entry() == OVERRIDE_GO)
            })
            .count()
    };
    assert_eq!(
        override_count, 1,
        "SPELL_AURA_OVERRIDE_SUMMONED_OBJECT (258) must override TransDoor entry"
    );
}

#[tokio::test]
async fn p2_144_conversations_and_skin_player_corpse_bg_and_world_gates() {
    const SPELL_CONV_PUB: i32 = 144_201;
    const SPELL_CONV_PRIV: i32 = 144_202;
    const SPELL_SKIN_CORPSE: i32 = 144_203;
    const CONV_ID: u32 = 77_144;

    let (spell_store, spell_misc_store) = build_spell_store(vec![
        (
            SPELL_CONV_PUB,
            [0; 15],
            db2_eff(
                1,
                SPELL_CONV_PUB,
                SPELL_EFFECT_CREATE_CONVERSATION,
                0,
                0,
                CONV_ID as i32,
                0,
                0,
            ),
        ),
        (
            SPELL_CONV_PRIV,
            [0; 15],
            db2_eff(
                2,
                SPELL_CONV_PRIV,
                SPELL_EFFECT_CREATE_PRIVATE_CONVERSATION,
                0,
                0,
                CONV_ID as i32,
                0,
                0,
            ),
        ),
        (
            SPELL_SKIN_CORPSE,
            [0; 15],
            db2_eff(
                3,
                SPELL_SKIN_CORPSE,
                SPELL_EFFECT_SKIN_PLAYER_CORPSE,
                0,
                0,
                0,
                0,
                0,
            ),
        ),
    ]);

    let p_guid = ObjectGuid::create_player(1, 144_201);
    let victim_guid = ObjectGuid::create_player(1, 144_202);
    let (mut bg_session, bg_mgr, _h, _srx) = make_session(
        144_201,
        p_guid,
        489,
        144,
        MAP_BATTLEGROUND,
        Arc::clone(&spell_store),
        Arc::clone(&spell_misc_store),
    );

    let conv_store = Arc::new(ConversationDataStoreLikeCpp::from_sources_like_cpp(
        [ConversationLineEntryLikeCpp {
            id: 1001,
            broadcast_text_id: 1,
            spell_visual_kit_id: 0,
            additional_duration_ms: 2500,
            next_conversation_line_id: 0,
            anim_kit_id: 0,
            speech_type: 0,
            start_animation: 0,
            end_animation: 0,
        }],
        [ConversationLineTemplateLikeCpp {
            id: 1001,
            ui_camera_id: 0,
            actor_idx: 0,
            flags: 0,
            chat_type: 0,
        }],
        [ConversationActorRowLikeCpp {
            conversation_id: CONV_ID,
            conversation_actor_id: 50,
            conversation_actor_guid: 0,
            idx: 0,
            creature_id: 1234,
            creature_display_info_id: 5678,
            no_actor_object: 1,
            active_player_object: 0,
        }],
        [ConversationTemplateRowLikeCpp {
            id: CONV_ID,
            first_line_id: 1001,
            texture_kit_id: 7,
            flags: 0,
            script_name: "p2_144_conv_script".to_string(),
        }],
        |_| true,
        |_| false,
        |_| true,
    ));
    wow_world::install_conversation_store_like_cpp(&mut bg_session, conv_store);

    let script_events = Arc::new(Mutex::new(Vec::new()));
    let se_clone = Arc::clone(&script_events);
    global_conversation_script_registry_like_cpp().register_handler_like_cpp(
        "p2_144_conv_script",
        Arc::new(move |ev| {
            se_clone.lock().unwrap().push((ev.kind, ev.conversation_id));
        }),
    );

    let hc = SessionHandlerCatalogsLikeCpp::default();
    exec_spell(
        &mut bg_session,
        &hc,
        SPELL_CONV_PUB,
        p_guid,
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;
    exec_spell(
        &mut bg_session,
        &hc,
        SPELL_CONV_PRIV,
        p_guid,
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;
    global_conversation_script_registry_like_cpp()
        .unregister_handler_like_cpp("p2_144_conv_script");

    let convs: Vec<(u32, ObjectGuid, usize)> = {
        let mgr = bg_mgr.lock().unwrap();
        let map = mgr.find_map(489, 144).unwrap().map();
        map.nearby_cell_guids_like_cpp(10.0, 10.0, 100.0)
            .all_guids()
            .into_iter()
            .filter_map(|g| {
                map.with_conversation_like_cpp(g, |c| {
                    (
                        c.world().object().entry(),
                        c.private_object_owner(),
                        c.data().lines.len(),
                    )
                })
            })
            .collect()
    };
    assert_eq!(convs.len(), 2);
    assert!(
        convs
            .iter()
            .any(|&(id, priv_owner, lines)| id == CONV_ID && priv_owner.is_empty() && lines == 1)
    );
    assert!(
        convs
            .iter()
            .any(|&(id, priv_owner, lines)| id == CONV_ID && priv_owner == p_guid && lines == 1)
    );
    assert_eq!(
        *script_events.lock().unwrap(),
        vec![
            (ConversationScriptEventKindLikeCpp::Create, CONV_ID),
            (ConversationScriptEventKindLikeCpp::Start, CONV_ID),
            (ConversationScriptEventKindLikeCpp::Create, CONV_ID),
            (ConversationScriptEventKindLikeCpp::Start, CONV_ID),
        ]
    );

    // SkinPlayerCorpse (116) on BG map converts dead enemy player corpse to lootable bones.
    let corpse_guid = ObjectGuid::create_world_object(HighGuid::Corpse, 0, 1, 489, 0, 0, 144_555);
    {
        let mut mgr = bg_mgr.lock().unwrap();
        let map = mgr.find_map_mut(489, 144).unwrap().map_mut();
        let mut corpse = Corpse::new_at(CorpseType::ResurrectablePvp, 100);
        corpse.world_mut().object_mut().create(corpse_guid);
        corpse.world_mut().set_map(489, 144).unwrap();
        corpse
            .world_mut()
            .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
        corpse.set_owner_guid(victim_guid);
        map.add_corpse_to_map_like_cpp(corpse).unwrap();
    }
    exec_spell(
        &mut bg_session,
        &hc,
        SPELL_SKIN_CORPSE,
        corpse_guid,
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;
    {
        let mgr = bg_mgr.lock().unwrap();
        let map = mgr.find_map(489, 144).unwrap().map();
        assert!(
            map.corpse_guid_by_player_like_cpp(victim_guid).is_none(),
            "resurrectable corpse must be converted to bones"
        );
        let bones = map
            .get_typed_corpse(corpse_guid)
            .expect("bones with same counter must exist");
        assert_eq!(bones.corpse_type(), CorpseType::Bones);
        assert_ne!(bones.data().dynamic_flags & CORPSE_DYNFLAG_LOOTABLE, 0);
    }

    // Negative gate: SkinPlayerCorpse on normal map (0) outside Wintergrasp leaves corpse untouched.
    let (mut world_session, world_mgr, _wh, _wsrx) = make_session(
        144_209,
        p_guid,
        0,
        0,
        MAP_COMMON,
        spell_store,
        spell_misc_store,
    );
    let world_corpse = ObjectGuid::create_world_object(HighGuid::Corpse, 0, 1, 0, 0, 0, 144_556);
    {
        let mut mgr = world_mgr.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mut corpse = Corpse::new_at(CorpseType::ResurrectablePvp, 100);
        corpse.world_mut().object_mut().create(world_corpse);
        corpse.world_mut().set_map(0, 0).unwrap();
        corpse
            .world_mut()
            .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
        corpse.set_owner_guid(victim_guid);
        map.add_corpse_to_map_like_cpp(corpse).unwrap();
    }
    exec_spell(
        &mut world_session,
        &hc,
        SPELL_SKIN_CORPSE,
        world_corpse,
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;
    assert_eq!(
        world_mgr
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .corpse_guid_by_player_like_cpp(victim_guid),
        Some(world_corpse),
        "non-BG non-Wintergrasp map must NOT convert corpse on SkinPlayerCorpse"
    );
}
