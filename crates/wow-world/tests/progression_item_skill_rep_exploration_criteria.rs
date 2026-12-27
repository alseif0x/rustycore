// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.155 end-to-end integration tests (`L18` / `#48`):
//! 1. `SkillRaised (7)`, `AchieveSkillStep (40)`, `LearnOrKnowSpell (34)`:
//!    - `publish_spell_acquisition_action_like_cpp` fires `LearnOrKnowSpell (34)` only when the
//!      player actually owns the spell (`CriteriaHandler.cpp:1484-1490`) and updates
//!      `SkillRaised (7)` / `AchieveSkillStep (40)` via `PROGRESS_SET`.
//!    - `SPELL_EFFECT_SKILL` / `SPELL_EFFECT_SKILL_STEP` fires both `SkillRaised` and
//!      `AchieveSkillStep`, honoring C++'s `requiredAmount * 75` completion threshold
//!      (`CriteriaHandler.cpp:1237-1238`).
//! 2. `UseItem (41)`, `AcquireItem (36)`, `LootItem (42)`, `CurrencyGained (12)`:
//!    - `UseItem (41)` fires on item-backed spell casts unless `TRIGGERED_IGNORE_CAST_ITEM` is set
//!      (`Spell.cpp:3805-3809`).
//!    - `AcquireItem (36)` fires on `SPELL_EFFECT_CREATE_ITEM` and `PlayerChoice` item grants
//!      with exact non-zero item ID matching (rejecting wildcard `0`).
//!    - `CurrencyGained (12)` fires on `PlayerChoice` currency grants and NOT on item refunds
//!      (`Player.cpp:7015` `!isGainOnRefund`).
//!    - `LootItem (42)` enforces exact non-zero item ID matching.
//! 3. `RevealWorldMapOverlay (43)`, `ReputationGained (46)`, `TotalReveredFactions (87)`,
//!    `TotalHonoredFactions (88)` (+ `TotalExaltedFactions (47)`):
//!    - `WorldMapOverlayStore` maps `AreaID[0..4]` -> `WorldMapOverlayID`
//!      (`CriteriaHandler.cpp:4146-4166`), firing once on `check_area_explore_and_outdoor`.
//!    - `apply_reputation_effect_like_cpp` (`SPELL_EFFECT_REPUTATION`) updates `ReputationGained`
//!      with `PROGRESS_SET` (total standing without double-counting) and updates
//!      `TotalHonoredFactions` / `TotalReveredFactions` / `TotalExaltedFactions` from canonical
//!      `ReputationMgr::rank_counters()`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, Gender, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::area::{AreaTableEntry, AreaTableStore};
use wow_data::map::{MAP_COMMON, MapEntry, MapStore};
use wow_data::progression_rewards::{FactionEntry, FactionStore};
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_CREATE_ITEM, SPELL_EFFECT_HEAL, SPELL_EFFECT_SKILL_STEP,
};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellCategoryStore,
    SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
    WorldMapOverlayEntry, WorldMapOverlayStore,
};
use wow_entities::{Player, SpellCastMetadata, TRIGGERED_IGNORE_CAST_ITEM_LIKE_CPP};
use wow_map::{MapKey, MapManager};
use wow_packet::packets::spell::SpellTargetData;
use wow_spell_acquisition::SpellAcquisitionPostCommitActionLikeCpp;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureAggroConfigLikeCpp, WorldSession};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{
    CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp,
    CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp, SessionHubHostLikeCpp, SessionState,
};
use wow_world_quest::{
    PlayerChoiceResponseMidStageLikeCpp, apply_player_choice_response_post_xp_like_cpp,
};
use wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp;

fn db2_effect(
    id: u32,
    spell_id: i32,
    effect: u32,
    base_points: i32,
    misc1: i32,
    item_type: i32,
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
        effect_base_points: base_points,
        effect_die_sides: 0,
        effect_misc_value: [misc1, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
    }
}

fn build_spell_store(
    specs: Vec<(i32, Vec<SpellEffectDb2Entry>)>,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|(id, _)| (*id as u32, 0u8)),
    );
    let (mut cats, mut miscs, mut effs) = (Vec::new(), Vec::new(), Vec::new());
    for (idx, (sid, spell_effs)) in specs.into_iter().enumerate() {
        let primary = &spell_effs[0];
        let info_effects = spell_effs
            .iter()
            .map(|e| SpellEffectInfo {
                effect_index: e.effect_index as u32,
                effect: e.effect,
                effect_aura: i32::from(e.effect_aura),
                effect_base_points: e.effect_base_points,
                effect_misc_value_1: e.effect_misc_value[0],
                effect_misc_value_2: e.effect_misc_value[1],
                ..Default::default()
            })
            .collect();
        store.insert(
            sid,
            SpellInfo {
                spell_id: sid,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: primary.effect,
                effect_base_points: primary.effect_base_points,
                effect_bonus_coefficient: 0.0,
                aura_type: None,
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: info_effects,
            },
        );
        effs.extend(spell_effs);
        cats.push(SpellCategoriesEntry {
            id: 95_000 + idx as u32,
            spell_id: sid as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
        });
        miscs.push(SpellMiscEntry {
            id: 95_000 + idx as u32,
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

fn add_criterion(
    cat: &mut CriteriaTreeCatalogLikeCpp,
    cid: u32,
    ctype: CriteriaTypeLikeCpp,
    asset: u32,
    tree_id: u32,
    amount: u64,
    ach_id: Option<u32>,
) {
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: cid,
        criteria_type: ctype,
        asset,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: tree_id,
        parent_id: 0,
        criteria_id: Some(cid),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount,
        flags: 0,
        achievement_id: ach_id,
    });
}

fn build_session(
    canonical: Arc<Mutex<MapManager>>,
    guid: ObjectGuid,
    name: &str,
    registry: Arc<PlayerRegistry>,
    spell_store: Arc<wow_data::SpellStore>,
    spell_misc_store: Arc<SpellMiscStore>,
    catalog: Arc<CriteriaTreeCatalogLikeCpp>,
) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let handle = {
        let mut mgr = canonical.lock().unwrap();
        let mut player = Box::new(Player::new(Some(guid.counter() as u64), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        player.set_race_class_gender(1, 1, Gender::Male);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(1_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let (rtx, _rrx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        guid.counter() as u32,
        format!("P2155_{name}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_player_registry(Arc::clone(&registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.directory.criteria_tree_catalog = Some(catalog);
        core.install_realm_send_channel_for_test(rtx.clone());
    }
    let _ = SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|p| p.unit_mut().world_mut().object_mut().add_to_world());
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.spell_catalogs.spell_misc_store = Some(spell_misc_store);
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

    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        guid.counter() as u32,
        0,
        0,
        1,
        1,
        0,
        2,
        "enUS",
        Some(handle),
    );
    let _ = registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: stx,
            realm_send_tx: rtx,
            command_tx: cmd_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: SharedClientVisibleGuidsLikeCpp::default(),
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );
    (session, srx)
}

fn criteria_counter(session: &WorldSession, criteria_id: u32) -> u64 {
    SessionHubHostLikeCpp::core(session)
        .with_owned_player_like_cpp(|p| {
            p.gameplay_state()
                .achievement_criteria
                .iter()
                .find(|r| r.criteria_id == criteria_id)
                .map_or(0, |r| r.counter)
        })
        .unwrap_or(0)
}

fn has_achievement(session: &WorldSession, achievement_id: u32) -> bool {
    SessionHubHostLikeCpp::core(session)
        .with_owned_player_like_cpp(|p| {
            p.gameplay_state()
                .achievements
                .iter()
                .any(|a| a.achievement_id == achievement_id)
        })
        .unwrap_or(false)
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<u16> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            out.push(u16::from_le_bytes([bytes[0], bytes[1]]));
        }
    }
    out
}

#[tokio::test]
async fn skill_raised_achieve_skill_step_and_learn_or_know_spell_criteria() {
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    // Skill 164 (Blacksmithing): SkillRaised requires 1, AchieveSkillStep requires step 2 (= 2*75 = 150 max!).
    add_criterion(
        &mut cat,
        5501,
        CriteriaTypeLikeCpp::SkillRaised,
        164,
        55_001,
        1,
        Some(8501),
    );
    add_criterion(
        &mut cat,
        5502,
        CriteriaTypeLikeCpp::AchieveSkillStep,
        164,
        55_002,
        2,
        Some(8502),
    );
    add_criterion(
        &mut cat,
        5503,
        CriteriaTypeLikeCpp::LearnOrKnowSpell,
        55_900,
        55_003,
        1,
        Some(8503),
    );
    add_criterion(
        &mut cat,
        5504,
        CriteriaTypeLikeCpp::LearnOrKnowSpell,
        0,
        55_004,
        1,
        Some(8504),
    );
    cat.recompute_criteria_flags_cu_like_cpp();
    let catalog = Arc::new(cat);

    let (spell_store, spell_misc_store) = build_spell_store(vec![
        // Step 1 skill spell -> max 75 (not enough for step 2 = 150!)
        (
            55_101,
            vec![db2_effect(1, 55_101, SPELL_EFFECT_SKILL_STEP, 1, 164, 0)],
        ),
        // Step 2 skill spell -> max 150 (satisfies step 2 * 75 = 150!)
        (
            55_102,
            vec![db2_effect(2, 55_102, SPELL_EFFECT_SKILL_STEP, 2, 164, 0)],
        ),
    ]);

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let guid = ObjectGuid::create_player(0, 55_001);
    let (mut session, srx) = build_session(
        Arc::clone(&canonical),
        guid,
        "Crafter",
        Arc::clone(&registry),
        spell_store,
        spell_misc_store,
        catalog,
    );

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawn_cats = wow_world_entities::CreatureSpawnCatalogsLikeCpp::default();

    // 1. LearnOrKnowSpell must NOT fire when player does not own spell 55_900 (`CriteriaHandler.cpp:1488`).
    {
        let owner = SessionHubHostLikeCpp::core_mut(&mut session)
            .player_acquisition_owner_access_like_cpp();
        wow_world_application::publish_spell_acquisition_action_like_cpp(
            &owner,
            &SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnOrKnowSpellCriteria {
                spell_id: 55_900,
            },
            None,
        );
    }
    assert_eq!(criteria_counter(&session, 5503), 0);

    // Grant spell 55_900 -> publish fires LearnOrKnowSpell(55_900) (NOT wildcard 0).
    let _ = SessionHubHostLikeCpp::core(&session).with_owned_player_mut_like_cpp(|p| {
        p.gameplay_state_mut()
            .spells
            .learn_known_spell_id_like_cpp(55_900);
    });
    {
        let owner = SessionHubHostLikeCpp::core_mut(&mut session)
            .player_acquisition_owner_access_like_cpp();
        wow_world_application::publish_spell_acquisition_action_like_cpp(
            &owner,
            &SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnOrKnowSpellCriteria {
                spell_id: 55_900,
            },
            None,
        );
    }
    assert_eq!(criteria_counter(&session, 5503), 1);
    assert!(has_achievement(&session, 8503));
    assert_eq!(
        criteria_counter(&session, 5504),
        0,
        "LearnOrKnowSpell must NOT wildcard asset=0"
    );

    // 2. Step 1 skill spell -> SkillRaised=1 (earns 8501), AchieveSkillStep=75 (< 2*75=150, does NOT earn 8502!).
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawn_cats,
        55_101,
        guid,
        ObjectGuid::EMPTY,
        Default::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    assert_eq!(criteria_counter(&session, 5501), 1);
    assert!(has_achievement(&session, 8501));
    assert_eq!(criteria_counter(&session, 5502), 75);
    assert!(
        !has_achievement(&session, 8502),
        "AchieveSkillStep(amount=2) requires counter >= 150"
    );

    // 3. Step 2 skill spell -> AchieveSkillStep=150 (>= 2*75 -> earns 8502!).
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawn_cats,
        55_102,
        guid,
        ObjectGuid::EMPTY,
        Default::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    assert_eq!(criteria_counter(&session, 5502), 150);
    assert!(has_achievement(&session, 8502));

    // 4. Verify `publish_spell_acquisition_action_like_cpp` updates SkillRaised via PROGRESS_SET.
    let _ = SessionHubHostLikeCpp::core(&session).with_owned_player_mut_like_cpp(|p| {
        if let Some(sk) = p
            .gameplay_state_mut()
            .skills
            .iter_mut()
            .find(|s| s.skill_line_id == 164)
        {
            sk.current_value = 125;
        }
    });
    {
        let owner = SessionHubHostLikeCpp::core_mut(&mut session)
            .player_acquisition_owner_access_like_cpp();
        wow_world_application::publish_spell_acquisition_action_like_cpp(
            &owner,
            &SpellAcquisitionPostCommitActionLikeCpp::UpdateSkillRaisedCriteria { skill_id: 164 },
            None,
        );
    }
    assert_eq!(criteria_counter(&session, 5501), 125);

    let ops = drain_opcodes(&srx);
    assert!(ops.contains(&(ServerOpcodes::CriteriaUpdate as u16)));
    assert!(ops.contains(&(ServerOpcodes::AchievementEarned as u16)));
}

#[tokio::test]
async fn use_item_acquire_item_loot_item_and_currency_gained_criteria() {
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    add_criterion(
        &mut cat,
        5511,
        CriteriaTypeLikeCpp::UseItem,
        55_200,
        55_011,
        1,
        Some(8511),
    );
    add_criterion(
        &mut cat,
        5512,
        CriteriaTypeLikeCpp::AcquireItem,
        55_300,
        55_012,
        3,
        Some(8512),
    );
    add_criterion(
        &mut cat,
        5513,
        CriteriaTypeLikeCpp::AcquireItem,
        0,
        55_013,
        1,
        Some(8513),
    );
    add_criterion(
        &mut cat,
        5514,
        CriteriaTypeLikeCpp::LootItem,
        55_400,
        55_014,
        2,
        Some(8514),
    );
    add_criterion(
        &mut cat,
        5515,
        CriteriaTypeLikeCpp::LootItem,
        0,
        55_015,
        1,
        Some(8515),
    );
    add_criterion(
        &mut cat,
        5516,
        CriteriaTypeLikeCpp::CurrencyGained,
        241,
        55_016,
        10,
        Some(8516),
    );
    add_criterion(
        &mut cat,
        5517,
        CriteriaTypeLikeCpp::CurrencyGained,
        0,
        55_017,
        1,
        Some(8517),
    );
    cat.recompute_criteria_flags_cu_like_cpp();
    let catalog = Arc::new(cat);

    let (spell_store, spell_misc_store) = build_spell_store(vec![
        (
            55_201,
            vec![db2_effect(1, 55_201, SPELL_EFFECT_HEAL, 10, 0, 0)],
        ),
        (
            55_202,
            vec![db2_effect(
                2,
                55_202,
                SPELL_EFFECT_CREATE_ITEM,
                2,
                0,
                55_300,
            )],
        ),
    ]);

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let guid = ObjectGuid::create_player(0, 55_002);
    let (mut session, _srx) = build_session(
        Arc::clone(&canonical),
        guid,
        "Collector",
        Arc::clone(&registry),
        spell_store,
        spell_misc_store,
        catalog,
    );
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 100);
    let spawn_cats = wow_world_entities::CreatureSpawnCatalogsLikeCpp::default();

    // 1. UseItem (41): skipped when TRIGGERED_IGNORE_CAST_ITEM is set, fires when cleared.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawn_cats,
        55_201,
        guid,
        ObjectGuid::EMPTY,
        Default::default(),
        SpellTargetData::default(),
        SpellCastMetadata {
            cast_item_entry: Some(55_200),
            trigger_cast_flags_like_cpp: TRIGGERED_IGNORE_CAST_ITEM_LIKE_CPP,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        criteria_counter(&session, 5511),
        0,
        "TRIGGERED_IGNORE_CAST_ITEM must skip UseItem"
    );

    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawn_cats,
        55_201,
        guid,
        ObjectGuid::EMPTY,
        Default::default(),
        SpellTargetData::default(),
        SpellCastMetadata {
            cast_item_entry: Some(55_200),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(criteria_counter(&session, 5511), 1);
    assert!(has_achievement(&session, 8511));

    // 2. SPELL_EFFECT_CREATE_ITEM creates 2x item 55_300 (base_points=1 -> count=2 in C++).
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawn_cats,
        55_202,
        guid,
        ObjectGuid::EMPTY,
        Default::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    assert_eq!(criteria_counter(&session, 5512), 2);
    assert_eq!(
        criteria_counter(&session, 5513),
        0,
        "AcquireItem must NOT wildcard asset=0"
    );

    // 3. PlayerChoice Stage 2 grants +1 item 55_300 (reaching 3 -> earns 8512) and +10 currency 241 (earns 8516).
    let stage = PlayerChoiceResponseMidStageLikeCpp {
        choice_id: 1,
        response_id: 1,
        response_identifier: 1,
        script_callbacks_invoked: 0,
        rewarded_title: None,
        rewarded_package_items: 0,
        rewarded_skill: None,
        rewarded_honor: 0,
        rewarded_money: 0,
        xp_to_grant: 0,
        remaining_reward: Some(wow_data::PlayerChoiceResponseRewardLikeCpp {
            title_id: 0,
            package_id: 0,
            skill_line_id: 0,
            skill_point_count: 0,
            arena_point_count: 0,
            honor_point_count: 0,
            money: 0,
            xp: 0,
            items: vec![wow_data::PlayerChoiceResponseRewardItemLikeCpp {
                id: 55_300,
                quantity: 1,
                bonus_list_ids: vec![],
            }],
            item_choices: vec![],
            currency: vec![wow_data::PlayerChoiceResponseRewardEntryLikeCpp {
                id: 241,
                quantity: 10,
            }],
            faction: vec![],
        }),
    };
    {
        let mut hub = session.hub_mut();
        let _ = apply_player_choice_response_post_xp_like_cpp(&mut hub, &item_gen, stage, false);
    }
    assert_eq!(criteria_counter(&session, 5512), 3);
    assert!(has_achievement(&session, 8512));
    assert_eq!(criteria_counter(&session, 5516), 10);
    assert!(has_achievement(&session, 8516));
    assert_eq!(
        criteria_counter(&session, 5517),
        0,
        "CurrencyGained must NOT wildcard asset=0"
    );

    // 4. Negative check: LootItem enforces exact non-zero asset matching.
    let _ = session
        .hub_ref()
        .update_achievement_criteria_with_asset_like_cpp(CriteriaTypeLikeCpp::LootItem, 55_400, 2);
    assert_eq!(criteria_counter(&session, 5514), 2);
    assert!(has_achievement(&session, 8514));
    assert_eq!(
        criteria_counter(&session, 5515),
        0,
        "LootItem must NOT wildcard asset=0"
    );
}

#[tokio::test]
async fn reveal_world_map_overlay_and_reputation_criteria_use_cpp_mapping_and_progress_set() {
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    // Overlay 700 maps to AreaIDs [12, 34].
    add_criterion(
        &mut cat,
        5521,
        CriteriaTypeLikeCpp::RevealWorldMapOverlay,
        700,
        55_021,
        1,
        Some(8521),
    );
    add_criterion(
        &mut cat,
        5522,
        CriteriaTypeLikeCpp::ReputationGained,
        72,
        55_022,
        9_000,
        Some(8522),
    );
    add_criterion(
        &mut cat,
        5523,
        CriteriaTypeLikeCpp::ReputationGained,
        0,
        55_023,
        1,
        Some(8523),
    );
    add_criterion(
        &mut cat,
        5524,
        CriteriaTypeLikeCpp::TotalHonoredFactions,
        0,
        55_024,
        1,
        Some(8524),
    );
    add_criterion(
        &mut cat,
        5525,
        CriteriaTypeLikeCpp::TotalReveredFactions,
        0,
        55_025,
        1,
        Some(8525),
    );
    add_criterion(
        &mut cat,
        5526,
        CriteriaTypeLikeCpp::TotalExaltedFactions,
        0,
        55_026,
        1,
        Some(8526),
    );

    let overlays = WorldMapOverlayStore::from_entries([WorldMapOverlayEntry {
        id: 700,
        ui_map_art_id: 0,
        texture_width: 0,
        texture_height: 0,
        offset_x: 0,
        offset_y: 0,
        hit_rect_top: 0,
        hit_rect_bottom: 0,
        hit_rect_left: 0,
        hit_rect_right: 0,
        player_condition_id: 0,
        flags: 0,
        area_id: [12, 34, 0, 0],
    }]);
    cat.index_world_map_overlays_like_cpp(&overlays);
    cat.recompute_criteria_flags_cu_like_cpp();
    let catalog = Arc::new(cat);

    let (spell_store, spell_misc_store) = build_spell_store(vec![(
        55_301,
        vec![db2_effect(1, 55_301, SPELL_EFFECT_HEAL, 10, 0, 0)],
    )]);

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let guid = ObjectGuid::create_player(0, 55_003);
    let (mut session, _srx) = build_session(
        Arc::clone(&canonical),
        guid,
        "Explorer",
        Arc::clone(&registry),
        spell_store,
        spell_misc_store,
        catalog,
    );

    // Install AreaTableStore (areas 34 & 99) and FactionStore (Stormwind = 72, rep_index = 0).
    let area_store = Arc::new(AreaTableStore::from_entries([
        AreaTableEntry {
            id: 34,
            continent_id: 0,
            parent_area_id: 12,
            area_bit: 5,
            exploration_level: 10,
            mount_flags: 0,
            flags: 0,
        },
        AreaTableEntry {
            id: 99,
            continent_id: 0,
            parent_area_id: 0,
            area_bit: 6,
            exploration_level: 10,
            mount_flags: 0,
            flags: 0,
        },
    ]));
    let faction_store = Arc::new(FactionStore::from_entries([FactionEntry {
        id: 72,
        reputation_race_mask: [1, 0, 0, 0],
        reputation_index: 0,
        parent_faction_id: 0,
        friendship_rep_id: 0,
        flags: 0,
        paragon_faction_id: 0,
        renown_faction_id: 0,
        renown_currency_id: 0,
        reputation_class_mask: [0; 4],
        reputation_flags: [1, 0, 0, 0],
        reputation_base: [0; 4],
        reputation_max: [42_999, 0, 0, 0],
        parent_faction_mod: [0.0; 2],
        parent_faction_cap: [0; 2],
    }]));
    {
        let cat_mut = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat_mut.area_table_store = Some(area_store);
        cat_mut.factions.store = Some(Arc::clone(&faction_store));
    }
    let _ = session.hub_mut().mutate_reputation_mgr_like_cpp(|mgr| {
        mgr.initialize_like_cpp(&faction_store, None, 1, 1);
    });

    // 1. Exploring unrelated area 99 must NOT reveal overlay 700.
    let prog_cats = wow_world_core::session::ProgressionCatalogsLikeCpp::default();
    assert!(
        wow_world_instances::check_area_explore_and_outdoor_represented_with_catalogs_like_cpp(
            &mut session,
            &prog_cats,
            99,
        )
        .await
    );
    assert_eq!(criteria_counter(&session, 5521), 0);

    // Exploring area 34 (mapped to overlay 700 via WorldMapOverlayStore) reveals overlay 700!
    assert!(
        wow_world_instances::check_area_explore_and_outdoor_represented_with_catalogs_like_cpp(
            &mut session,
            &prog_cats,
            34,
        )
        .await
    );
    assert_eq!(criteria_counter(&session, 5521), 1);
    assert!(has_achievement(&session, 8521));

    // Re-exploring already-discovered area 34 must return false and not re-fire.
    assert!(
        !wow_world_instances::check_area_explore_and_outdoor_represented_with_catalogs_like_cpp(
            &mut session,
            &prog_cats,
            34,
        )
        .await
    );

    // 2. Reputation gains via SPELL_EFFECT_REPUTATION:
    //    Two gains of +5000 must set ReputationGained(72) to 10_000 (PROGRESS_SET, NOT 5000+10000=15000!)
    //    and update TotalHonoredFactions = 1 (Honored >= 9000), Revered = 0, Exalted = 0.
    assert!(wow_world_social::apply_reputation_effect_like_cpp(
        &mut session,
        5_000,
        72,
        guid
    ));
    assert_eq!(criteria_counter(&session, 5522), 5_000);
    assert_eq!(
        criteria_counter(&session, 5523),
        0,
        "ReputationGained must NOT wildcard asset=0"
    );
    assert_eq!(criteria_counter(&session, 5524), 0);

    assert!(wow_world_social::apply_reputation_effect_like_cpp(
        &mut session,
        5_000,
        72,
        guid
    ));
    assert_eq!(
        criteria_counter(&session, 5522),
        10_000,
        "ReputationGained must use PROGRESS_SET (total standing), not Accumulate"
    );
    assert!(has_achievement(&session, 8522));
    assert_eq!(
        criteria_counter(&session, 5524),
        1,
        "TotalHonoredFactions must be 1 at Honored"
    );
    assert_eq!(criteria_counter(&session, 5525), 0);
    assert_eq!(criteria_counter(&session, 5526), 0);

    // Push to Revered (+12_000 -> 22_000): Honored = 1, Revered = 1, Exalted = 0.
    assert!(wow_world_social::apply_reputation_effect_like_cpp(
        &mut session,
        12_000,
        72,
        guid
    ));
    assert_eq!(criteria_counter(&session, 5522), 22_000);
    assert_eq!(criteria_counter(&session, 5524), 1);
    assert_eq!(
        criteria_counter(&session, 5525),
        1,
        "TotalReveredFactions must be 1 at Revered"
    );
    assert_eq!(criteria_counter(&session, 5526), 0);

    // Push to Exalted (+20_000 -> 42_000): Honored = 1, Revered = 1, Exalted = 1.
    assert!(wow_world_social::apply_reputation_effect_like_cpp(
        &mut session,
        20_000,
        72,
        guid
    ));
    assert_eq!(criteria_counter(&session, 5522), 42_000);
    assert_eq!(criteria_counter(&session, 5524), 1);
    assert_eq!(criteria_counter(&session, 5525), 1);
    assert_eq!(
        criteria_counter(&session, 5526),
        1,
        "TotalExaltedFactions must be 1 at Exalted"
    );
    assert!(has_achievement(&session, 8526));
}
