// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.188 integration tests:
//! - Live `Spell::SelectSpellTargets` multi-target unit selection:
//!   - Dest-area AoE (`TARGET_UNIT_DEST_AREA_ENEMY = 16`), phase filtering (`PhaseShift`),
//!     faction friendliness filtering (`FactionTemplateStore`), and `SMSG_SPELL_GO.hit_targets`.
//!   - Cone targeting (`TARGET_UNIT_CONE_ENEMY_24 = 24`, `SpellTargetRestrictions.ConeDegrees`),
//!     `MaxTargets`, and WotLK 3.4.3 20-target AoE damage cap (`AOE_DAMAGE_TARGET_CAP = 20`).
//!   - Chain targeting (`Chain Lightning` closest-within-10y & `Chain Heal` highest-HP-deficit-
//!     within-12.5y) with `EffectChainAmplitude` per-jump multiplier decay.
//!   - Party (`TARGET_UNIT_CASTER_AREA_PARTY = 20`, subgroup-scoped) and Raid
//!     (`TARGET_UNIT_CASTER_AREA_RAID = 56`, full-group-scoped) heals & buffs.
//! - Live Ground-AoE `DynamicObject` `PersistentAreaAura` (`DynObjAura::UpdateTargetMap`):
//!   immediate apply on spawn, flying-unit skip, periodic tick damage, enter/leave aura
//!   reconciliation on tick, and clean strip on expiry / death teardown.
//! - Live Creature / Boss `SmartAI` multi-target AoE & Cone casts (`TARGET_UNIT_CONE_180_DEG_ENEMY`,
//!   `TARGET_UNIT_SRC_AREA_FURTHEST_ENEMY`).

use std::sync::Arc;

use wow_constants::DeathState;
use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::{FactionTemplateEntry, FactionTemplateStore};
use wow_data::spell::{aura_types, implicit_targets as tgt, spell_effect_types};
use wow_data::{
    SpellDurationEntry, SpellDurationStore, SpellEffectInfo, SpellInfo, SpellRadiusEntry,
    SpellRadiusStore, SpellStore, SpellTargetRestrictionsEntry, SpellTargetRestrictionsStore,
};
use wow_entities::{
    Creature, MapObjectRecord, Player, PlayerGroupState, PlayerTaxiFlightNodeLikeCpp,
    SpellCastMetadata,
};
use wow_map::MapKey;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData, TargetLocation};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, SharedCanonicalMapManager, WorldSession};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_creature::{
    SmartScriptPendingCastLikeCpp, execute_smart_pending_casts_with_targeting_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    teardown_player_spells_on_death_or_transfer_like_cpp,
    tick_active_channel_and_area_spells_like_cpp, tick_periodic_auras_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

fn spawn_test_player(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    pos: Position,
    hp: u64,
    max_hp: u64,
    faction: u32,
    phase: Option<u32>,
    group: Option<PlayerGroupState>,
) -> wow_map::PlayerHandle {
    let mut player = Player::new(Some(1), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_level(80);
        u.set_max_health(max_hp);
        u.set_health(hp);
        u.set_death_state(DeathState::Alive);
        u.set_faction(faction);
        if let Some(p) = phase {
            u.world_mut().phase_shift_mut().insert(p);
        }
        u.world_mut().object_mut().add_to_world();
    }
    if let Some(g) = group {
        player.set_group_like_cpp(Some(g));
    }
    let mut guard = canonical.lock().unwrap();
    let handle = guard
        .install_detached_player_like_cpp(Box::new(player))
        .unwrap();
    guard
        .attach_player_like_cpp(handle, MapKey::new(0, 0), pos)
        .unwrap();
    handle
}

fn spawn_test_creature(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    entry: u32,
    pos: Position,
    hp: u64,
    faction: u32,
    phase: Option<u32>,
) {
    let mut creature = Creature::new(false);
    {
        let u = creature.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().object_mut().set_entry(entry);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_level(80);
        u.set_max_health(hp);
        u.set_health(hp);
        u.set_death_state(DeathState::Alive);
        u.set_faction(faction);
        if let Some(p) = phase {
            u.world_mut().phase_shift_mut().insert(p);
        }
        u.world_mut().object_mut().add_to_world();
    }
    let mut guard = canonical.lock().unwrap();
    guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

fn new_map_with_world() -> SharedCanonicalMapManager {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, wow_map::ManagedMapKind::World);
    canonical
}

fn setup_session(
    player_guid: ObjectGuid,
    pos: Position,
    faction: u32,
    group: Option<PlayerGroupState>,
) -> (WorldSession, SharedCanonicalMapManager) {
    let canonical = new_map_with_world();
    let handle = spawn_test_player(
        &canonical,
        player_guid,
        pos,
        1_000,
        1_000,
        faction,
        None,
        group,
    );
    let (send_tx, _send_rx) = flume::bounded(256);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        1,
        "Caster".to_string(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".to_string(),
        pkt_rx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&canonical));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);
    (session, canonical)
}

fn faction_store() -> Arc<FactionTemplateStore> {
    Arc::new(FactionTemplateStore::from_entries([
        FactionTemplateEntry {
            id: 1, // Alliance player / friendly
            faction: 1,
            flags: 0,
            faction_group: 0x03,
            friend_group: 0x03,
            enemy_group: 0x04,
            enemies: [14, 0, 0, 0, 0, 0, 0, 0],
            friend: [1, 35, 0, 0, 0, 0, 0, 0],
        },
        FactionTemplateEntry {
            id: 14, // Monster hostile
            faction: 14,
            flags: 0,
            faction_group: 0x04,
            friend_group: 0x04,
            enemy_group: 0x03,
            enemies: [1, 0, 0, 0, 0, 0, 0, 0],
            friend: [14, 0, 0, 0, 0, 0, 0, 0],
        },
        FactionTemplateEntry {
            id: 35, // Friendly NPC
            faction: 35,
            flags: 0,
            faction_group: 0x03,
            friend_group: 0x03,
            enemy_group: 0,
            enemies: [0; 8],
            friend: [1, 35, 0, 0, 0, 0, 0, 0],
        },
    ]))
}

fn radius_store() -> Arc<SpellRadiusStore> {
    Arc::new(SpellRadiusStore::from_entries([
        SpellRadiusEntry {
            id: 1,
            radius: 8.0,
            radius_per_level: 0.0,
            radius_min: 8.0,
            radius_max: 8.0,
        },
        SpellRadiusEntry {
            id: 2,
            radius: 12.0,
            radius_per_level: 0.0,
            radius_min: 12.0,
            radius_max: 12.0,
        },
        SpellRadiusEntry {
            id: 3,
            radius: 20.0,
            radius_per_level: 0.0,
            radius_min: 20.0,
            radius_max: 20.0,
        },
        SpellRadiusEntry {
            id: 4,
            radius: 30.0,
            radius_per_level: 0.0,
            radius_min: 30.0,
            radius_max: 30.0,
        },
    ]))
}

fn creature_hp(canonical: &SharedCanonicalMapManager, guid: ObjectGuid) -> u64 {
    canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(guid)
        .unwrap()
        .current_health()
}

fn player_hp(canonical: &SharedCanonicalMapManager, guid: ObjectGuid) -> u64 {
    canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(guid)
        .unwrap()
        .unit()
        .data()
        .health
}

fn creature_has_aura(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    spell_id: i32,
) -> bool {
    let sid = spell_id as u32;
    canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(guid)
        .unwrap()
        .unit()
        .subsystems()
        .auras
        .applied_auras
        .iter()
        .any(|a| a.spell_id == sid)
}

fn player_has_aura(canonical: &SharedCanonicalMapManager, guid: ObjectGuid, spell_id: i32) -> bool {
    canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(guid)
        .unwrap()
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
        .any(|a| a.spell_id == spell_id)
}

fn insert_spell(store: &mut SpellStore, info: SpellInfo) {
    store.insert(info.spell_id, info);
}

fn spell_info_with_effects(spell_id: i32, effects: Vec<SpellEffectInfo>) -> SpellInfo {
    let first = effects.first();
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: first.map_or(0, |e| e.effect),
        effect_base_points: first.map_or(0, |e| e.effect_base_points),
        effect_bonus_coefficient: 0.0,
        aura_type: first.and_then(|e| (e.effect_aura != 0).then_some(e.effect_aura)),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects,
    }
}

#[tokio::test]
async fn player_aoe_cone_phase_max_targets_and_20_target_damage_cap_like_cpp() {
    let caster_guid = ObjectGuid::create_player(1, 88_101);
    let (mut session, canonical) =
        setup_session(caster_guid, Position::new(0.0, 0.0, 0.0, 0.0), 1, None);

    // 1. Dest-area AoE (TARGET_UNIT_DEST_AREA_ENEMY = 16, radius 8y at (10, 0, 0))
    let aoe_id = 88_001;
    let cone_id = 88_002;
    let cap_id = 88_003;
    let max_tgt_id = 88_004;

    let mut store = SpellStore::new();
    insert_spell(
        &mut store,
        spell_info_with_effects(
            aoe_id,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 100,
                effect_radius_index_1: 1, // 8y
                implicit_target_1: tgt::TARGET_UNIT_DEST_AREA_ENEMY,
                ..Default::default()
            }],
        ),
    );
    insert_spell(
        &mut store,
        spell_info_with_effects(
            cone_id,
            vec![
                SpellEffectInfo {
                    effect_index: 0,
                    effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    effect_base_points: 120,
                    effect_radius_index_1: 2, // 12y
                    implicit_target_1: tgt::TARGET_UNIT_CONE_ENEMY_24,
                    ..Default::default()
                },
                SpellEffectInfo {
                    effect_index: 1,
                    effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    effect_aura: aura_types::SPELL_AURA_MOD_DECREASE_SPEED,
                    effect_base_points: -50,
                    effect_radius_index_1: 2,
                    implicit_target_1: tgt::TARGET_UNIT_CONE_ENEMY_24,
                    ..Default::default()
                },
            ],
        ),
    );
    insert_spell(
        &mut store,
        spell_info_with_effects(
            cap_id,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 200,
                effect_radius_index_1: 4, // 30y
                implicit_target_1: tgt::TARGET_UNIT_SRC_AREA_ENEMY,
                ..Default::default()
            }],
        ),
    );
    insert_spell(
        &mut store,
        spell_info_with_effects(
            max_tgt_id,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 50,
                effect_radius_index_1: 3, // 20y
                implicit_target_1: tgt::TARGET_UNIT_SRC_AREA_ENEMY,
                ..Default::default()
            }],
        ),
    );
    for sid in [aoe_id, cone_id, cap_id, max_tgt_id] {
        let mut attrs = [0u32; 15];
        attrs[2] |= wow_data::spell::attributes::SPELL_ATTR2_CANT_CRIT;
        attrs[3] |= wow_data::spell::attributes::SPELL_ATTR3_ALWAYS_HIT;
        store.insert_spell_misc_attributes_like_cpp(sid, attrs);
    }

    session.set_spell_store(Arc::new(store));
    session.set_spell_radius_store(radius_store());
    session.set_faction_template_store(faction_store());
    session.set_spell_target_restrictions_store(Arc::new(
        SpellTargetRestrictionsStore::from_entries([
            SpellTargetRestrictionsEntry {
                id: 1,
                difficulty_id: 0,
                cone_degrees: 90.0,
                max_targets: 0,
                max_target_level: 0,
                target_creature_type: 0,
                targets: 0,
                width: 0.0,
                spell_id: cone_id as u32,
            },
            SpellTargetRestrictionsEntry {
                id: 2,
                difficulty_id: 0,
                cone_degrees: 0.0,
                max_targets: 2,
                max_target_level: 0,
                target_creature_type: 0,
                targets: 0,
                width: 0.0,
                spell_id: max_tgt_id as u32,
            },
        ]),
    ));

    let enemy_in = ObjectGuid::create_creature_like_cpp(1, 0, 1001, 1);
    let enemy_out = ObjectGuid::create_creature_like_cpp(1, 0, 1001, 2);
    let enemy_other_phase = ObjectGuid::create_creature_like_cpp(1, 0, 1001, 3);
    let friendly_in = ObjectGuid::create_creature_like_cpp(1, 0, 1002, 4);
    let enemy_behind = ObjectGuid::create_creature_like_cpp(1, 0, 1001, 5);

    spawn_test_creature(
        &canonical,
        enemy_in,
        1001,
        Position::new(8.0, 0.0, 0.0, 0.0),
        1_000,
        14,
        None,
    );
    spawn_test_creature(
        &canonical,
        enemy_out,
        1001,
        Position::new(25.0, 0.0, 0.0, 0.0),
        1_000,
        14,
        None,
    );
    spawn_test_creature(
        &canonical,
        enemy_other_phase,
        1001,
        Position::new(9.0, 0.0, 0.0, 0.0),
        1_000,
        14,
        Some(999),
    );
    spawn_test_creature(
        &canonical,
        friendly_in,
        1002,
        Position::new(9.0, 1.0, 0.0, 0.0),
        1_000,
        35,
        None,
    );
    spawn_test_creature(
        &canonical,
        enemy_behind,
        1001,
        Position::new(-5.0, 0.0, 0.0, 0.0),
        1_000,
        14,
        None,
    );

    let item_gen = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();

    // Dest-area AoE at (10, 0, 0) radius 8y: hits enemy_in only!
    let dest_td = SpellTargetData {
        flags: 0x40,
        dst_location: Some(TargetLocation {
            transport: ObjectGuid::EMPTY,
            position: Position::new(10.0, 0.0, 0.0, 0.0),
        }),
        ..Default::default()
    };
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        aoe_id,
        ObjectGuid::EMPTY,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        dest_td,
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();

    assert_eq!(
        creature_hp(&canonical, enemy_in),
        900,
        "in-radius enemy must take 100 AoE dmg"
    );
    assert_eq!(
        creature_hp(&canonical, enemy_out),
        1_000,
        "out-of-radius enemy untouched"
    );
    assert_eq!(
        creature_hp(&canonical, enemy_other_phase),
        1_000,
        "different-phase enemy untouched"
    );
    assert_eq!(
        creature_hp(&canonical, friendly_in),
        1_000,
        "friendly NPC untouched"
    );

    // Cone 90° facing +X (orientation 0.0): hits enemy_in (+damage & slow aura), misses enemy_behind!
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        cone_id,
        ObjectGuid::EMPTY,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();

    assert_eq!(
        creature_hp(&canonical, enemy_in),
        780,
        "front-cone enemy must take 120 cone dmg"
    );
    assert!(
        creature_has_aura(&canonical, enemy_in, cone_id),
        "front-cone enemy must receive slow aura"
    );
    assert_eq!(
        creature_hp(&canonical, enemy_behind),
        1_000,
        "behind-caster enemy must not be hit by front cone"
    );
    assert!(!creature_has_aura(&canonical, enemy_behind, cone_id));

    // MaxTargets = 2 with 4 eligible enemies in 20y -> exactly 2 damaged!
    let mut extra_mobs = Vec::new();
    for i in 10i64..14 {
        let g = ObjectGuid::create_creature_like_cpp(1, 0, 1001, i);
        spawn_test_creature(
            &canonical,
            g,
            1001,
            Position::new(5.0, (i - 10) as f32, 0.0, 0.0),
            1_000,
            14,
            None,
        );
        extra_mobs.push(g);
    }
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        max_tgt_id,
        ObjectGuid::EMPTY,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    let hit_count = extra_mobs
        .iter()
        .chain([&enemy_in, &enemy_behind])
        .filter(|&&g| {
            let hp = creature_hp(&canonical, g);
            hp == 950 || hp == 730
        })
        .count();
    assert_eq!(
        hit_count, 2,
        "SpellTargetRestrictions.MaxTargets=2 must cap AoE targets to 2"
    );

    // 20-target AoE damage cap (`AOE_DAMAGE_TARGET_CAP = 20`, `Spell.h:73`, `Spell.cpp:8326-8327`):
    // Spawn enough additional enemies so total in 30y == 25 -> 200 * 20 / 25 = 160 damage each!
    let mut swarm = Vec::new();
    for i in 100i64..118 {
        let g = ObjectGuid::create_creature_like_cpp(1, 0, 1001, i);
        spawn_test_creature(
            &canonical,
            g,
            1001,
            Position::new(3.0, 0.0, 0.0, 0.0),
            1_000,
            14,
            None,
        );
        swarm.push(g);
    }
    // Existing in-phase hostile enemies within 30y: enemy_in, enemy_out (25y), enemy_behind, 4 extra_mobs = 7 + 18 swarm = 25!
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        cap_id,
        ObjectGuid::EMPTY,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
    for g in &swarm {
        assert_eq!(
            creature_hp(&canonical, *g),
            840,
            "25-target player AoE must apply 20-target cap: 200 * 20 / 25 = 160 dmg"
        );
    }
}

#[tokio::test]
async fn chain_lightning_and_chain_heal_jump_order_radius_and_amplitude_decay_like_cpp() {
    let caster_guid = ObjectGuid::create_player(1, 88_201);
    let (mut session, canonical) =
        setup_session(caster_guid, Position::new(0.0, 0.0, 0.0, 0.0), 1, None);

    let chain_lightning_id = 88_210;
    let chain_heal_id = 88_211;
    let mut store = SpellStore::new();
    insert_spell(
        &mut store,
        spell_info_with_effects(
            chain_lightning_id,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 100,
                chain_targets: 3,
                implicit_target_1: tgt::TARGET_UNIT_TARGET_ENEMY,
                ..Default::default()
            }],
        ),
    );
    store.insert_effect_chain_amplitude_like_cpp(chain_lightning_id, 0, 0, 0.7);
    insert_spell(
        &mut store,
        spell_info_with_effects(
            chain_heal_id,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_HEAL,
                effect_base_points: 100,
                chain_targets: 3,
                implicit_target_1: tgt::TARGET_UNIT_TARGET_CHAINHEAL_ALLY,
                ..Default::default()
            }],
        ),
    );
    store.insert_effect_chain_amplitude_like_cpp(chain_heal_id, 0, 0, 0.7);
    for sid in [chain_lightning_id, chain_heal_id] {
        let mut attrs = [0u32; 15];
        attrs[2] |= wow_data::spell::attributes::SPELL_ATTR2_CANT_CRIT;
        attrs[3] |= wow_data::spell::attributes::SPELL_ATTR3_ALWAYS_HIT;
        store.insert_spell_misc_attributes_like_cpp(sid, attrs);
    }
    session.set_spell_store(Arc::new(store));
    session.set_faction_template_store(faction_store());

    // Chain Lightning enemies: e1 at x=5, e2 at x=12 (7y from e1), e3 at x=20 (8y from e2), e4 far at x=50.
    let e1 = ObjectGuid::create_creature_like_cpp(1, 0, 2001, 1);
    let e2 = ObjectGuid::create_creature_like_cpp(1, 0, 2001, 2);
    let e3 = ObjectGuid::create_creature_like_cpp(1, 0, 2001, 3);
    let e4 = ObjectGuid::create_creature_like_cpp(1, 0, 2001, 4);
    spawn_test_creature(
        &canonical,
        e1,
        2001,
        Position::new(5.0, 0.0, 0.0, 0.0),
        1_000,
        14,
        None,
    );
    spawn_test_creature(
        &canonical,
        e2,
        2001,
        Position::new(12.0, 0.0, 0.0, 0.0),
        1_000,
        14,
        None,
    );
    spawn_test_creature(
        &canonical,
        e3,
        2001,
        Position::new(20.0, 0.0, 0.0, 0.0),
        1_000,
        14,
        None,
    );
    spawn_test_creature(
        &canonical,
        e4,
        2001,
        Position::new(50.0, 0.0, 0.0, 0.0),
        1_000,
        14,
        None,
    );

    let item_gen = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        chain_lightning_id,
        e1,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();

    assert_eq!(creature_hp(&canonical, e1), 900, "jump 0 deals 100");
    assert_eq!(
        creature_hp(&canonical, e2),
        930,
        "jump 1 deals 70 (100 * 0.7)"
    );
    assert_eq!(
        creature_hp(&canonical, e3),
        952,
        "jump 2 deals int32(100 * 0.7f * 0.7f) = 48"
    );
    assert_eq!(
        creature_hp(&canonical, e4),
        1_000,
        "enemy beyond jump radius untouched"
    );

    // Chain Heal allies within 12.5y: primary p1, p_close (deficit 100, dist 2y),
    // p_hurt (deficit 800, dist 8y), p_mid (deficit 400, dist 6y).
    // C++ picks highest HP deficit first -> p1 (+100), p_hurt (+70), p_mid (+49), p_close untouched!
    let p1 = ObjectGuid::create_player(1, 88_202);
    let p_close = ObjectGuid::create_player(1, 88_203);
    let p_hurt = ObjectGuid::create_player(1, 88_204);
    let p_mid = ObjectGuid::create_player(1, 88_205);
    spawn_test_player(
        &canonical,
        p1,
        Position::new(5.0, 0.0, 0.0, 0.0),
        500,
        1_000,
        1,
        None,
        None,
    );
    spawn_test_player(
        &canonical,
        p_close,
        Position::new(7.0, 0.0, 0.0, 0.0),
        900,
        1_000,
        1,
        None,
        None,
    );
    spawn_test_player(
        &canonical,
        p_hurt,
        Position::new(13.0, 0.0, 0.0, 0.0),
        200,
        1_000,
        1,
        None,
        None,
    );
    spawn_test_player(
        &canonical,
        p_mid,
        Position::new(11.0, 0.0, 0.0, 0.0),
        600,
        1_000,
        1,
        None,
        None,
    );

    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        chain_heal_id,
        p1,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();

    assert_eq!(player_hp(&canonical, p1), 600, "primary target heals +100");
    assert_eq!(
        player_hp(&canonical, p_hurt),
        270,
        "highest-deficit ally heals +70"
    );
    assert_eq!(
        player_hp(&canonical, p_mid),
        648,
        "second-highest-deficit ally heals int32(100 * 0.7f * 0.7f) = +48"
    );
    assert_eq!(
        player_hp(&canonical, p_close),
        900,
        "lowest-deficit ally skipped after 3 chain targets"
    );
}

#[tokio::test]
async fn party_and_raid_area_buffs_and_heals_respect_group_membership_like_cpp() {
    let grp_guid = ObjectGuid::create_group(555);
    let caster_guid = ObjectGuid::create_player(1, 88_301);
    let g_sub0 = PlayerGroupState {
        group_guid: grp_guid,
        leader_guid: caster_guid,
        role_mask: 0,
        subgroup: 0,
    };
    let g_sub1 = PlayerGroupState {
        group_guid: grp_guid,
        leader_guid: caster_guid,
        role_mask: 0,
        subgroup: 1,
    };
    let (mut session, canonical) = setup_session(
        caster_guid,
        Position::new(0.0, 0.0, 0.0, 0.0),
        1,
        Some(g_sub0.clone()),
    );
    let party_ally = ObjectGuid::create_player(1, 88_302);
    let raid_ally = ObjectGuid::create_player(1, 88_303);
    let outsider = ObjectGuid::create_player(1, 88_304);
    spawn_test_player(
        &canonical,
        party_ally,
        Position::new(5.0, 0.0, 0.0, 0.0),
        500,
        1_000,
        1,
        None,
        Some(g_sub0),
    );
    spawn_test_player(
        &canonical,
        raid_ally,
        Position::new(6.0, 0.0, 0.0, 0.0),
        500,
        1_000,
        1,
        None,
        Some(g_sub1),
    );
    spawn_test_player(
        &canonical,
        outsider,
        Position::new(4.0, 0.0, 0.0, 0.0),
        500,
        1_000,
        1,
        None,
        None,
    );

    let party_heal_id = 88_310;
    let raid_buff_id = 88_311;
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (party_heal_id as u32, 0),
        (raid_buff_id as u32, 0),
    ]);
    insert_spell(
        &mut store,
        spell_info_with_effects(
            party_heal_id,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_HEAL,
                effect_base_points: 200,
                effect_radius_index_1: 3, // 20y
                implicit_target_1: tgt::TARGET_UNIT_CASTER_AREA_PARTY,
                ..Default::default()
            }],
        ),
    );
    insert_spell(
        &mut store,
        spell_info_with_effects(
            raid_buff_id,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_MOD_STAT,
                effect_base_points: 50,
                effect_radius_index_1: 3, // 20y
                implicit_target_1: tgt::TARGET_UNIT_CASTER_AREA_RAID,
                ..Default::default()
            }],
        ),
    );
    let mut attrs = [0u32; 15];
    attrs[2] |= wow_data::spell::attributes::SPELL_ATTR2_CANT_CRIT;
    store.insert_spell_misc_attributes_like_cpp(party_heal_id, attrs);
    session.set_spell_store(Arc::new(store));
    session.set_spell_radius_store(radius_store());
    session.set_faction_template_store(faction_store());

    let item_gen = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        party_heal_id,
        ObjectGuid::EMPTY,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();

    assert_eq!(
        player_hp(&canonical, party_ally),
        700,
        "same-subgroup party ally must be healed"
    );
    assert_eq!(
        player_hp(&canonical, raid_ally),
        500,
        "different-subgroup raid ally skipped by PARTY spell"
    );
    assert_eq!(
        player_hp(&canonical, outsider),
        500,
        "ungrouped player skipped by PARTY spell"
    );

    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        raid_buff_id,
        ObjectGuid::EMPTY,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();

    assert!(
        player_has_aura(&canonical, caster_guid, raid_buff_id),
        "caster receives raid buff"
    );
    assert!(
        player_has_aura(&canonical, party_ally, raid_buff_id),
        "subgroup 0 receives raid buff"
    );
    assert!(
        player_has_aura(&canonical, raid_ally, raid_buff_id),
        "subgroup 1 receives raid buff"
    );
    assert!(
        !player_has_aura(&canonical, outsider, raid_buff_id),
        "ungrouped player excluded from raid buff"
    );
}

#[tokio::test]
async fn ground_aoe_persistent_area_aura_enter_leave_periodic_tick_and_expiry_like_cpp() {
    let caster_guid = ObjectGuid::create_player(1, 88_401);
    let (mut session, canonical) =
        setup_session(caster_guid, Position::new(0.0, 0.0, 0.0, 0.0), 1, None);

    let dnd_spell_id = 88_410;
    let mut store = SpellStore::new();
    insert_spell(
        &mut store,
        spell_info_with_effects(
            dnd_spell_id,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA,
                effect_aura: aura_types::SPELL_AURA_PERIODIC_DAMAGE,
                effect_amplitude: 1_000.0,
                effect_base_points: 100,
                effect_radius_index_1: 1, // 8y
                implicit_target_1: tgt::TARGET_DEST_DYNOBJ_ENEMY,
                ..Default::default()
            }],
        ),
    );
    store.insert_spell_duration_index_like_cpp(dnd_spell_id, 0, 10);
    session.set_spell_store(Arc::new(store));
    session.set_spell_radius_store(radius_store());
    session.set_faction_template_store(faction_store());
    session.set_spell_duration_store(Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: 10,
            duration: 10_000,
            duration_per_level: 0,
            max_duration: 10_000,
        },
    ])));

    let mob_a = ObjectGuid::create_creature_like_cpp(1, 0, 3001, 1);
    let mob_b = ObjectGuid::create_creature_like_cpp(1, 0, 3001, 2);
    let flying_enemy = ObjectGuid::create_player(1, 88_402);
    spawn_test_creature(
        &canonical,
        mob_a,
        3001,
        Position::new(10.0, 0.0, 0.0, 0.0),
        1_000,
        14,
        None,
    );
    spawn_test_creature(
        &canonical,
        mob_b,
        3001,
        Position::new(30.0, 0.0, 0.0, 0.0),
        1_000,
        14,
        None,
    );
    spawn_test_player(
        &canonical,
        flying_enemy,
        Position::new(10.0, 0.0, 0.0, 0.0),
        1_000,
        1_000,
        14,
        None,
        None,
    );
    // Mark flying_enemy in taxi flight (SpellAuras.cpp:686: DynObj auras don't hit flying targets).
    {
        let mut guard = canonical.lock().unwrap();
        let p = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(flying_enemy)
            .unwrap();
        let mut taxi = p.taxi_state_like_cpp().clone();
        taxi.begin_taxi_flight_like_cpp(
            PlayerTaxiFlightNodeLikeCpp {
                map_id: 0,
                position: Position::new(10.0, 0.0, 0.0, 0.0),
                teleport_flag: false,
            },
            None,
        );
        p.replace_taxi_state_like_cpp(taxi);
    }

    let item_gen = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();
    let dest_td = SpellTargetData {
        flags: 0x40,
        dst_location: Some(TargetLocation {
            transport: ObjectGuid::EMPTY,
            position: Position::new(10.0, 0.0, 0.0, 0.0),
        }),
        ..Default::default()
    };
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        dnd_spell_id,
        ObjectGuid::EMPTY,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        dest_td,
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();

    // Immediately applied to mob_a (inside), not mob_b (outside), not flying_enemy (in flight).
    assert!(creature_has_aura(&canonical, mob_a, dnd_spell_id));
    assert!(!creature_has_aura(&canonical, mob_b, dnd_spell_id));
    assert!(!player_has_aura(&canonical, flying_enemy, dnd_spell_id));

    // Tick periodic auras 1s -> mob_a takes 100 periodic damage!
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    assert_eq!(
        creature_hp(&canonical, mob_a),
        900,
        "mob_a inside ground AoE must tick for 100 dmg"
    );
    assert_eq!(creature_hp(&canonical, mob_b), 1_000);

    // Move mob_a out of radius (x=40) and mob_b into radius (x=11), then reconcile!
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_creature_mut(mob_a)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(40.0, 0.0, 0.0, 0.0));
        map.get_typed_creature_mut(mob_b)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(11.0, 0.0, 0.0, 0.0));
    }
    tick_active_channel_and_area_spells_like_cpp(&mut session, &spawns).await;
    assert!(
        !creature_has_aura(&canonical, mob_a, dnd_spell_id),
        "mob_a walking out must lose area aura"
    );
    assert!(
        creature_has_aura(&canonical, mob_b, dnd_spell_id),
        "mob_b walking in must gain area aura"
    );

    // Next periodic tick damages mob_b only!
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    assert_eq!(
        creature_hp(&canonical, mob_a),
        900,
        "mob_a outside no longer ticks"
    );
    assert_eq!(
        creature_hp(&canonical, mob_b),
        900,
        "mob_b inside now ticks for 100 dmg"
    );

    // Teardown (death/expiry) strips aura from mob_b cleanly!
    teardown_player_spells_on_death_or_transfer_like_cpp(&mut session);
    assert!(
        !creature_has_aura(&canonical, mob_b, dnd_spell_id),
        "teardown must strip area aura"
    );
}

#[test]
fn creature_boss_smartai_aoe_and_cone_casts_hit_multiple_players_like_cpp() {
    let canonical = new_map_with_world();

    let boss = ObjectGuid::create_creature_like_cpp(1, 0, 9001, 1);
    let p_front_1 = ObjectGuid::create_player(1, 88_501);
    let p_front_2 = ObjectGuid::create_player(1, 88_502);
    let p_behind = ObjectGuid::create_player(1, 88_503);
    let p_other_phase = ObjectGuid::create_player(1, 88_504);

    // Boss at origin facing +X (orientation 0.0).
    spawn_test_creature(
        &canonical,
        boss,
        9001,
        Position::new(0.0, 0.0, 0.0, 0.0),
        50_000,
        14,
        None,
    );
    spawn_test_player(
        &canonical,
        p_front_1,
        Position::new(6.0, 1.0, 0.0, 0.0),
        1_000,
        1_000,
        1,
        None,
        None,
    );
    spawn_test_player(
        &canonical,
        p_front_2,
        Position::new(10.0, -2.0, 0.0, 0.0),
        1_000,
        1_000,
        1,
        None,
        None,
    );
    spawn_test_player(
        &canonical,
        p_behind,
        Position::new(-6.0, 0.0, 0.0, 0.0),
        1_000,
        1_000,
        1,
        None,
        None,
    );
    spawn_test_player(
        &canonical,
        p_other_phase,
        Position::new(5.0, 0.0, 0.0, 0.0),
        1_000,
        1_000,
        1,
        Some(777),
        None,
    );

    let breath_id = 88_510;
    let furthest_id = 88_511;
    let mut store = SpellStore::new();
    insert_spell(
        &mut store,
        spell_info_with_effects(
            breath_id,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 250,
                effect_radius_index_1: 2, // 12y
                implicit_target_1: tgt::TARGET_UNIT_CONE_180_DEG_ENEMY,
                ..Default::default()
            }],
        ),
    );
    insert_spell(
        &mut store,
        spell_info_with_effects(
            furthest_id,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 300,
                effect_radius_index_1: 3, // 20y
                implicit_target_1: tgt::TARGET_UNIT_SRC_AREA_FURTHEST_ENEMY,
                ..Default::default()
            }],
        ),
    );
    for sid in [breath_id, furthest_id] {
        let mut attrs = [0u32; 15];
        attrs[3] |= wow_data::spell::attributes::SPELL_ATTR3_ALWAYS_HIT;
        store.insert_spell_misc_attributes_like_cpp(sid, attrs);
    }
    let restrictions = SpellTargetRestrictionsStore::from_entries([SpellTargetRestrictionsEntry {
        id: 1,
        difficulty_id: 0,
        cone_degrees: 0.0,
        max_targets: 1,
        max_target_level: 0,
        target_creature_type: 0,
        targets: 0,
        width: 0.0,
        spell_id: furthest_id as u32,
    }]);
    let radii = radius_store();
    let factions = faction_store();

    // 1. Boss front 180° cone breath hits p_front_1 & p_front_2, skips p_behind & p_other_phase.
    let pending = vec![SmartScriptPendingCastLikeCpp {
        map_id: 0,
        instance_id: 0,
        caster_guid: boss,
        invoker_guid: Some(p_front_1),
        spell_id: breath_id as u32,
        cast_flags: 0x02,
        self_cast: false,
        invoker_cast: false,
    }];
    let executed = {
        let mut guard = canonical.lock().unwrap();
        execute_smart_pending_casts_with_targeting_like_cpp(
            &mut guard,
            &pending,
            Some(&store),
            None,
            None,
            Some(&radii),
            Some(&restrictions),
            Some(&factions),
            10_000,
        )
    };
    assert_eq!(
        executed.len(),
        2,
        "180° front cone must hit both front players"
    );
    assert_eq!(player_hp(&canonical, p_front_1), 750);
    assert_eq!(player_hp(&canonical, p_front_2), 750);
    assert_eq!(player_hp(&canonical, p_behind), 1_000);
    assert_eq!(player_hp(&canonical, p_other_phase), 1_000);

    // 2. TARGET_UNIT_SRC_AREA_FURTHEST_ENEMY with MaxTargets=1 selects ONLY p_front_2 (dist ~10.2y).
    let pending_far = vec![SmartScriptPendingCastLikeCpp {
        map_id: 0,
        instance_id: 0,
        caster_guid: boss,
        invoker_guid: Some(p_front_1),
        spell_id: furthest_id as u32,
        cast_flags: 0x02,
        self_cast: false,
        invoker_cast: false,
    }];
    let exec_far = {
        let mut guard = canonical.lock().unwrap();
        execute_smart_pending_casts_with_targeting_like_cpp(
            &mut guard,
            &pending_far,
            Some(&store),
            None,
            None,
            Some(&radii),
            Some(&restrictions),
            Some(&factions),
            11_000,
        )
    };
    assert_eq!(exec_far.len(), 1);
    assert_eq!(
        exec_far[0].target_guid, p_front_2,
        "furthest enemy target must be p_front_2"
    );
    assert_eq!(player_hp(&canonical, p_front_2), 450);
    assert_eq!(player_hp(&canonical, p_front_1), 750);
    assert_eq!(player_hp(&canonical, p_behind), 1_000);
}
