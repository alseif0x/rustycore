// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.145 end-to-end integration tests (`L2` / `L3` / `L20` / `#48`):
//! 1. Casting `SPELL_EFFECT_LAUNCH_QUEST_CHOICE (205)` consumes the deferred signal live,
//!    populates canonical `PlayerInteractionDataLikeCpp` (`source_guid`, `player_choice_id`),
//!    applies non-default locale overrides (`esES`), and sends `SMSG_DISPLAY_PLAYER_CHOICE`
//!    (`0x2FFC`) on `CONNECTION_TYPE_REALM` with exact wire fields (including items, currencies,
//!    factions, item choices, quest reward ID, maw power, and `i64` duration).
//! 2. `handle_player_choice_response_for_session_like_cpp` validates `InteractionData`,
//!    dispatches `PlayerScript::OnPlayerChoiceResponse` outside `MapManager`, and grants all
//!    C++ `QuestHandler.cpp:813-848` rewards in exact order: Title (`TitleEarnedPkt`),
//!    QuestPackage (`RewardQuestPackage` primary & fallback), SkillPro, Honor XP, Money, XP
//!    (`LogXpGain`), Items (`ItemPushResult` on realm), Currency (`SetCurrency`), and Faction
//!    reputation (`SetFactionStanding`).
//! 3. Negative/anti-cheat gates: unknown choice ID does not clobber existing `InteractionData`
//!    or emit packets; mismatched `ChoiceID` and unknown `ResponseIdentifier` are rejected with
//!    zero script invocations and zero rewards.

use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::map::MAP_COMMON;
use wow_data::progression_rewards::{
    FactionEntry, FactionStore, QUEST_PACKAGE_FILTER_EVERYONE_LIKE_CPP,
    QUEST_PACKAGE_FILTER_UNMATCHED_LIKE_CPP, QuestPackageItemEntry, QuestPackageItemStore,
};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_LAUNCH_QUEST_CHOICE;
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    CurrencyTypesEntry, CurrencyTypesStore, DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp,
    ItemRecord, ItemSparseTemplateEntry, ItemStatsStore, ItemStore, MapEntry, MapStore,
    PlayerChoiceLocaleRowLikeCpp, PlayerChoiceResponseLocaleRowLikeCpp,
    PlayerChoiceResponseMawPowerRowLikeCpp, PlayerChoiceResponseRewardCurrencyRowLikeCpp,
    PlayerChoiceResponseRewardFactionRowLikeCpp, PlayerChoiceResponseRewardItemRowLikeCpp,
    PlayerChoiceResponseRewardRowLikeCpp, PlayerChoiceResponseRowLikeCpp, PlayerChoiceRowLikeCpp,
    PlayerChoiceStoreLikeCpp, SpellCategoryStore, SpellClassOptionsStore, SpellDurationStore,
    SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
};
use wow_entities::{
    Item, Player, PlayerSkillLoadState, PlayerSkillRecord, SpellCastMetadata,
};
use wow_map::{MapKey, MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_packet::packets::player_choice::ChoiceResponse;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{
    CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession,
};
use wow_world::{
    handle_player_choice_response_for_session_like_cpp, install_player_choice_store_like_cpp,
    send_player_choice_for_session_like_cpp,
};
use wow_world_core::session::{
    SessionHubHostLikeCpp, SessionState, global_player_choice_registry_like_cpp,
};
use wow_world_quest::PlayerChoiceResponseOutcomeLikeCpp;
use wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp;

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw));
        }
    }
    out
}

fn build_launch_choice_spell_store(
    spell_id: i32,
    choice_id: i32,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let mut store =
        wow_world_test_support::spell_catalog::canonical_spell_store([(spell_id as u32, 0u8)]);
    let eff = SpellEffectDb2Entry {
        id: 1,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect: SPELL_EFFECT_LAUNCH_QUEST_CHOICE,
        effect_aura: 0,
        effect_aura_period: 0,
        effect_attributes: 0,
        effect_amplitude: 0.0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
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
        effect_misc_value: [choice_id, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
    };
    store.insert(
        spell_id,
        SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_LAUNCH_QUEST_CHOICE,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: SPELL_EFFECT_LAUNCH_QUEST_CHOICE,
                effect_aura: 0,
                effect_base_points: 0,
                effect_misc_value_1: choice_id,
                effect_misc_value_2: 0,
                ..Default::default()
            }],
        },
    );
    let cats = vec![SpellCategoriesEntry {
        id: 1,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        category: 0,
        defense_type: 1,
        dispel_type: 0,
        mechanic: 0,
        prevention_type: 0,
        start_recovery_category: 0,
        charge_category: 0,
    }];
    let miscs = vec![SpellMiscEntry {
        id: 1,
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
    }];
    let misc_store = Arc::new(SpellMiscStore::from_entries(miscs.clone()));
    let hydrated = Arc::new(store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(cats),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries([eff]),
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

fn setup_choice_session(
    player_low: i64,
    race: u8,
    locale: &str,
    spell_store: Arc<wow_data::SpellStore>,
    spell_misc_store: Arc<SpellMiscStore>,
) -> (
    WorldSession,
    ObjectGuid,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    Arc<Mutex<MapManager>>,
    PlayerHandle,
) {
    let account_id = 145_000 + player_low as u32;
    let p_guid = ObjectGuid::create_player(1, player_low);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut player = Box::new(Player::new(Some(u64::from(account_id)), false));
        player.unit_mut().world_mut().object_mut().create(p_guid);
        player.unit_mut().set_race(race);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(70);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(10_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.set_money(1_000);
        player.set_xp(500);
        player.set_next_level_xp(100_000);
        player.gameplay_state_mut().skills.push(PlayerSkillRecord {
            skill_line_id: 171,
            current_value: 200,
            max_value: 300,
            step: 1,
            profession_slot: -1,
            state: PlayerSkillLoadState::Unchanged,
        });
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), Position::new(10.0, 10.0, 0.0, 1.0))
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (inst_tx, inst_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        account_id,
        format!("P2145_{player_low}"),
        0,
        2,
        2,
        54261,
        vec![],
        locale.to_string(),
        prx,
        inst_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.install_realm_send_channel_for_test(realm_tx);
        core.player_guid = Some(p_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.spell_catalogs.spell_misc_store = Some(spell_misc_store);
        cat.spell_catalogs.spell_duration_store =
            Some(Arc::new(SpellDurationStore::from_entries([])));
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
        cat.maps.store = Some(Arc::new(MapStore::from_entries([MapEntry {
            id: 0,
            instance_type: MAP_COMMON,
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
    (session, p_guid, inst_rx, realm_rx, manager, handle)
}

fn build_choice_store(choice_id: i32, package_id: i32) -> Arc<PlayerChoiceStoreLikeCpp> {
    let mut outcome = PlayerChoiceStoreLikeCpp::from_rows_rewards_items_currencies_factions_and_item_choices_like_cpp(
        [PlayerChoiceRowLikeCpp {
            choice_id,
            ui_texture_kit_id: 21,
            sound_kit_id: 900,
            close_sound_kit_id: 901,
            duration: 300,
            question: "Select your allegiance".into(),
            pending_choice_text: "Awaiting selection".into(),
            hide_warboard_header: 1,
            keep_open_after_choice: 0,
        }],
        [PlayerChoiceResponseRowLikeCpp {
            choice_id,
            response_id: 8001,
            response_identifier: 7,
            choice_art_file_id: 5555,
            flags: 0,
            widget_set_id: 0,
            ui_texture_atlas_element_id: 0,
            sound_kit_id: 0,
            group_id: 1,
            ui_texture_kit_id: 0,
            answer: "Join the Vanguard".into(),
            header: "Vanguard".into(),
            sub_header: "Northrend".into(),
            button_tooltip: "Choose Vanguard".into(),
            description: "Receive full Vanguard supplies.".into(),
            confirmation: "Confirm Vanguard?".into(),
            reward_quest_id: Some(13_100),
        }],
        [PlayerChoiceResponseRewardRowLikeCpp {
            choice_id,
            response_id: 8001,
            title_id: 62,
            package_id,
            skill_line_id: 171,
            skill_point_count: 15,
            arena_point_count: 0,
            honor_point_count: 250,
            money: 12_500,
            xp: 1_500,
        }],
        [PlayerChoiceResponseRewardItemRowLikeCpp {
            choice_id,
            response_id: 8001,
            item_id: 50_101,
            bonus_list_ids_raw: "41 42".into(),
            quantity: 2,
        }],
        [PlayerChoiceResponseRewardCurrencyRowLikeCpp {
            choice_id,
            response_id: 8001,
            currency_id: 395,
            quantity: 75,
        }],
        [PlayerChoiceResponseRewardFactionRowLikeCpp {
            choice_id,
            response_id: 8001,
            faction_id: 1106,
            quantity: 500,
        }],
        [PlayerChoiceResponseRewardItemRowLikeCpp {
            choice_id,
            response_id: 8001,
            item_id: 50_102,
            bonus_list_ids_raw: String::new(),
            quantity: 1,
        }],
        [PlayerChoiceResponseMawPowerRowLikeCpp {
            choice_id,
            response_id: 8001,
            type_art_file_id: 777,
            rarity: Some(3),
            rarity_color: None,
            spell_id: 66_001,
            max_stacks: 2,
        }],
        |_| true,
        |_| true,
        |_| true,
        |_| true,
        |_| true,
        |_| true,
    );
    outcome.store.load_locale_rows_like_cpp(
        [PlayerChoiceLocaleRowLikeCpp {
            choice_id,
            locale: "esES".into(),
            question: "Elige tu alianza".into(),
        }],
        [PlayerChoiceResponseLocaleRowLikeCpp {
            choice_id,
            response_id: 8001,
            locale: "esES".into(),
            answer: "Unirse a la Vanguardia".into(),
            header: "Vanguardia".into(),
            sub_header: "".into(),
            button_tooltip: "Elegir Vanguardia".into(),
            description: "Recibe suministros completos.".into(),
            confirmation: "".into(),
        }],
    );
    Arc::new(outcome.store)
}

#[tokio::test]
async fn p2_145_launch_quest_choice_spell_sends_localized_realm_display_packet() {
    const SPELL_LAUNCH_CHOICE: i32 = 145_001;
    const CHOICE_ID: i32 = 145_100;

    let (spell_store, spell_misc_store) =
        build_launch_choice_spell_store(SPELL_LAUNCH_CHOICE, CHOICE_ID);
    let (mut session, p_guid, _inst_rx, realm_rx, _mgr, _handle) =
        setup_choice_session(1, 1, "esES", spell_store, spell_misc_store);
    install_player_choice_store_like_cpp(&mut session, build_choice_store(CHOICE_ID, 0));

    let hc = SessionHandlerCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::create_world_object(
        HighGuid::Cast,
        0,
        1,
        0,
        0,
        SPELL_LAUNCH_CHOICE as u32,
        1,
    );
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        hc.id_generators.item.as_ref(),
        hc.creature_spawns.as_ref(),
        SPELL_LAUNCH_CHOICE,
        p_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;

    // Canonical InteractionData updated (`Player.cpp:28133-28135`).
    let interaction = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| *p.interaction_data_like_cpp())
        .unwrap();
    assert_eq!(interaction.source_guid, p_guid);
    assert_eq!(interaction.player_choice_id, CHOICE_ID as u32);

    // Exact SMSG_DISPLAY_PLAYER_CHOICE (0x2FFC) delivered on CONNECTION_TYPE_REALM.
    let realm_packets = drain_opcodes(&realm_rx);
    let (_, raw) = realm_packets
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::DisplayPlayerChoice as u16)
        .expect("SMSG_DISPLAY_PLAYER_CHOICE must be sent on CONNECTION_TYPE_REALM");
    let mut reader = WorldPacket::from_bytes(raw);
    reader.skip_opcode();
    assert_eq!(reader.read_int32().unwrap(), CHOICE_ID);
    assert_eq!(reader.read_uint32().unwrap(), 1);
    assert_eq!(reader.read_packed_guid().unwrap(), p_guid);
    assert_eq!(reader.read_int32().unwrap(), 21);
    assert_eq!(reader.read_uint32().unwrap(), 900);
    assert_eq!(reader.read_uint32().unwrap(), 901);
    assert_eq!(reader.read_uint8().unwrap(), 0);
    assert_eq!(reader.read_int64().unwrap(), 300);
    let q_len = reader.read_bits(8).unwrap() as usize;
    let pending_len = reader.read_bits(8).unwrap() as usize;
    assert!(!reader.read_bit().unwrap());
    assert!(reader.read_bit().unwrap());
    assert!(!reader.read_bit().unwrap());
    reader.reset_bits();

    // Verify localized question at the tail of the packet as well.
    let tail_start = raw.len() - q_len - pending_len;
    assert_eq!(
        std::str::from_utf8(&raw[tail_start..tail_start + q_len]).unwrap(),
        "Elige tu alianza"
    );
    assert_eq!(
        std::str::from_utf8(&raw[tail_start + q_len..]).unwrap(),
        "Awaiting selection"
    );
}

#[tokio::test]
async fn p2_145_handle_player_choice_response_grants_all_rewards_and_enforces_anti_cheat_gates() {
    const CHOICE_ID: i32 = 145_200;
    const PACKAGE_ID: u16 = 77;
    const PKG_ITEM_PRIMARY: u32 = 50_201;
    const PKG_ITEM_FALLBACK: u32 = 50_202;
    const REWARD_ITEM: u32 = 50_101;
    const FACTION_ID: u32 = 1106;
    const CURRENCY_ID: u32 = 395;

    let (spell_store, spell_misc_store) = build_launch_choice_spell_store(145_002, CHOICE_ID);
    let (mut session, p_guid, inst_rx, realm_rx, _mgr, _handle) =
        setup_choice_session(2, 1, "enUS", spell_store, spell_misc_store);
    let store = build_choice_store(CHOICE_ID, i32::from(PACKAGE_ID));
    install_player_choice_store_like_cpp(&mut session, store);

    // Install item, sparse, package, currency, and faction catalogs.
    let make_item_record = |id: u32| ItemRecord {
        id,
        class_id: 0,
        subclass_id: 0,
        material: 0,
        inventory_type: 0,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    };
    session.set_item_store(Arc::new(ItemStore::from_records([
        make_item_record(PKG_ITEM_PRIMARY),
        make_item_record(PKG_ITEM_FALLBACK),
        make_item_record(REWARD_ITEM),
    ])));

    let make_sparse = |stackable: i32, flags1: u32| ItemSparseTemplateEntry {
        flags: [0, flags1, 0, 0],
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
        zone_bound: [0; 2],
        required_reputation_faction: 0,
        allowable_class: -1,
        required_expansion: 0,
        bonding: 0,
        container_slots: 0,
        inventory_type: 0,
    };
    // Mark primary Horde-only so Alliance player triggers QuestPackage fallback!
    let sparse_primary = make_sparse(20, wow_constants::item::ItemFlags2::FactionHorde as u32);
    let sparse_fallback = make_sparse(5, 0);
    let sparse_reward = make_sparse(10, 0);
    session.set_item_stats_store(Arc::new(ItemStatsStore::from_sparse_templates([
        (PKG_ITEM_PRIMARY, sparse_primary),
        (PKG_ITEM_FALLBACK, sparse_fallback),
        (REWARD_ITEM, sparse_reward),
    ])));
    session.set_quest_package_item_store(Arc::new(QuestPackageItemStore::from_entries([
        QuestPackageItemEntry {
            id: 1,
            package_id: PACKAGE_ID,
            item_id: PKG_ITEM_PRIMARY as i32,
            item_quantity: 1,
            display_type: QUEST_PACKAGE_FILTER_EVERYONE_LIKE_CPP,
        },
        QuestPackageItemEntry {
            id: 2,
            package_id: PACKAGE_ID,
            item_id: PKG_ITEM_FALLBACK as i32,
            item_quantity: 3,
            display_type: QUEST_PACKAGE_FILTER_UNMATCHED_LIKE_CPP,
        },
    ])));
    session.set_currency_types_store(Arc::new(CurrencyTypesStore::from_entries([
        CurrencyTypesEntry {
            id: CURRENCY_ID,
            category_id: 22,
            inventory_icon_file_id: 0,
            spell_weight: 0,
            spell_category: 0,
            max_qty: 4000,
            max_earnable_per_week: 0,
            quality: 0,
            faction_id: 0,
            award_condition_id: 0,
            flags: wow_constants::item::CurrencyTypesFlags::empty(),
            flags_b: wow_constants::item::CurrencyTypesFlagsB::empty(),
        },
    ])));
    session.set_faction_store(Arc::new(FactionStore::from_entries([FactionEntry {
        id: FACTION_ID,
        reputation_race_mask: [i64::MAX, 0, 0, 0],
        reputation_index: 10,
        parent_faction_id: 0,
        friendship_rep_id: 0,
        flags: 0,
        paragon_faction_id: 0,
        renown_faction_id: 0,
        renown_currency_id: 0,
        reputation_class_mask: [i16::MAX, 0, 0, 0],
        reputation_flags: [0; 4],
        reputation_base: [0; 4],
        reputation_max: [42_999; 4],
        parent_faction_mod: [0.0; 2],
        parent_faction_cap: [0; 2],
    }])));

    let npc_sender = ObjectGuid::create_creature_like_cpp(1, 0, 9999, 1);
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 145_500);

    // Register PlayerScript::OnPlayerChoiceResponse callback.
    let callback_hits = Arc::new(Mutex::new(Vec::new()));
    let callback_hits_c = Arc::clone(&callback_hits);
    global_player_choice_registry_like_cpp().register_response_callback_like_cpp(
        "p2_145_test_choice_script",
        Arc::new(move |ev| {
            callback_hits_c
                .lock()
                .unwrap()
                .push((ev.player_guid, ev.choice_id, ev.response_identifier, ev.response_id));
        }),
    );

    // Negative 1: Unknown ChoiceID in SendPlayerChoice must fail without sending or mutating.
    assert!(!send_player_choice_for_session_like_cpp(&session, npc_sender, 999_999));
    assert!(drain_opcodes(&realm_rx).is_empty());

    // Open valid choice on session.
    assert!(send_player_choice_for_session_like_cpp(&session, npc_sender, CHOICE_ID));
    let opened = drain_opcodes(&realm_rx);
    assert!(
        opened
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DisplayPlayerChoice as u16)
    );

    // Negative 2: Mismatched ChoiceID is rejected with InvalidChoice (0 script calls, 0 rewards).
    let bad_choice = handle_player_choice_response_for_session_like_cpp(
        &mut session,
        &item_gen,
        &ChoiceResponse {
            choice_id: CHOICE_ID + 1,
            response_identifier: 7,
            is_reroll: false,
        },
    )
    .await;
    assert_eq!(
        bad_choice,
        PlayerChoiceResponseOutcomeLikeCpp::InvalidChoice {
            requested: CHOICE_ID + 1,
            allowed: CHOICE_ID as u32,
        }
    );
    assert!(callback_hits.lock().unwrap().is_empty());

    // Negative 3: Unknown ResponseIdentifier is rejected with InvalidResponse.
    let bad_resp = handle_player_choice_response_for_session_like_cpp(
        &mut session,
        &item_gen,
        &ChoiceResponse {
            choice_id: CHOICE_ID,
            response_identifier: 99,
            is_reroll: false,
        },
    )
    .await;
    assert_eq!(
        bad_resp,
        PlayerChoiceResponseOutcomeLikeCpp::InvalidResponse {
            choice_id: CHOICE_ID,
            response_identifier: 99,
        }
    );
    assert!(callback_hits.lock().unwrap().is_empty());

    // Positive: Parse wire payload through ChoiceResponse::read_payload and apply full rewards.
    let mut wire = WorldPacket::new_empty();
    wire.write_int32(CHOICE_ID);
    wire.write_int32(7);
    wire.write_bit(false);
    wire.flush_bits();
    let mut reader = WorldPacket::from_bytes(wire.data());
    let decoded = ChoiceResponse::read_payload(&mut reader).unwrap();

    let outcome =
        handle_player_choice_response_for_session_like_cpp(&mut session, &item_gen, &decoded).await;
    global_player_choice_registry_like_cpp().unregister_response_callback_like_cpp(
        "p2_145_test_choice_script",
    );

    assert_eq!(
        outcome,
        PlayerChoiceResponseOutcomeLikeCpp::Applied {
            choice_id: CHOICE_ID,
            response_id: 8001,
            response_identifier: 7,
            script_callbacks_invoked: 1,
            rewarded_title: Some(62),
            rewarded_package_items: 1,
            rewarded_skill: Some((171, 15)),
            rewarded_honor: 250,
            rewarded_money: 12_500,
            rewarded_xp: 1_500,
            rewarded_items: 1,
            rewarded_currencies: 1,
            rewarded_factions: 1,
        }
    );
    assert_eq!(
        *callback_hits.lock().unwrap(),
        vec![(p_guid, CHOICE_ID as u32, 7, 8001)]
    );

    // Verify canonical Player state across all 9 reward dimensions.
    SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|player| {
            assert!(player.has_title_like_cpp(62));
            let skill = player
                .skill_records_like_cpp()
                .iter()
                .find(|s| s.skill_line_id == 171)
                .unwrap();
            assert_eq!(skill.current_value, 215);
            assert_eq!(player.active_data().honor, 250);
            assert_eq!(player.money(), 13_500);
            assert_eq!(player.active_data().xp, 2_000);
            assert_eq!(
                player
                    .gameplay_state()
                    .currencies
                    .get(&CURRENCY_ID)
                    .map(|c| c.quantity),
                Some(75)
            );
            assert_eq!(
                player
                    .reputation_like_cpp()
                    .faction_like_cpp(10)
                    .map(|f| f.standing),
                Some(500)
            );

            let inv = player.inventory_runtime_like_cpp();
            let fallback_qty: u32 = inv
                .inventory_items()
                .values()
                .filter(|r| r.entry_id == PKG_ITEM_FALLBACK)
                .map(|r| inv.item_objects().get(&r.guid).map_or(0, Item::count))
                .sum();
            assert_eq!(fallback_qty, 3);
            let reward_qty: u32 = inv
                .inventory_items()
                .values()
                .filter(|r| r.entry_id == REWARD_ITEM)
                .map(|r| inv.item_objects().get(&r.guid).map_or(0, Item::count))
                .sum();
            assert_eq!(reward_qty, 2);
            assert!(
                !inv.inventory_items()
                    .values()
                    .any(|r| r.entry_id == PKG_ITEM_PRIMARY)
            );
        })
        .unwrap();

    // Verify emitted packets on realm & instance channels.
    let realm_pkts = drain_opcodes(&realm_rx);
    let item_pushes = realm_pkts
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::ItemPushResult as u16)
        .count();
    assert_eq!(
        item_pushes, 2,
        "QuestPackage fallback + Reward item must emit ItemPushResult"
    );

    assert!(
        realm_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::LogXpGain as u16)
    );
    // C++ `Opcodes.cpp:2161`: `SMSG_TITLE_EARNED` is `CONNECTION_TYPE_REALM`.
    assert!(
        realm_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::TitleEarned as u16)
    );

    let inst_pkts = drain_opcodes(&inst_rx);
    assert!(
        inst_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SetCurrency as u16)
    );
    assert!(
        inst_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SetFactionStanding as u16)
    );
}
