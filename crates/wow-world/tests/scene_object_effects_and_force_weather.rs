// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.149 end-to-end integration tests (`L3`/`L7`/`L20` / `#48`):
//! 1. Live `SPELL_EFFECT_CREATE_SCENE_OBJECT` (`196`) & `SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT`
//!    (`197`): `SceneObject::CreateSceneObject` spawning on canonical `Map`, `PhaseShift` inheritance,
//!    private/group visibility gating (`Object::CheckPrivateObjectOwnerVisibility`,
//!    `Object.cpp:1488-1506`), missing-template graceful no-op, and live `MapManager::update`
//!    despawn on linked-aura removal & creator removal (`SceneObject.cpp:58-90`).
//! 2. Live `SPELL_AURA_FORCE_WEATHER` (`331`, `SpellAuraEffects.cpp:6008-6022`,
//!    `Map::SendZoneWeather` `Map.cpp:3851-3861`): `SMSG_WEATHER` (`0x26A6`,
//!    `CONNECTION_TYPE_INSTANCE`) emission on apply (`intensity = 1.0`, `abrupt = false`),
//!    stacked-aura restore suppression on partial removal, zone dynamic weather restoration on
//!    last removal, and fine-weather (`0`, `0.0`) fallback when zone has no dynamic override.

use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::map::{MAP_COMMON, MapEntry, MapStore};
use wow_data::spell::aura_types::{SPELL_AURA_DUMMY, SPELL_AURA_FORCE_WEATHER};
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT,
    SPELL_EFFECT_CREATE_SCENE_OBJECT,
};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SceneTemplateRowLikeCpp,
    SceneTemplateStoreLikeCpp, ScriptNameInternerLikeCpp, SpellCategoryStore,
    SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
};
use wow_entities::{Player, PlayerGroupState, SpellCastMetadata};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_packet::packets::misc::WEATHER_STATE_FINE;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData, TargetLocation};
use wow_social::group::{GroupInfo, GroupRegistry, PendingInvites};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureAggroConfigLikeCpp, WorldSession};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    AuraHostLikeCpp, SpellExecutionHostLikeCpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    take_spell_batch7_signals_like_cpp,
};

fn db2_effect(
    id: u32,
    spell_id: i32,
    effect_index: u8,
    effect: u32,
    aura: i32,
    misc1: i32,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: i32::from(effect_index),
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
        effect_base_points: 0,
        effect_die_sides: 0,
        effect_misc_value: [misc1, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
    }
}

fn build_store(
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
                aura_type: (primary.effect_aura != 0).then_some(i32::from(primary.effect_aura)),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: info_effects,
            },
        );
        effs.extend(spell_effs);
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

fn drain_weather_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u32, f32, bool)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() < 2 {
            continue;
        }
        let op = u16::from_le_bytes([raw[0], raw[1]]);
        if op != ServerOpcodes::Weather as u16 {
            continue;
        }
        let mut pkt = WorldPacket::from_bytes(&raw[2..]);
        let weather_id = pkt.read_uint32().unwrap();
        let intensity = pkt.read_float().unwrap();
        let abrupt = pkt.read_bit().unwrap();
        out.push((weather_id, intensity, abrupt));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn make_session_on_shared_map(
    account_id: u32,
    player_guid: ObjectGuid,
    pos: Position,
    zone_id: u32,
    manager: Arc<Mutex<MapManager>>,
    group_registry: Arc<GroupRegistry>,
    spell_store: Arc<wow_data::SpellStore>,
    spell_misc_store: Arc<SpellMiscStore>,
    scene_templates: Arc<SceneTemplateStoreLikeCpp>,
) -> (
    WorldSession,
    wow_map::PlayerHandle,
    flume::Receiver<Vec<u8>>,
) {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let mut player = Box::new(Player::new(Some(1), false));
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
        player.set_zone_id_like_cpp(zone_id);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let (rtx, _rrx) = flume::unbounded();
    let mut session = WorldSession::new(
        account_id,
        format!("P2149_{account_id}"),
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
    session.set_group_registry(group_registry, Arc::new(PendingInvites::new()));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(rtx);
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.spell_catalogs.spell_misc_store = Some(spell_misc_store);
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
        cat.scene_template_store = Some(scene_templates);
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
    (session, handle, srx)
}

#[tokio::test]
async fn p2_149_scene_object_196_197_spawns_private_group_visibility_and_lifecycle_despawn() {
    const SPELL_PUBLIC_SCENE: i32 = 149_001;
    const SPELL_PRIVATE_SCENE_LINKED: i32 = 149_002;
    const SPELL_MISSING_SCENE: i32 = 149_003;
    const SCENE_PUBLIC_ID: u32 = 5001;
    const SCENE_PRIVATE_ID: u32 = 5002;
    const PKG_PUBLIC: u32 = 777;
    const PKG_PRIVATE: u32 = 888;

    let (spell_store, spell_misc_store) = build_store(vec![
        (
            SPELL_PUBLIC_SCENE,
            vec![db2_effect(
                1,
                SPELL_PUBLIC_SCENE,
                0,
                SPELL_EFFECT_CREATE_SCENE_OBJECT,
                0,
                SCENE_PUBLIC_ID as i32,
            )],
        ),
        (
            SPELL_PRIVATE_SCENE_LINKED,
            vec![
                db2_effect(
                    2,
                    SPELL_PRIVATE_SCENE_LINKED,
                    0,
                    SPELL_EFFECT_APPLY_AURA,
                    SPELL_AURA_DUMMY,
                    0,
                ),
                db2_effect(
                    3,
                    SPELL_PRIVATE_SCENE_LINKED,
                    1,
                    SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT,
                    0,
                    SCENE_PRIVATE_ID as i32,
                ),
            ],
        ),
        (
            SPELL_MISSING_SCENE,
            vec![db2_effect(
                4,
                SPELL_MISSING_SCENE,
                0,
                SPELL_EFFECT_CREATE_SCENE_OBJECT,
                0,
                99_999,
            )],
        ),
    ]);

    let mut interner = ScriptNameInternerLikeCpp::default();
    let scene_templates = Arc::new(
        SceneTemplateStoreLikeCpp::from_rows_like_cpp(
            [
                SceneTemplateRowLikeCpp {
                    scene_id: SCENE_PUBLIC_ID,
                    flags: 0,
                    script_package_id: PKG_PUBLIC,
                    encrypted: 0,
                    script_name: String::new(),
                },
                SceneTemplateRowLikeCpp {
                    scene_id: SCENE_PRIVATE_ID,
                    flags: 0,
                    script_package_id: PKG_PRIVATE,
                    encrypted: 0,
                    script_name: String::new(),
                },
            ],
            &mut interner,
        )
        .store,
    );

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    manager.lock().unwrap().create_world_map(0, 0);
    let groups = Arc::new(GroupRegistry::new());

    let caster_guid = ObjectGuid::create_player(1, 149_10);
    let party_mate_guid = ObjectGuid::create_player(1, 149_11);
    let bystander_guid = ObjectGuid::create_player(1, 149_12);
    let pos = Position::new(100.0, 100.0, 0.0, 0.0);

    let (mut caster_sess, caster_h, _srx_c) = make_session_on_shared_map(
        1,
        caster_guid,
        pos,
        12,
        Arc::clone(&manager),
        Arc::clone(&groups),
        Arc::clone(&spell_store),
        Arc::clone(&spell_misc_store),
        Arc::clone(&scene_templates),
    );
    let (mut mate_sess, mate_h, _srx_m) = make_session_on_shared_map(
        2,
        party_mate_guid,
        pos,
        12,
        Arc::clone(&manager),
        Arc::clone(&groups),
        Arc::clone(&spell_store),
        Arc::clone(&spell_misc_store),
        Arc::clone(&scene_templates),
    );
    let (mut bystander_sess, _bystander_h, _srx_b) = make_session_on_shared_map(
        3,
        bystander_guid,
        pos,
        12,
        Arc::clone(&manager),
        Arc::clone(&groups),
        Arc::clone(&spell_store),
        Arc::clone(&spell_misc_store),
        Arc::clone(&scene_templates),
    );

    // Put caster + party_mate in the same group (bystander stays ungrouped).
    let mut group_info = GroupInfo::new(caster_guid);
    let group_id = group_info.group_guid;
    let _ = group_info.add_member(party_mate_guid);
    let group_guid = ObjectGuid::new(
        ((HighGuid::Party as i64) << 58) | (1_i64 << 42),
        group_id as i64,
    );
    groups.register_group_like_cpp(group_id, group_info);
    {
        let mut mgr = manager.lock().unwrap();
        for h in [caster_h, mate_h] {
            let _ = mgr.with_player_mut_like_cpp(h, |p| {
                p.gameplay_state_mut().group = Some(PlayerGroupState {
                    group_guid,
                    leader_guid: caster_guid,
                    role_mask: 0,
                    subgroup: 0,
                });
            });
        }
    }

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();
    let dst_pos = Position::new(105.0, 102.0, 0.0, 0.0);
    let target_data = SpellTargetData {
        dst_location: Some(TargetLocation {
            transport: ObjectGuid::EMPTY,
            position: dst_pos,
        }),
        ..Default::default()
    };

    // 1. Missing SceneTemplate consumes gracefully without spawning or re-queuing.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut caster_sess,
        &item_gen,
        &spawns,
        SPELL_MISSING_SCENE,
        caster_guid,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        target_data.clone(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    assert!(
        take_spell_batch7_signals_like_cpp(caster_guid).is_empty(),
        "missing SceneTemplate signal must be consumed cleanly"
    );

    // 2. Public SceneObject (196): visible to caster, party mate, AND bystander.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut caster_sess,
        &item_gen,
        &spawns,
        SPELL_PUBLIC_SCENE,
        caster_guid,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        target_data.clone(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    mate_sess
        .force_update_visibility_with_catalogs_like_cpp(&spawns)
        .await;
    bystander_sess
        .force_update_visibility_with_catalogs_like_cpp(&spawns)
        .await;

    let public_scene_guid = {
        let mgr = manager.lock().unwrap();
        let nearby = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .nearby_cell_guids_like_cpp(dst_pos.x, dst_pos.y, 20.0);
        assert_eq!(nearby.grid.scene_objects.len(), 1);
        let sg = *nearby.grid.scene_objects.iter().next().unwrap();
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .with_scene_object_like_cpp(sg, |so| {
                assert_eq!(so.data().script_package_id, PKG_PUBLIC as i32);
                assert_eq!(so.creator_guid(), caster_guid);
                assert!(so.private_object_owner().is_empty());
                assert!(so.created_by_spell_cast().is_empty());
            });
        sg
    };
    assert!(
        caster_sess
            .core()
            .client_visible_guids_like_cpp
            .contains(&public_scene_guid)
    );
    assert!(
        mate_sess
            .core()
            .client_visible_guids_like_cpp
            .contains(&public_scene_guid)
    );
    assert!(
        bystander_sess
            .core()
            .client_visible_guids_like_cpp
            .contains(&public_scene_guid)
    );

    // 3. Personal/Private SceneObject (197) linked to an aura cast:
    //    visible to caster AND party_mate, hidden from bystander!
    let private_cast_id = ObjectGuid::create_world_object(
        HighGuid::Cast,
        0,
        1,
        0,
        0,
        SPELL_PRIVATE_SCENE_LINKED as u32,
        149_002,
    );
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut caster_sess,
        &item_gen,
        &spawns,
        SPELL_PRIVATE_SCENE_LINKED,
        caster_guid,
        private_cast_id,
        SpellCastVisual::default(),
        target_data,
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    mate_sess
        .force_update_visibility_with_catalogs_like_cpp(&spawns)
        .await;
    bystander_sess
        .force_update_visibility_with_catalogs_like_cpp(&spawns)
        .await;

    let private_scene_guid = {
        let mgr = manager.lock().unwrap();
        let nearby = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .nearby_cell_guids_like_cpp(dst_pos.x, dst_pos.y, 20.0);
        let sg = nearby
            .grid
            .scene_objects
            .into_iter()
            .find(|&g| g != public_scene_guid)
            .expect("private SceneObject spawned on map");
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .with_scene_object_like_cpp(sg, |so| {
                assert_eq!(so.data().script_package_id, PKG_PRIVATE as i32);
                assert_eq!(so.private_object_owner(), caster_guid);
                assert_eq!(
                    so.created_by_spell_cast(),
                    private_cast_id,
                    "aura-bearing spell must link SceneObject::created_by_spell_cast"
                );
            });
        sg
    };
    assert!(
        caster_sess
            .core()
            .client_visible_guids_like_cpp
            .contains(&private_scene_guid)
    );
    assert!(
        mate_sess
            .core()
            .client_visible_guids_like_cpp
            .contains(&private_scene_guid),
        "party member must see creator's private SceneObject (Object.cpp:1488-1506)"
    );
    assert!(
        !bystander_sess
            .core()
            .client_visible_guids_like_cpp
            .contains(&private_scene_guid),
        "unrelated bystander must NOT see private SceneObject"
    );

    // 4. MapManager::update keeps both alive while creator & linked aura exist.
    {
        let mut mgr = manager.lock().unwrap();
        let _ = mgr.update(50);
        let map = mgr.find_map(0, 0).unwrap().map();
        assert!(
            map.with_scene_object_like_cpp(public_scene_guid, |_| ())
                .is_some()
        );
        assert!(
            map.with_scene_object_like_cpp(private_scene_guid, |_| ())
                .is_some()
        );
    }

    // 5. Removing linked aura despawns private SceneObject on next MapManager::update,
    //    while public non-aura SceneObject remains alive!
    let aura_slot = caster_sess
        .hub_ref()
        .resolved_player_visible_auras_like_cpp()
        .and_then(|a| {
            a.values()
                .find(|app| app.spell_id == SPELL_PRIVATE_SCENE_LINKED)
                .map(|app| app.slot)
        })
        .expect("linked aura active on caster");
    assert!(caster_sess.remove_aura(aura_slot).is_ok());
    {
        let mut mgr = manager.lock().unwrap();
        let _ = mgr.update(50);
        let map = mgr.find_map(0, 0).unwrap().map();
        assert!(
            map.with_scene_object_like_cpp(private_scene_guid, |_| ())
                .is_none(),
            "removing linked aura must despawn aura-linked SceneObject on MapManager::update"
        );
        assert!(
            map.with_scene_object_like_cpp(public_scene_guid, |_| ())
                .is_some(),
            "non-aura public SceneObject must stay alive while creator exists"
        );
    }

    // 6. Detaching creator from map despawns remaining public SceneObject on MapManager::update!
    {
        let mut mgr = manager.lock().unwrap();
        let _ = mgr.detach_player_like_cpp(caster_h);
        let _ = mgr.update(50);
        let map = mgr.find_map(0, 0).unwrap().map();
        assert!(
            map.with_scene_object_like_cpp(public_scene_guid, |_| ())
                .is_none(),
            "detaching creator must despawn SceneObject on MapManager::update"
        );
    }
}

#[tokio::test]
async fn p2_149_force_weather_331_emits_on_apply_respects_stack_and_restores_zone_or_fine() {
    const SPELL_RAIN_WEATHER: i32 = 149_100;
    const SPELL_SNOW_WEATHER: i32 = 149_101;
    const WEATHER_HEAVY_RAIN: i32 = 5;
    const WEATHER_HEAVY_SNOW: i32 = 8;
    const ZONE_DYNAMIC: u32 = 12;
    const ZONE_PLAIN: u32 = 14;

    let (spell_store, spell_misc_store) = build_store(vec![
        (
            SPELL_RAIN_WEATHER,
            vec![db2_effect(
                1,
                SPELL_RAIN_WEATHER,
                0,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_FORCE_WEATHER,
                WEATHER_HEAVY_RAIN,
            )],
        ),
        (
            SPELL_SNOW_WEATHER,
            vec![db2_effect(
                2,
                SPELL_SNOW_WEATHER,
                0,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_FORCE_WEATHER,
                WEATHER_HEAVY_SNOW,
            )],
        ),
    ]);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .set_zone_weather_like_cpp(ZONE_DYNAMIC, 2, 0.5);
    }
    let groups = Arc::new(GroupRegistry::new());
    let scene_templates = Arc::new(SceneTemplateStoreLikeCpp::default());
    let player_guid = ObjectGuid::create_player(1, 149_50);

    let (mut session, handle, srx) = make_session_on_shared_map(
        10,
        player_guid,
        Position::new(10.0, 10.0, 0.0, 0.0),
        ZONE_DYNAMIC,
        Arc::clone(&manager),
        groups,
        spell_store,
        spell_misc_store,
        scene_templates,
    );

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();

    // 1. Apply Heavy Rain (331): emits SMSG_WEATHER(5, 1.0, false).
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_RAIN_WEATHER,
        player_guid,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        drain_weather_packets(&srx),
        vec![(WEATHER_HEAVY_RAIN as u32, 1.0, false)]
    );

    // 2. Stack Heavy Snow (331): emits SMSG_WEATHER(8, 1.0, false).
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_SNOW_WEATHER,
        player_guid,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        drain_weather_packets(&srx),
        vec![(WEATHER_HEAVY_SNOW as u32, 1.0, false)]
    );

    let slot_of = |sess: &WorldSession, sid: i32| {
        sess.hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .and_then(|a| {
                a.values()
                    .find(|app| app.spell_id == sid)
                    .map(|app| app.slot)
            })
    };

    // 3. Removing Rain while Snow is STILL active must NOT emit restore (Map.cpp:3853).
    let rain_slot = slot_of(&session, SPELL_RAIN_WEATHER).unwrap();
    assert!(session.remove_aura(rain_slot).is_ok());
    assert!(
        drain_weather_packets(&srx).is_empty(),
        "stacked ForceWeather aura must suppress zone weather restore"
    );

    // 4. Removing last ForceWeather (Snow) restores ZONE_DYNAMIC weather (2, 0.5, false).
    let snow_slot = slot_of(&session, SPELL_SNOW_WEATHER).unwrap();
    assert!(session.remove_aura(snow_slot).is_ok());
    assert_eq!(drain_weather_packets(&srx), vec![(2, 0.5, false)]);

    // 5. In a plain zone with NO ZoneDynamicInfo override, removing ForceWeather restores FINE (0, 0.0).
    {
        let mut mgr = manager.lock().unwrap();
        let _ = mgr.with_player_mut_like_cpp(handle, |p| {
            p.set_zone_id_like_cpp(ZONE_PLAIN);
        });
    }
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_RAIN_WEATHER,
        player_guid,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    let _ = drain_weather_packets(&srx);
    let rain_slot2 = slot_of(&session, SPELL_RAIN_WEATHER).unwrap();
    assert!(session.remove_aura(rain_slot2).is_ok());
    assert_eq!(
        drain_weather_packets(&srx),
        vec![(WEATHER_STATE_FINE, 0.0, false)],
        "plain zone without override must restore WEATHER_STATE_FINE (0, 0.0)"
    );
}
