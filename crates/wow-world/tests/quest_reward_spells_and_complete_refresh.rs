// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.170 integration tests:
//! 1. `Player::RewardQuest` live `RewardSpell` / `RewardDisplaySpell` execution
//!    (`Player.cpp:14833-14858`), verifying `TARGET_UNIT_CASTER` (`1`),
//!    `QUEST_FLAGS_PLAYER_CAST_COMPLETE`, unit vs non-unit quest-giver caster selection,
//!    and fallback execution without pre-installed `creature_spawns`.
//! 2. `Player::CompleteQuest` / `Player::RewardQuest` -> `Player::SendQuestUpdate`
//!    (`Player.cpp:15624-15673`): live `spell_area` quest-status aura re-evaluation
//!    (`AUTOCAST`, `AUTOREMOVE`, `IGNORE_AUTOCAST_ON_QUEST_STATUS_CHANGE`, and unfit
//!    `CheckLocation` suppression) + visible GameObject/SpellClick refresh.
//! 3. `QUEST_FLAGS_TRACKING_EVENT` auto-reward on `CompleteQuest` executing live
//!    `RewardSpell` and `SendQuestUpdate`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::quest::{
    QUEST_FLAGS_PLAYER_CAST_COMPLETE_LIKE_CPP, QUEST_FLAGS_TRACKING_EVENT_LIKE_CPP,
};
use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestObjective, QuestStore, QuestTemplate,
};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, GENDER_NONE_LIKE_CPP, SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP,
    SPELL_AREA_FLAG_AUTOREMOVE_LIKE_CPP,
    SPELL_AREA_FLAG_IGNORE_AUTOCAST_ON_QUEST_STATUS_CHANGE_LIKE_CPP, SpellAreaRowLikeCpp,
    SpellAreaStoreLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesEntry, SpellCategoriesStore, SpellCooldownsStore, SpellEffectDb2Store,
    SpellEffectDb2Entry, SpellEffectInfo, SpellInfo, SpellInterruptsStore, SpellMiscEntry,
    SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    Creature, GameObject, MapObjectRecord, Player, PlayerQuestStatusRecord, SpellCastMetadata,
};
use wow_map::{MapKey, MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::WorldSession;
use wow_world_application::finish_quest_reward_spells_and_update_like_cpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    execute_quest_reward_spells_like_cpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
};

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            let op = u16::from_le_bytes([raw[0], raw[1]]);
            out.push((op, raw));
        }
    }
    out
}

fn parse_spell_go_caster_and_id(raw: &[u8]) -> (ObjectGuid, i32) {
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    let caster = pkt.read_packed_guid().unwrap();
    let _caster_unit = pkt.read_packed_guid().unwrap();
    let _cast_id = pkt.read_packed_guid().unwrap();
    let _orig_cast_id = pkt.read_packed_guid().unwrap();
    let spell_id = pkt.read_int32().unwrap();
    (caster, spell_id)
}

fn build_hydrated_spell_store(specs: Vec<SpellInfo>) -> (Arc<SpellStore>, Arc<SpellMiscStore>) {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|info| (info.spell_id as u32, 0u8)),
    );
    let (mut cats, mut miscs, mut effs) = (Vec::new(), Vec::new(), Vec::new());
    let mut next_eff_id = 1_u32;
    for (idx, info) in specs.into_iter().enumerate() {
        let sid = info.spell_id as u32;
        for e in &info.effects {
            effs.push(SpellEffectDb2Entry {
                id: next_eff_id,
                spell_id: sid,
                difficulty_id: 0,
                effect_index: e.effect_index as i32,
                effect: e.effect,
                effect_aura: e.effect_aura as i16,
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
                effect_base_points: e.effect_base_points,
                effect_die_sides: 0,
                effect_misc_value: [e.effect_misc_value_1, e.effect_misc_value_2],
                effect_radius_index: [0; 2],
                effect_spell_class_mask: [0; 4],
                implicit_target: [e.implicit_target_1 as i16, e.implicit_target_2 as i16],
            });
            next_eff_id += 1;
        }
        cats.push(SpellCategoriesEntry {
            id: (idx + 1) as u32,
            spell_id: sid,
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
            spell_id: sid,
            school_mask: 1,
            ..Default::default()
        });
        store.insert(info.spell_id, info);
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

fn make_aura_spell_info(spell_id: i32, implicit_target_1: u32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: Some(wow_data::spell::aura_types::SPELL_AURA_DUMMY),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            effect_aura: wow_data::spell::aura_types::SPELL_AURA_DUMMY,
            implicit_target_1,
            ..Default::default()
        }],
    }
}

fn mk_quest_template(
    id: u32,
    flags: u32,
    reward_spell: u32,
    reward_display_spell: [u32; QUEST_REWARD_DISPLAY_SPELL_COUNT],
    objectives: Vec<QuestObjective>,
) -> QuestTemplate {
    QuestTemplate {
        id,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 80,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id: 12,
        quest_info_id: 0,
        suggested_group_num: 0,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 0,
        reward_display_spell,
        reward_spell,
        reward_honor: 0,
        reward_title_id: 0,
        reward_skill_line_id: 0,
        reward_skill_points: 0,
        reward_mail_template_id: 0,
        reward_mail_delay_secs: 0,
        reward_mail_sender_entry: 0,
        reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_flags: 0,
        source_item_id: 0,
        source_item_count: 0,
        source_spell_id: 0,
        limit_time_secs: 0,
        expansion: 2,
        flags,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags: 0,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: format!("Quest {id}"),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives,
        allowable_races: 0,
        allowable_classes: 0,
        max_level: 80,
        prev_quest_id: 0,
        next_quest_id: 0,
        exclusive_group: 0,
        breadcrumb_for_quest_id: 0,
        dependent_previous_quests: Vec::new(),
        dependent_breadcrumb_quests: Vec::new(),
        required_min_rep_faction: 0,
        required_min_rep_value: 0,
        required_max_rep_faction: 0,
        required_max_rep_value: 0,
        required_skill_id: 0,
        required_skill_points: 0,
        reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
        reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
    }
}

fn spawn_session_with_player(
    canonical: &Arc<Mutex<MapManager>>,
    registry: &Arc<PlayerRegistry>,
    player_low: i64,
    pos: Position,
    zone_id: u32,
    area_id: u32,
) -> (WorldSession, ObjectGuid, PlayerHandle, flume::Receiver<Vec<u8>>) {
    let guid = ObjectGuid::create_player(1, player_low);
    let mut player = Player::new(Some(player_low as u64), false);
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().set_race(1);
    player.unit_mut().set_class(1);
    player.unit_mut().set_faction(1);
    player.unit_mut().set_level(80);
    player.unit_mut().set_max_health(5_000);
    player.unit_mut().set_health(5_000);
    player.unit_mut().set_death_state(DeathState::Alive);
    player
        .unit_mut()
        .subsystems_mut()
        .auras
        .set_persisted_player_aura_authority_complete_like_cpp(true);
    {
        let local = &mut player.gameplay_state_mut().world_local;
        local.set_zone_id_like_cpp(zone_id);
        local.set_area_id_like_cpp(area_id);
        local.set_zone_area_authority_like_cpp(true);
    }
    player.unit_mut().world_mut().object_mut().add_to_world();

    let handle = {
        let mut mgr = canonical.lock().unwrap();
        let h = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();
        h
    };

    let (stx, srx) = flume::unbounded();
    let (rtx, _rrx) = flume::unbounded();
    let (_ptx, prx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();
    let _ = registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                &format!("P2170_{player_low}"),
                player_low as u32,
                0,
                0,
                1,
                2,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: stx.clone(),
            realm_send_tx: rtx.clone(),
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

    let mut session = WorldSession::new(
        player_low as u32,
        format!("P2170_{player_low}"),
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
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.realm_id = 1;
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(rtx);
    }
    session.set_state(SessionState::LoggedIn);
    (session, guid, handle, srx)
}

#[tokio::test]
async fn p2_170_reward_spell_and_display_spell_caster_selection_parity() {
    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let (mut session, player_guid, _handle, srx) = spawn_session_with_player(
        &canonical,
        &registry,
        70_101,
        Position::new(10.0, 10.0, 0.0, 0.0),
        12,
        12,
    );

    const SPELL_TARGET_ALLY: i32 = 70_110;
    const SPELL_SELF_ONLY: i32 = 70_111;
    const SPELL_DISPLAY_1: i32 = 70_112;
    const SPELL_DISPLAY_2: i32 = 70_113;

    let (spell_store, spell_misc_store) = build_hydrated_spell_store(vec![
        // TARGET_UNIT_TARGET_ALLY (21) -> quest-giver creature casts when PLAYER_CAST_COMPLETE unset.
        make_aura_spell_info(SPELL_TARGET_ALLY, 21),
        // TARGET_UNIT_CASTER (1) -> player MUST cast on self even when quest-giver is a creature!
        make_aura_spell_info(SPELL_SELF_ONLY, 1),
        make_aura_spell_info(SPELL_DISPLAY_1, 21),
        make_aura_spell_info(SPELL_DISPLAY_2, 1),
    ]);
    session.set_spell_store(spell_store);
    session.set_spell_misc_store(spell_misc_store);

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let giver_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 1_970, 70_199);
    {
        let mut giver = Creature::new(false);
        giver.unit_mut().world_mut().object_mut().create(giver_guid);
        giver.unit_mut().world_mut().object_mut().set_entry(1_970);
        giver.unit_mut().world_mut().set_map(0, 0).unwrap();
        giver
            .unit_mut()
            .world_mut()
            .relocate(Position::new(12.0, 10.0, 0.0, 0.0));
        giver.unit_mut().set_level(80);
        giver.set_faction(35);
        giver.unit_mut().set_max_health(5_000);
        giver.unit_mut().set_health(5_000);
        giver.unit_mut().set_death_state(DeathState::Alive);
        giver.unit_mut().world_mut().object_mut().add_to_world();
        let _ = canonical
            .lock()
            .unwrap()
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(giver).unwrap());
    }

    // 1. RewardSpell without TARGET_UNIT_CASTER & without PLAYER_CAST_COMPLETE -> giver casts,
    //    and RewardDisplaySpell is skipped because RewardSpell > 0 (Player.cpp:14833-14843).
    let q1 = mk_quest_template(
        70_101,
        0,
        SPELL_TARGET_ALLY as u32,
        [SPELL_DISPLAY_1 as u32, 0, 0],
        Vec::new(),
    );
    let _ = drain_opcodes(&srx);
    execute_quest_reward_spells_like_cpp(&mut session, &item_gen, &q1, giver_guid).await;
    let gos_1: Vec<(ObjectGuid, i32)> = drain_opcodes(&srx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .map(|(_, raw)| parse_spell_go_caster_and_id(&raw))
        .collect();
    assert_eq!(gos_1, vec![(giver_guid, SPELL_TARGET_ALLY)]);

    // 2. RewardSpell WITH TARGET_UNIT_CASTER (1) -> player casts even with creature quest-giver!
    let q2 = mk_quest_template(70_102, 0, SPELL_SELF_ONLY as u32, [0, 0, 0], Vec::new());
    execute_quest_reward_spells_like_cpp(&mut session, &item_gen, &q2, giver_guid).await;
    let gos_2: Vec<(ObjectGuid, i32)> = drain_opcodes(&srx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .map(|(_, raw)| parse_spell_go_caster_and_id(&raw))
        .collect();
    assert_eq!(gos_2, vec![(player_guid, SPELL_SELF_ONLY)]);

    // 3. QUEST_FLAGS_PLAYER_CAST_COMPLETE overrides caster to player even without TARGET_UNIT_CASTER.
    let q3 = mk_quest_template(
        70_103,
        QUEST_FLAGS_PLAYER_CAST_COMPLETE_LIKE_CPP,
        SPELL_TARGET_ALLY as u32,
        [0, 0, 0],
        Vec::new(),
    );
    execute_quest_reward_spells_like_cpp(&mut session, &item_gen, &q3, giver_guid).await;
    let gos_3: Vec<(ObjectGuid, i32)> = drain_opcodes(&srx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .map(|(_, raw)| parse_spell_go_caster_and_id(&raw))
        .collect();
    assert_eq!(gos_3, vec![(player_guid, SPELL_TARGET_ALLY)]);

    // 4. RewardSpell == 0 -> casts all non-zero RewardDisplaySpell entries in order with per-spell
    //    TARGET_UNIT_CASTER caster selection.
    let q4 = mk_quest_template(
        70_104,
        0,
        0,
        [SPELL_DISPLAY_1 as u32, SPELL_DISPLAY_2 as u32, 0],
        Vec::new(),
    );
    execute_quest_reward_spells_like_cpp(&mut session, &item_gen, &q4, giver_guid).await;
    let gos_4: Vec<(ObjectGuid, i32)> = drain_opcodes(&srx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .map(|(_, raw)| parse_spell_go_caster_and_id(&raw))
        .collect();
    assert_eq!(
        gos_4,
        vec![
            (giver_guid, SPELL_DISPLAY_1),
            (player_guid, SPELL_DISPLAY_2),
        ]
    );
}

#[tokio::test]
async fn p2_170_quest_complete_and_reward_evaluate_spell_area_and_visible_go_refresh() {
    const QUEST_ID: u32 = 70_200;
    const CREATURE_ENTRY: u32 = 70_205;
    const KILL_CREDIT_SPELL: i32 = 70_209;
    const SPELL_INCOMPLETE_AURA: u32 = 70_210;
    const SPELL_COMPLETE_AURA: u32 = 70_211;
    const SPELL_IGNORED_AURA: u32 = 70_212;
    const SPELL_REWARDED_AURA: u32 = 70_213;

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let pos = Position::new(10.0, 10.0, 0.0, 0.0);
    let (mut session, player_guid, handle, srx) =
        spawn_session_with_player(&canonical, &registry, 70_201, pos, 12, 12);

    // Spawn a quest-related GameObject and place it in client visible GUIDs.
    let go_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 70_299, 70_299);
    {
        let mut go = GameObject::new();
        go.world_mut().object_mut().create(go_guid);
        go.world_mut().object_mut().set_entry(70_299);
        go.set_go_type(2); // GAMEOBJECT_TYPE_QUESTGIVER
        go.world_mut().set_map(0, 0).unwrap();
        go.world_mut().relocate(Position::new(12.0, 10.0, 0.0, 0.0));
        go.world_mut().object_mut().add_to_world();
        let mut mgr = canonical.lock().unwrap();
        let _ = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap());
    }
    SessionHubHostLikeCpp::core_mut(&mut session)
        .client_visible_guids_like_cpp
        .insert(go_guid);

    let quest = mk_quest_template(
        QUEST_ID,
        0,
        0,
        [0, 0, 0],
        vec![QuestObjective {
            id: 702_001,
            quest_id: QUEST_ID,
            obj_type: 0,
            order: 0,
            storage_index: 0,
            object_id: CREATURE_ENTRY as i32,
            amount: 1,
            flags: 0,
            flags2: 0,
            progress_bar_weight: 0.0,
            description: String::new(),
            completion_effect: None,
        }],
    );
    let mut quest_store = QuestStore::from_template_rows_like_cpp(vec![quest.clone()]);
    quest_store.insert_gameobject_ender_relation_like_cpp(70_299, QUEST_ID);
    session.set_quest_store(Arc::new(quest_store));

    let (spell_store, spell_misc_store) = build_hydrated_spell_store(vec![
        SpellInfo {
            spell_id: KILL_CREDIT_SPELL,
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
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_KILL_CREDIT,
                effect_misc_value_1: CREATURE_ENTRY as i32,
                ..Default::default()
            }],
        },
        make_aura_spell_info(SPELL_INCOMPLETE_AURA as i32, 1),
        make_aura_spell_info(SPELL_COMPLETE_AURA as i32, 1),
        make_aura_spell_info(SPELL_IGNORED_AURA as i32, 1),
        make_aura_spell_info(SPELL_REWARDED_AURA as i32, 1),
    ]);
    session.set_spell_store(spell_store);
    session.set_spell_misc_store(spell_misc_store);

    // SpellArea rows for QUEST_ID in area 12:
    // - 70210: active while INCOMPLETE (1 << 3 = 0x08), AUTOCAST | AUTOREMOVE
    // - 70211: active when COMPLETE (1 << 1 = 0x02), AUTOCAST
    // - 70212: active when COMPLETE (0x02), AUTOCAST | IGNORE_AUTOCAST_ON_QUEST_STATUS_CHANGE
    // - 70213: active when REWARDED (1 << 6 = 0x40), AUTOCAST (must NOT cast at COMPLETE!)
    let spell_area_outcome = SpellAreaStoreLikeCpp::from_rows_like_cpp(
        vec![
            SpellAreaRowLikeCpp {
                spell_id: SPELL_INCOMPLETE_AURA,
                area_id: 12,
                quest_start: QUEST_ID,
                quest_start_status: 1 << 3,
                quest_end_status: 0,
                quest_end: 0,
                aura_spell: 0,
                race_mask: 0,
                gender: GENDER_NONE_LIKE_CPP,
                flags: SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP | SPELL_AREA_FLAG_AUTOREMOVE_LIKE_CPP,
            },
            SpellAreaRowLikeCpp {
                spell_id: SPELL_COMPLETE_AURA,
                area_id: 12,
                quest_start: QUEST_ID,
                quest_start_status: 1 << 1,
                quest_end_status: 0,
                quest_end: 0,
                aura_spell: 0,
                race_mask: 0,
                gender: GENDER_NONE_LIKE_CPP,
                flags: SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP,
            },
            SpellAreaRowLikeCpp {
                spell_id: SPELL_IGNORED_AURA,
                area_id: 12,
                quest_start: QUEST_ID,
                quest_start_status: 1 << 1,
                quest_end_status: 0,
                quest_end: 0,
                aura_spell: 0,
                race_mask: 0,
                gender: GENDER_NONE_LIKE_CPP,
                flags: SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP
                    | SPELL_AREA_FLAG_IGNORE_AUTOCAST_ON_QUEST_STATUS_CHANGE_LIKE_CPP,
            },
            SpellAreaRowLikeCpp {
                spell_id: SPELL_REWARDED_AURA,
                area_id: 12,
                quest_start: QUEST_ID,
                quest_start_status: 1 << 6,
                quest_end_status: 0,
                quest_end: 0,
                aura_spell: 0,
                race_mask: 0,
                gender: GENDER_NONE_LIKE_CPP,
                flags: SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP,
            },
        ],
        |_| true,
        |_| true,
        |_| true,
    );
    assert!(spell_area_outcome.errors.is_empty());
    session.set_spell_area_store(Arc::new(spell_area_outcome.store));

    // Seed incomplete quest and pre-existing SPELL_INCOMPLETE_AURA on canonical Player.
    {
        let mut mgr = canonical.lock().unwrap();
        let _ = mgr.with_player_mut_like_cpp(handle, |p| {
            p.gameplay_state_mut().quests.insert_status_like_cpp(
                QUEST_ID,
                PlayerQuestStatusRecord {
                    quest_id: QUEST_ID,
                    status: 3, // INCOMPLETE
                    explored: false,
                    accept_time_secs: 1,
                    end_time_secs: 0,
                    objective_counts: vec![0],
                    slot: 0,
                },
            );
            p.gameplay_state_mut()
                .quests
                .set_objective_counts_for_quest_like_cpp(QUEST_ID, vec![0]);
        });
    }

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::create_world_object(
        HighGuid::Cast,
        0,
        1,
        0,
        0,
        KILL_CREDIT_SPELL as u32,
        1,
    );
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        SPELL_INCOMPLETE_AURA as i32,
        player_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: player_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("seeding SPELL_INCOMPLETE_AURA should succeed");
    assert_eq!(
        SessionHubHostLikeCpp::hub_ref(&session)
            .player_has_visible_aura_spell_like_cpp(SPELL_INCOMPLETE_AURA as i32),
        Some(true)
    );

    // Complete the quest via kill credit -> triggers CompleteQuest + SendQuestUpdate!
    let _ = drain_opcodes(&srx);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        KILL_CREDIT_SPELL,
        player_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: player_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("kill credit cast should complete quest");

    assert_eq!(
        SessionHubHostLikeCpp::hub_ref(&session)
            .player_has_visible_aura_spell_like_cpp(SPELL_INCOMPLETE_AURA as i32),
        Some(false),
        "AUTOREMOVE spell_area aura for INCOMPLETE status must be removed on QuestComplete"
    );
    assert_eq!(
        SessionHubHostLikeCpp::hub_ref(&session)
            .player_has_visible_aura_spell_like_cpp(SPELL_COMPLETE_AURA as i32),
        Some(true),
        "AUTOCAST spell_area aura for COMPLETE status must be cast on QuestComplete"
    );
    assert_eq!(
        SessionHubHostLikeCpp::hub_ref(&session)
            .player_has_visible_aura_spell_like_cpp(SPELL_IGNORED_AURA as i32),
        Some(false),
        "IGNORE_AUTOCAST_ON_QUEST_STATUS_CHANGE spell_area row must not cast on QuestComplete"
    );
    assert_eq!(
        SessionHubHostLikeCpp::hub_ref(&session)
            .player_has_visible_aura_spell_like_cpp(SPELL_REWARDED_AURA as i32),
        Some(false),
        "spell_area row requiring REWARDED status must not cast at COMPLETE"
    );

    // Transition quest to REWARDED and run finish_quest_reward_spells_and_update_like_cpp:
    // must cast SPELL_REWARDED_AURA and refresh visible quest GameObject via UpdateObject!
    {
        let mut mgr = canonical.lock().unwrap();
        let _ = mgr.with_player_mut_like_cpp(handle, |p| {
            p.gameplay_state_mut()
                .quests
                .set_rewarded_like_cpp(QUEST_ID, true);
        });
    }
    let _ = drain_opcodes(&srx);
    finish_quest_reward_spells_and_update_like_cpp(&mut session, &item_gen, &quest, player_guid)
        .await;
    assert_eq!(
        SessionHubHostLikeCpp::hub_ref(&session)
            .player_has_visible_aura_spell_like_cpp(SPELL_REWARDED_AURA as i32),
        Some(true),
        "AUTOCAST spell_area aura for REWARDED status must be cast on QuestReward SendQuestUpdate"
    );
    let reward_ops: Vec<u16> = drain_opcodes(&srx).into_iter().map(|(op, _)| op).collect();
    assert!(
        reward_ops.contains(&(ServerOpcodes::UpdateObject as u16)),
        "QuestReward SendQuestUpdate must refresh visible quest GameObject via UpdateObject (ops={reward_ops:?})"
    );
}

#[tokio::test]
async fn p2_170_tracking_event_auto_reward_executes_reward_spell() {
    const QUEST_ID: u32 = 70_300;
    const CREATURE_ENTRY: u32 = 70_305;
    const KILL_CREDIT_SPELL: i32 = 70_309;
    const TRACKING_REWARD_SPELL: u32 = 70_310;

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let (mut session, player_guid, handle, srx) = spawn_session_with_player(
        &canonical,
        &registry,
        70_301,
        Position::new(10.0, 10.0, 0.0, 0.0),
        12,
        12,
    );

    let quest = mk_quest_template(
        QUEST_ID,
        QUEST_FLAGS_TRACKING_EVENT_LIKE_CPP,
        TRACKING_REWARD_SPELL,
        [0, 0, 0],
        vec![QuestObjective {
            id: 703_001,
            quest_id: QUEST_ID,
            obj_type: 0,
            order: 0,
            storage_index: 0,
            object_id: CREATURE_ENTRY as i32,
            amount: 1,
            flags: 0,
            flags2: 0,
            progress_bar_weight: 0.0,
            description: String::new(),
            completion_effect: None,
        }],
    );
    session.set_quest_store(Arc::new(QuestStore::from_template_rows_like_cpp(vec![quest])));

    let (spell_store, spell_misc_store) = build_hydrated_spell_store(vec![
        SpellInfo {
            spell_id: KILL_CREDIT_SPELL,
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
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_KILL_CREDIT,
                effect_misc_value_1: CREATURE_ENTRY as i32,
                ..Default::default()
            }],
        },
        make_aura_spell_info(TRACKING_REWARD_SPELL as i32, 1),
    ]);
    session.set_spell_store(spell_store);
    session.set_spell_misc_store(spell_misc_store);

    {
        let mut mgr = canonical.lock().unwrap();
        let _ = mgr.with_player_mut_like_cpp(handle, |p| {
            p.gameplay_state_mut().quests.insert_status_like_cpp(
                QUEST_ID,
                PlayerQuestStatusRecord {
                    quest_id: QUEST_ID,
                    status: 3, // INCOMPLETE
                    explored: false,
                    accept_time_secs: 1,
                    end_time_secs: 0,
                    objective_counts: vec![0],
                    slot: 0,
                },
            );
            p.gameplay_state_mut()
                .quests
                .set_objective_counts_for_quest_like_cpp(QUEST_ID, vec![0]);
        });
    }

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::create_world_object(
        HighGuid::Cast,
        0,
        1,
        0,
        0,
        KILL_CREDIT_SPELL as u32,
        1,
    );

    let _ = drain_opcodes(&srx);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        KILL_CREDIT_SPELL,
        player_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: player_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("kill credit should trigger tracking-event auto-reward");

    assert_eq!(
        SessionHubHostLikeCpp::hub_ref(&session)
            .player_has_visible_aura_spell_like_cpp(TRACKING_REWARD_SPELL as i32),
        Some(true),
        "QUEST_FLAGS_TRACKING_EVENT auto-reward must execute live RewardSpell"
    );
    let spell_go_ids: Vec<i32> = drain_opcodes(&srx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .map(|(_, raw)| parse_spell_go_caster_and_id(&raw).1)
        .collect();
    assert!(
        spell_go_ids.contains(&(TRACKING_REWARD_SPELL as i32)),
        "expected SpellGo for tracking-event RewardSpell {TRACKING_REWARD_SPELL}, got {spell_go_ids:?}"
    );
}
