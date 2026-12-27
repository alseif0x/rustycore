// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.154 end-to-end integration tests (`L18` / `#48`):
//! 1. `KillCreature (0)` & `KillAnyCreature (78)` (`Player.cpp:16136`, `KillRewarder.cpp:186-187`):
//!    - Fires on both live spell kills and live melee kills (even gray / 0-XP kills),
//!    - Enforces exact non-zero creature entry match on `KillCreature` (rejecting wrong entry
//!      and wildcard `0`),
//!    - Fires `KillAnyCreature` matching both specific `creature_type` and wildcard `0`,
//!    - Suppressed while inside a battleground (`KillRewarder.cpp:213`).
//! 2. `DamageDealt (13)` & `HealingDone (55)` (`Unit.cpp:925,6338`, `CriteriaHandler.cpp:1565-1579`):
//!    - Caps damage at `pre_hit_health` (overkill excluded) across spell, melee, and PvP hits;
//!    - Counts actual health gained only (overheal excluded) on direct healing;
//!    - Enforces C++ `CriteriaFailEvent::LeaveBattleground (3)` filter (`in_battleground && target_is_player`).
//! 3. `DieOnMap (16)` & `DieAnywhere (17)` (`Player.cpp:1186-1187`, `CriteriaHandler.cpp:1406-1408`):
//!    - Fires once per `JustDied -> Corpse` transition in `kill_player_like_cpp`,
//!    - Supports map `0` (Eastern Kingdoms) without leaking map `0` as a wildcard on map `571`,
//!    - Does not double-count if `kill_player_like_cpp` is called again after already `Corpse`.
//! 4. `CastSpell (29)` & `BeSpellTarget (28)` (`Spell.cpp:3105,3813`, `CriteriaHandler.cpp:1477-1483`):
//!    - Exact non-zero spell ID matching on player cast (`CastSpell`) and hit (`BeSpellTarget`),
//!    - Remote player target receives `BeSpellTarget` on resolved helpful/damaging hits,
//!    - PvP spell immunity (`Immune`) does NOT fire `BeSpellTarget`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, Gender, PowerType, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::map::{MAP_COMMON, MapEntry, MapStore};
use wow_data::spell::aura_types::SPELL_AURA_SCHOOL_IMMUNITY;
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_HEAL, SPELL_EFFECT_SCHOOL_DAMAGE,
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
};
use wow_entities::{Creature, MapObjectRecord, Player, SpellCastMetadata};
use wow_map::{MapKey, MapManager};
use wow_packet::packets::spell::SpellTargetData;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureAggroConfigLikeCpp, WorldSession};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    ApplyPlayerMeleeResultLikeCppCommand, DurableCreatureRuntimeCommandsLikeCpp,
    PlayerMeleeCreatureKillLikeCpp, PlayerMeleeSwingLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{
    CRITERIA_FAIL_EVENT_LEAVE_BATTLEGROUND_LIKE_CPP, CriteriaEntryLikeCpp,
    CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp, CriteriaTreeOperatorLikeCpp,
    CriteriaTypeLikeCpp, SessionHubHostLikeCpp, SessionState,
};
use wow_world_spell::{
    AuraHostLikeCpp, SpellExecutionHostLikeCpp, apply_heal,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
};

fn db2_effect(
    id: u32,
    spell_id: i32,
    effect: u32,
    aura: i32,
    base_points: i32,
    misc1: i32,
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
        effect_base_points: base_points,
        effect_die_sides: 0,
        effect_misc_value: [misc1, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
    }
}

fn build_spell_store(
    specs: Vec<(i32, u8, Vec<SpellEffectDb2Entry>)>,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|(id, _, _)| (*id as u32, 0u8)),
    );
    let (mut cats, mut miscs, mut effs) = (Vec::new(), Vec::new(), Vec::new());
    for (idx, (sid, school_mask, spell_effs)) in specs.into_iter().enumerate() {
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
                aura_type: (primary.effect_aura != 0).then_some(i32::from(primary.effect_aura)),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: info_effects,
            },
        );
        effs.extend(spell_effs);
        cats.push(SpellCategoriesEntry {
            id: 92_000 + idx as u32,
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
            id: 92_000 + idx as u32,
            attributes: [0; 15],
            difficulty_id: 0,
            casting_time_index: 0,
            duration_index: 0,
            range_index: 0,
            school_mask,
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

#[allow(clippy::too_many_arguments)]
fn build_session(
    canonical: Arc<Mutex<MapManager>>,
    guid: ObjectGuid,
    name: &str,
    map_id: u16,
    pos: Position,
    race: u8,
    registry: Arc<PlayerRegistry>,
    spell_store: Arc<wow_data::SpellStore>,
    spell_misc_store: Arc<SpellMiscStore>,
    catalog: Arc<CriteriaTreeCatalogLikeCpp>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let handle = {
        let mut mgr = canonical.lock().unwrap();
        let mut player = Box::new(Player::new(Some(guid.counter() as u64), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        player.set_race_class_gender(race, 8, Gender::Male);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(1_000);
        player.unit_mut().set_power_index(PowerType::Mana, Some(0));
        player.unit_mut().set_max_power(PowerType::Mana, 10_000);
        player.unit_mut().set_power(PowerType::Mana, 10_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(u32::from(map_id), 0), pos)
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let (rtx, rrx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        guid.counter() as u32,
        format!("P2154_{name}"),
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
        core.current_map_id = map_id;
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
        cat.maps.store = Some(Arc::new(MapStore::from_entries([
            MapEntry {
                id: 0,
                instance_type: MAP_COMMON,
                expansion_id: 2,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            },
            MapEntry {
                id: 571,
                instance_type: MAP_COMMON,
                expansion_id: 2,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            },
        ])));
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
        race,
        8,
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
                map_id,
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
    (session, srx, rrx)
}

fn spawn_creature(
    canonical: &Arc<Mutex<MapManager>>,
    guid: ObjectGuid,
    entry: u32,
    hp: u64,
    creature_type: i32,
    pos: Position,
) {
    let mut mgr = canonical.lock().unwrap();
    let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().object_mut().set_entry(entry);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut().world_mut().relocate(pos);
    c.unit_mut().world_mut().object_mut().add_to_world();
    c.unit_mut().set_death_state(DeathState::Alive);
    c.unit_mut().set_level(1); // gray mob -> 0 XP, still fires KillCreature!
    c.unit_mut().set_max_health(hp);
    c.unit_mut().set_health(hp);
    c.set_ai_identity_runtime(entry, 14, 0, 0);
    let _ = creature_type;
    map.insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();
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

#[allow(clippy::too_many_arguments)]
fn add_criterion(
    cat: &mut CriteriaTreeCatalogLikeCpp,
    cid: u32,
    ctype: CriteriaTypeLikeCpp,
    asset: u32,
    fail_event: u8,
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
        fail_event,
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

#[tokio::test]
async fn kill_creature_damage_and_healing_criteria_enforce_cpp_bounds_and_bg_filters() {
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    add_criterion(
        &mut cat,
        5401,
        CriteriaTypeLikeCpp::KillCreature,
        3001,
        0,
        54_001,
        2,
        Some(8401),
    );
    add_criterion(
        &mut cat,
        5402,
        CriteriaTypeLikeCpp::KillCreature,
        0,
        0,
        54_002,
        1,
        Some(8402),
    );
    add_criterion(
        &mut cat,
        5403,
        CriteriaTypeLikeCpp::KillAnyCreature,
        1,
        0,
        54_003,
        1,
        Some(8403),
    );
    add_criterion(
        &mut cat,
        5404,
        CriteriaTypeLikeCpp::KillAnyCreature,
        0,
        0,
        54_004,
        2,
        Some(8404),
    );
    add_criterion(
        &mut cat,
        5405,
        CriteriaTypeLikeCpp::DamageDealt,
        0,
        0,
        54_005,
        100,
        Some(8405),
    );
    add_criterion(
        &mut cat,
        5406,
        CriteriaTypeLikeCpp::DamageDealt,
        0,
        CRITERIA_FAIL_EVENT_LEAVE_BATTLEGROUND_LIKE_CPP,
        54_006,
        50,
        Some(8406),
    );
    add_criterion(
        &mut cat,
        5407,
        CriteriaTypeLikeCpp::HealingDone,
        0,
        0,
        54_007,
        40,
        Some(8407),
    );
    add_criterion(
        &mut cat,
        5408,
        CriteriaTypeLikeCpp::HealingDone,
        0,
        CRITERIA_FAIL_EVENT_LEAVE_BATTLEGROUND_LIKE_CPP,
        54_008,
        30,
        Some(8408),
    );
    cat.recompute_criteria_flags_cu_like_cpp();
    let catalog = Arc::new(cat);

    let (spell_store, spell_misc_store) = build_spell_store(vec![
        (
            54_101,
            1,
            vec![db2_effect(1, 54_101, SPELL_EFFECT_SCHOOL_DAMAGE, 0, 200, 0)],
        ),
        (
            54_102,
            2,
            vec![db2_effect(2, 54_102, SPELL_EFFECT_HEAL, 0, 100, 0)],
        ),
    ]);

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let p1_guid = ObjectGuid::create_player(0, 54_001);
    let p2_guid = ObjectGuid::create_player(0, 54_002);

    let (mut p1, srx1, _rrx1) = build_session(
        Arc::clone(&canonical),
        p1_guid,
        "Killer",
        0,
        pos,
        1,
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&spell_misc_store),
        Arc::clone(&catalog),
    );
    p1.set_creature_template_lifecycle_store_like_cpp(Arc::new(
        wow_data::CreatureTemplateLifecycleStoreLikeCpp::from_templates([
            wow_data::CreatureTemplateLifecycleRecordLikeCpp {
                entry: 3001,
                creature_type: 1, // Beast
                ..Default::default()
            },
        ]),
    ));
    let (_p2, _srx2, _rrx2) = build_session(
        Arc::clone(&canonical),
        p2_guid,
        "Victim",
        0,
        pos,
        2,
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&spell_misc_store),
        Arc::clone(&catalog),
    );

    let mob1_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 3001, 1001);
    let mob2_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 3001, 1002);
    spawn_creature(&canonical, mob1_guid, 3001, 60, 1, pos);
    spawn_creature(&canonical, mob2_guid, 3001, 80, 1, pos);

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);

    // 1. Spell kill mob1: 200 damage on 60 HP -> DamageDealt = 60 (overkill excluded!),
    //    BG DamageDealt (5406) = 0, KillCreature(3001) = 1, KillCreature(0) = 0,
    //    KillAnyCreature(Beast=1) = 1, KillAnyCreature(0) = 1.
    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut p1,
        &item_gen,
        Some(54_101),
        p1_guid,
        mob1_guid,
        200,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(criteria_counter(&p1, 5401), 1);
    assert_eq!(
        criteria_counter(&p1, 5402),
        0,
        "KillCreature must NOT wildcard asset=0"
    );
    assert_eq!(criteria_counter(&p1, 5403), 1);
    assert_eq!(criteria_counter(&p1, 5404), 1);
    assert_eq!(
        criteria_counter(&p1, 5405),
        60,
        "DamageDealt must cap at pre_hit_health"
    );
    assert_eq!(
        criteria_counter(&p1, 5406),
        0,
        "BG-only DamageDealt must ignore PvE outside BG"
    );

    // 2. Melee swing + kill on mob2: 120 raw with 40 overkill -> 80 effective damage (60+80=140 -> earns 8405!),
    //    pending creature kill fires second KillCreature(3001) (2/2 -> earns 8401!) + KillAnyCreature(0) (2/2 -> earns 8404!).
    wow_world_entities::handle_apply_player_melee_result_like_cpp_command_like_cpp(
        &mut p1,
        ApplyPlayerMeleeResultLikeCppCommand {
            attacker_guid: p1_guid,
            victim_guid: Some(mob2_guid),
            map_id: 0,
            instance_id: 0,
            swing_error_after: None,
            combat_target_after: None,
            in_combat_after: None,
            target_level: 1,
            swings: vec![PlayerMeleeSwingLikeCpp {
                hit_info: 0x02,
                damage: 120,
                original_damage: 120,
                over_damage: 40,
                blocked: 0,
                victim_state: 1,
            }],
            victim_values_update: None,
            killed_creature: Some(PlayerMeleeCreatureKillLikeCpp {
                creature_guid: mob2_guid,
                creature_entry: 3001,
                creature_level: 1,
                move_stop: None,
            }),
        },
    );
    wow_world_entities::process_pending_creature_kills_with_generator_like_cpp(&mut p1, &item_gen)
        .await;
    assert_eq!(criteria_counter(&p1, 5401), 2);
    assert!(has_achievement(&p1, 8401));
    assert!(has_achievement(&p1, 8403));
    assert!(has_achievement(&p1, 8404));
    assert_eq!(criteria_counter(&p1, 5405), 140);
    assert!(has_achievement(&p1, 8405));
    assert_eq!(criteria_counter(&p1, 5406), 0);

    // 3. Direct heal: full HP adds 0; at 960/1000, 100 heal adds 40 (no overheal!) -> earns 8407.
    apply_heal(&mut p1, Some(54_102), p1_guid, 100)
        .await
        .unwrap();
    assert_eq!(
        criteria_counter(&p1, 5407),
        0,
        "Full-HP overheal must not increment HealingDone"
    );
    let _ = SessionHubHostLikeCpp::core(&p1).with_owned_player_mut_like_cpp(|p| {
        p.unit_mut().set_health(960);
    });
    apply_heal(&mut p1, Some(54_102), p1_guid, 100)
        .await
        .unwrap();
    assert_eq!(criteria_counter(&p1, 5407), 40);
    assert!(has_achievement(&p1, 8407));
    assert_eq!(
        criteria_counter(&p1, 5408),
        0,
        "BG-only HealingDone must ignore heal outside BG"
    );

    // 4. Inside a battleground: self-heal (player target) satisfies BG-only HealingDone (5408),
    //    PvP damage against p2 satisfies BG-only DamageDealt (5406).
    let _ = SessionHubHostLikeCpp::core(&p1).with_owned_player_mut_like_cpp(|p| {
        p.set_battleground_instance_id_like_cpp(77);
        p.unit_mut().set_health(950);
    });
    apply_heal(&mut p1, Some(54_102), p1_guid, 100)
        .await
        .unwrap();
    assert_eq!(criteria_counter(&p1, 5408), 50);
    assert!(has_achievement(&p1, 8408));

    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut p1,
        &item_gen,
        Some(54_101),
        p1_guid,
        p2_guid,
        75,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(criteria_counter(&p1, 5406), 75);
    assert!(has_achievement(&p1, 8406));

    // Inside a battleground, creature kills must NOT fire KillCreature / KillAnyCreature (`KillRewarder.cpp:213`).
    let mob3_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 3001, 1003);
    spawn_creature(&canonical, mob3_guid, 3001, 50, 1, pos);
    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut p1,
        &item_gen,
        Some(54_101),
        p1_guid,
        mob3_guid,
        200,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(
        criteria_counter(&p1, 5401),
        2,
        "KillCreature must be suppressed inside battlegrounds"
    );
    assert_eq!(
        criteria_counter(&p1, 5404),
        2,
        "KillAnyCreature must be suppressed inside battlegrounds"
    );

    let ops = drain_opcodes(&srx1);
    assert!(ops.contains(&(ServerOpcodes::CriteriaUpdate as u16)));
    assert!(ops.contains(&(ServerOpcodes::AchievementEarned as u16)));
}

#[tokio::test]
async fn die_on_map_and_die_anywhere_respect_map_zero_and_fire_once_per_death() {
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    add_criterion(
        &mut cat,
        5411,
        CriteriaTypeLikeCpp::DieOnMap,
        0,
        0,
        54_011,
        1,
        Some(8411),
    );
    add_criterion(
        &mut cat,
        5412,
        CriteriaTypeLikeCpp::DieOnMap,
        571,
        0,
        54_012,
        1,
        Some(8412),
    );
    add_criterion(
        &mut cat,
        5413,
        CriteriaTypeLikeCpp::DieAnywhere,
        0,
        0,
        54_013,
        1,
        Some(8413),
    );
    cat.recompute_criteria_flags_cu_like_cpp();
    let catalog = Arc::new(cat);

    let (spell_store, spell_misc_store) = build_spell_store(vec![(
        54_199,
        1,
        vec![db2_effect(1, 54_199, SPELL_EFFECT_HEAL, 0, 10, 0)],
    )]);
    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    canonical.lock().unwrap().create_world_map(571, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);

    // Player 1 dies on Map 0 (Eastern Kingdoms): DieOnMap(0) = 1, DieOnMap(571) = 0, DieAnywhere = 1.
    let (mut p_ek, _srx_ek, _rrx_ek) = build_session(
        Arc::clone(&canonical),
        ObjectGuid::create_player(0, 54_011),
        "EkVictim",
        0,
        pos,
        1,
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&spell_misc_store),
        Arc::clone(&catalog),
    );
    let _ = SessionHubHostLikeCpp::core(&p_ek).with_owned_player_mut_like_cpp(|p| {
        p.unit_mut().set_death_state(DeathState::JustDied);
    });
    assert!(wow_world_entities::kill_player_like_cpp(&mut p_ek, &Default::default()).await);
    assert_eq!(criteria_counter(&p_ek, 5411), 1);
    assert!(has_achievement(&p_ek, 8411));
    assert_eq!(criteria_counter(&p_ek, 5412), 0);
    assert_eq!(criteria_counter(&p_ek, 5413), 1);
    assert!(has_achievement(&p_ek, 8413));

    // Re-calling kill_player_like_cpp when already Corpse must NOT double-count.
    assert!(wow_world_entities::kill_player_like_cpp(&mut p_ek, &Default::default()).await);
    assert_eq!(criteria_counter(&p_ek, 5411), 1);
    assert_eq!(criteria_counter(&p_ek, 5413), 1);

    // Player 2 dies on Map 571 (Northrend): DieOnMap(571) = 1, DieOnMap(0) = 0 (map 0 is NOT wildcard!).
    let (mut p_nr, _srx_nr, _rrx_nr) = build_session(
        Arc::clone(&canonical),
        ObjectGuid::create_player(0, 54_012),
        "NrVictim",
        571,
        pos,
        1,
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&spell_misc_store),
        Arc::clone(&catalog),
    );
    let _ = SessionHubHostLikeCpp::core(&p_nr).with_owned_player_mut_like_cpp(|p| {
        p.unit_mut().set_death_state(DeathState::JustDied);
    });
    assert!(wow_world_entities::kill_player_like_cpp(&mut p_nr, &Default::default()).await);
    assert_eq!(
        criteria_counter(&p_nr, 5411),
        0,
        "DieOnMap(0) must NOT fire as wildcard on Map 571"
    );
    assert_eq!(criteria_counter(&p_nr, 5412), 1);
    assert!(has_achievement(&p_nr, 8412));
    assert_eq!(criteria_counter(&p_nr, 5413), 1);
}

#[tokio::test]
async fn cast_spell_and_be_spell_target_enforce_exact_spell_id_and_skip_pvp_immunity() {
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    add_criterion(
        &mut cat,
        5421,
        CriteriaTypeLikeCpp::CastSpell,
        54_201,
        0,
        54_021,
        1,
        Some(8421),
    );
    add_criterion(
        &mut cat,
        5422,
        CriteriaTypeLikeCpp::CastSpell,
        0,
        0,
        54_022,
        1,
        Some(8422),
    );
    add_criterion(
        &mut cat,
        5423,
        CriteriaTypeLikeCpp::BeSpellTarget,
        54_201,
        0,
        54_023,
        1,
        Some(8423),
    );
    add_criterion(
        &mut cat,
        5424,
        CriteriaTypeLikeCpp::BeSpellTarget,
        54_202,
        0,
        54_024,
        1,
        Some(8424),
    );
    add_criterion(
        &mut cat,
        5425,
        CriteriaTypeLikeCpp::BeSpellTarget,
        0,
        0,
        54_025,
        1,
        Some(8425),
    );
    cat.recompute_criteria_flags_cu_like_cpp();
    let catalog = Arc::new(cat);

    let (spell_store, spell_misc_store) = build_spell_store(vec![
        (
            54_201,
            2,
            vec![db2_effect(1, 54_201, SPELL_EFFECT_HEAL, 0, 50, 0)],
        ),
        (
            54_202,
            4,
            vec![db2_effect(2, 54_202, SPELL_EFFECT_SCHOOL_DAMAGE, 0, 80, 0)],
        ),
        (
            54_203,
            1,
            vec![db2_effect(
                3,
                54_203,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_SCHOOL_IMMUNITY,
                0,
                0x04,
            )],
        ),
    ]);
    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let p1_guid = ObjectGuid::create_player(0, 54_021);
    let p2_guid = ObjectGuid::create_player(0, 54_022);

    let (mut p1, _srx1, _rrx1) = build_session(
        Arc::clone(&canonical),
        p1_guid,
        "Caster",
        0,
        pos,
        1,
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&spell_misc_store),
        Arc::clone(&catalog),
    );
    let (mut p2, srx2, _rrx2) = build_session(
        Arc::clone(&canonical),
        p2_guid,
        "Target",
        0,
        pos,
        2,
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&spell_misc_store),
        Arc::clone(&catalog),
    );

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawn_cats = wow_world_entities::CreatureSpawnCatalogsLikeCpp::default();

    // 1. Self-cast spell 54_201: fires CastSpell(54_201) + BeSpellTarget(54_201), NOT wildcard 0.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut p1,
        &item_gen,
        &spawn_cats,
        54_201,
        p1_guid,
        ObjectGuid::EMPTY,
        Default::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    assert_eq!(criteria_counter(&p1, 5421), 1);
    assert!(has_achievement(&p1, 8421));
    assert_eq!(
        criteria_counter(&p1, 5422),
        0,
        "CastSpell must NOT wildcard asset=0"
    );
    assert_eq!(criteria_counter(&p1, 5423), 1);
    assert!(has_achievement(&p1, 8423));
    assert_eq!(
        criteria_counter(&p1, 5425),
        0,
        "BeSpellTarget must NOT wildcard asset=0"
    );

    // 2. Hostile PvP spell 54_202 (Fire school 0x04) against Fire-immune p2: must NOT fire BeSpellTarget!
    p2.apply_aura_with_effect_mask_and_provenance_like_cpp(
        54_203,
        p2_guid,
        10_000,
        0x10,
        1,
        Default::default(),
        false,
    )
    .unwrap();
    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut p1,
        &item_gen,
        Some(54_202),
        p1_guid,
        p2_guid,
        80,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(
        criteria_counter(&p2, 5424),
        0,
        "Immune PvP spell must NOT award BeSpellTarget"
    );

    // 3. Remove school immunity on p2 and cast 54_202 again -> p2 gets BeSpellTarget(54_202) + wire packets!
    let _ = p2.remove_aura(0);
    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut p1,
        &item_gen,
        Some(54_202),
        p1_guid,
        p2_guid,
        80,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(criteria_counter(&p2, 5424), 1);
    assert!(has_achievement(&p2, 8424));
    let p2_ops = drain_opcodes(&srx2);
    assert!(p2_ops.contains(&(ServerOpcodes::CriteriaUpdate as u16)));
    assert!(p2_ops.contains(&(ServerOpcodes::AchievementEarned as u16)));
}
