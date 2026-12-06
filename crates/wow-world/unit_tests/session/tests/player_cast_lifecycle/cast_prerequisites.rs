// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Issue #30 `[M3.1] Spell cast prerequisites`:
//! range, melee reach, launch tolerance, ground destination, facing, LOS,
//! movement gating & interruption, caster CC flags, dead target, client
//! reagents, category cooldowns, spell charges, and GCD persistence guard.

use super::*;
use wow_constants::{SpellCastResult, UnitFlags, movement::MovementFlag};
use wow_data::spell::{attributes, aura_types, cast_prerequisites, spell_effect_types};
use wow_data::spell_db2::{
    SpellCategoriesEntry, SpellCategoriesStore, SpellCategoryEntry, SpellCategoryStore,
    SpellCooldownsEntry, SpellCooldownsStore, SpellMiscStore, SpellRangeEntry, SpellRangeStore,
};
use wow_entities::{Creature, SpellCastLocationLikeCpp, SpellCastTargetsLikeCpp};

const PREREQ_SPELL_ID: i32 = 133;
const SIBLING_SPELL_ID: i32 = 134;
const REAGENT_ITEM_ENTRY: u32 = 17_031;

fn range_entry(id: u32, flags: u8, range_min: [f32; 2], range_max: [f32; 2]) -> SpellRangeEntry {
    SpellRangeEntry {
        id,
        flags,
        range_min,
        range_max,
        display_name: String::new(),
        display_name_short: String::new(),
    }
}

fn category_entry(id: u32, max_charges: i8, charge_recovery_time: i32) -> SpellCategoryEntry {
    SpellCategoryEntry {
        id,
        name: String::new(),
        flags: 0,
        uses_per_week: 0,
        max_charges,
        charge_recovery_time,
        type_mask: 0,
    }
}

async fn tick_active_cast(session: &mut WorldSession) {
    let generators = session.id_generators_for_test_like_cpp();
    let creature_spawns = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_spell::tick_active_spell_cast_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &creature_spawns,
    )
    .await;
}

fn configure_cast_visuals(session: &mut WorldSession) {
    session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
        spell_x_spell_visual_store: Some(Arc::new(wow_data::SpellXSpellVisualStore::from_entries(
            [],
        ))),
        ..Default::default()
    });
}

fn read_cast_failed(bytes: &[u8]) -> (i32, i32, i32) {
    let mut packet = wow_packet::WorldPacket::from_bytes(bytes);
    assert_eq!(
        packet.read_uint16().expect("opcode"),
        ServerOpcodes::CastFailed as u16
    );
    packet.read_packed_guid().expect("cast ID");
    packet.read_int32().expect("spell ID");
    wow_packet::packets::spell::SpellCastVisual::read(&mut packet).expect("visual");
    let reason = packet.read_int32().expect("reason");
    let arg1 = packet.read_int32().expect("fail_arg1");
    let arg2 = packet.read_int32().expect("fail_arg2");
    (reason, arg1, arg2)
}

fn drain_frames(send_rx: &flume::Receiver<Vec<u8>>) -> Vec<Vec<u8>> {
    std::iter::from_fn(|| send_rx.try_recv().ok()).collect()
}

fn find_cast_failed(frames: &[Vec<u8>]) -> Option<(i32, i32, i32)> {
    frames
        .iter()
        .find(|f| {
            f.len() >= 2 && u16::from_le_bytes([f[0], f[1]]) == ServerOpcodes::CastFailed as u16
        })
        .map(|f| read_cast_failed(f))
}

fn has_opcode(frames: &[Vec<u8>], opcode: ServerOpcodes) -> bool {
    frames
        .iter()
        .any(|f| f.len() >= 2 && u16::from_le_bytes([f[0], f[1]]) == opcode as u16)
}

fn spawn_creature(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    position: Position,
    alive: bool,
) {
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature.unit_mut().world_mut().object_mut().set_entry(777);
    creature.unit_mut().world_mut().set_map(571, 0).unwrap();
    creature.unit_mut().world_mut().relocate(position);
    creature.unit_mut().world_mut().set_combat_reach(1.5);
    creature.unit_mut().set_bounding_radius(0.5);
    creature.unit_mut().set_max_health(500);
    creature.unit_mut().set_health(if alive { 500 } else { 0 });
    creature.unit_mut().set_death_state(if alive {
        wow_constants::DeathState::Alive
    } else {
        wow_constants::DeathState::Corpse
    });
    creature.unit_mut().world_mut().object_mut().add_to_world();
    canonical
        .lock()
        .unwrap()
        .find_map_mut(571, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(wow_entities::MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

fn damage_spell(spell_id: i32, cast_time_ms: u32) -> SpellInfo {
    let mut spell = minimal_spell();
    spell.spell_id = spell_id;
    spell.cast_time_ms = cast_time_ms;
    spell.effect_type = spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE;
    spell.effect_base_points = 10;
    spell.effects = vec![wow_data::SpellEffectInfo {
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
        effect_base_points: 10,
        implicit_target_1: 6, // TARGET_UNIT_TARGET_ENEMY
        ..Default::default()
    }];
    spell
}

fn cast_request(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: i32,
    id: i64,
    dst: Option<Position>,
) -> RepresentedPendingSpellCastRequestLikeCpp {
    let mut target_data = SpellCastTargetsLikeCpp::default();
    if !target.is_empty() && target != caster {
        target_data.unit = target;
    }
    if let Some(position) = dst {
        target_data.dst_location = Some(SpellCastLocationLikeCpp {
            transport: ObjectGuid::EMPTY,
            position,
        });
    }
    RepresentedPendingSpellCastRequestLikeCpp {
        cast_id: ObjectGuid::new(6, id),
        spell_id,
        casting_unit_guid: caster,
        target_guid: target,
        target_data,
        spell_visual: Default::default(),
        metadata: Default::default(),
    }
}

#[tokio::test]
async fn range_ranged_min_max_melee_and_ground_dst_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_001);
    let target_guid = test_creature_guid(61_002);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::ZERO,
    );
    session
        .mutate_canonical_player_like_cpp(|p| p.unit_mut().world_mut().set_combat_reach(1.5))
        .unwrap();
    spawn_creature(
        &canonical,
        target_guid,
        Position::new(40.0, 0.0, 0.0, 0.0),
        true,
    );
    configure_cast_visuals(&mut session);
    session.set_known_spells_like_cpp(vec![PREREQ_SPELL_ID, SIBLING_SPELL_ID, 135]);

    // Range 10: 30yd standard; Range 11: melee; Range 12: ranged 5-35yd (minRange + meleeRange).
    session.set_spell_range_store(Arc::new(SpellRangeStore::from_entries([
        range_entry(10, 0, [0.0, 0.0], [30.0, 30.0]),
        range_entry(
            11,
            cast_prerequisites::SPELL_RANGE_MELEE,
            [0.0, 0.0],
            [0.0, 0.0],
        ),
        range_entry(
            12,
            cast_prerequisites::SPELL_RANGE_RANGED,
            [5.0, 5.0],
            [35.0, 35.0],
        ),
    ])));

    let mut store = SpellStore::new();
    store.insert(PREREQ_SPELL_ID, damage_spell(PREREQ_SPELL_ID, 0));
    store.insert_spell_range_index_like_cpp(PREREQ_SPELL_ID, 0, 10);
    store.insert(SIBLING_SPELL_ID, damage_spell(SIBLING_SPELL_ID, 0));
    store.insert_spell_range_index_like_cpp(SIBLING_SPELL_ID, 0, 11);
    store.insert(135, damage_spell(135, 0));
    store.insert_spell_range_index_like_cpp(135, 0, 12);
    session.set_spell_store(Arc::new(store));

    // 1. Target at 40yd > 30 + 3.0 reach -> OutOfRange
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 1, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
        Some(SpellCastResult::OutOfRange as i32)
    );

    // 2. Ground dst at 35yd > 30yd (no unit target reach added) -> OutOfRange
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(
            player_guid,
            player_guid,
            PREREQ_SPELL_ID,
            2,
            Some(Position::new(35.0, 0.0, 0.0, 0.0))
        )
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
        Some(SpellCastResult::OutOfRange as i32)
    );

    // 3. Move target to 4.8yd: inside melee range (5.0yd), too close for ranged min (5 + 5 = 10yd)
    session
        .mutate_world_creature(target_guid, |c| {
            c.unit_mut()
                .world_mut()
                .relocate(Position::new(4.8, 0.0, 0.0, 0.0));
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, 135, 3, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
        Some(SpellCastResult::OutOfRange as i32),
        "ranged spell below min_range + melee_range must reject with OutOfRange"
    );

    // Melee spell at 4.8yd <= GetMeleeRange(1.5, 1.5) = 5.0 -> succeeds (SMSG_SPELL_GO)
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, SIBLING_SPELL_ID, 4, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let frames = drain_frames(&send_rx);
    assert!(has_opcode(&frames, ServerOpcodes::SpellGo));
    assert!(find_cast_failed(&frames).is_none());

    // Move target to 6.0yd > 5.0yd melee range -> OutOfRange
    session
        .mutate_world_creature(target_guid, |c| {
            c.unit_mut()
                .world_mut()
                .relocate(Position::new(6.0, 0.0, 0.0, 0.0));
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, SIBLING_SPELL_ID, 5, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
        Some(SpellCastResult::OutOfRange as i32)
    );
}

#[tokio::test]
async fn range_launch_tolerance_accepts_small_drift_and_rejects_far_drift_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_010);
    let target_guid = test_creature_guid(61_011);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::ZERO,
    );
    session
        .mutate_canonical_player_like_cpp(|p| p.unit_mut().world_mut().set_combat_reach(1.5))
        .unwrap();
    spawn_creature(
        &canonical,
        target_guid,
        Position::new(25.0, 0.0, 0.0, 0.0),
        true,
    );
    configure_cast_visuals(&mut session);
    session.set_known_spells_like_cpp(vec![PREREQ_SPELL_ID]);
    session.set_spell_range_store(Arc::new(SpellRangeStore::from_entries([range_entry(
        10,
        0,
        [0.0, 0.0],
        [30.0, 30.0],
    )])));
    let mut store = SpellStore::new();
    store.insert(PREREQ_SPELL_ID, damage_spell(PREREQ_SPELL_ID, 1_500));
    store.insert_spell_range_index_like_cpp(PREREQ_SPELL_ID, 0, 10);
    session.set_spell_store(Arc::new(store));

    // Prepare timed cast at 25yd -> starts successfully
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 10, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let start_frames = drain_frames(&send_rx);
    assert!(has_opcode(&start_frames, ServerOpcodes::SpellStart));

    // Target moves to 35.0yd: maxRange = 30 + 3 = 33, launch tolerance +3.3 => 36.3yd -> allowed!
    session
        .mutate_world_creature(target_guid, |c| {
            c.unit_mut()
                .world_mut()
                .relocate(Position::new(35.0, 0.0, 0.0, 0.0));
        })
        .unwrap();
    session
        .mutate_cast_execution_like_cpp(|exec| {
            if let Some(active) = exec.active.as_mut() {
                active.cast_time_ms = 0;
            }
        })
        .unwrap();
    tick_active_cast(&mut session).await;
    let launch_frames = drain_frames(&send_rx);
    assert!(
        has_opcode(&launch_frames, ServerOpcodes::SpellGo),
        "small drift inside 10% launch tolerance must succeed"
    );

    // Prepare another cast at 25yd, then move target to 45yd (> 36.3yd) -> fails at launch!
    session
        .mutate_world_creature(target_guid, |c| {
            c.unit_mut()
                .world_mut()
                .relocate(Position::new(25.0, 0.0, 0.0, 0.0));
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 11, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let _ = drain_frames(&send_rx);

    session
        .mutate_world_creature(target_guid, |c| {
            c.unit_mut()
                .world_mut()
                .relocate(Position::new(45.0, 0.0, 0.0, 0.0));
        })
        .unwrap();
    session
        .mutate_cast_execution_like_cpp(|exec| {
            if let Some(active) = exec.active.as_mut() {
                active.cast_time_ms = 0;
            }
        })
        .unwrap();
    tick_active_cast(&mut session).await;
    let fail_frames = drain_frames(&send_rx);
    assert_eq!(
        find_cast_failed(&fail_frames).map(|r| r.0),
        Some(SpellCastResult::OutOfRange as i32)
    );
    assert!(!has_opcode(&fail_frames, ServerOpcodes::SpellGo));
}

#[tokio::test]
async fn facing_infront_and_boundary_radius_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_020);
    let target_guid = test_creature_guid(61_021);
    // Caster faces +X (orientation = 0.0)
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::ZERO,
    );
    // Target behind caster at -10.0 on X axis
    spawn_creature(
        &canonical,
        target_guid,
        Position::new(-10.0, 0.0, 0.0, 0.0),
        true,
    );
    configure_cast_visuals(&mut session);
    session.set_known_spells_like_cpp(vec![PREREQ_SPELL_ID]);
    session.set_spell_range_store(Arc::new(SpellRangeStore::from_entries([range_entry(
        10,
        0,
        [0.0, 0.0],
        [30.0, 30.0],
    )])));
    let mut store = SpellStore::new();
    store.insert(PREREQ_SPELL_ID, damage_spell(PREREQ_SPELL_ID, 0));
    store.insert_spell_range_index_like_cpp(PREREQ_SPELL_ID, 0, 10);
    store.insert_facing_caster_flags_like_cpp(
        PREREQ_SPELL_ID,
        cast_prerequisites::SPELL_FACING_FLAG_INFRONT,
    );
    session.set_spell_store(Arc::new(store));

    // Behind caster at 10yd -> UnitNotInfront
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 20, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
        Some(SpellCastResult::UnitNotInfront as i32)
    );

    // Behind caster but within IsWithinBoundaryRadius (1.5yd <= MIN_MELEE_REACH 2.0) -> allowed!
    session
        .mutate_world_creature(target_guid, |c| {
            c.unit_mut()
                .world_mut()
                .relocate(Position::new(-1.5, 0.0, 0.0, 0.0));
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 21, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let frames = drain_frames(&send_rx);
    assert!(has_opcode(&frames, ServerOpcodes::SpellGo));

    // In front at +10yd -> allowed!
    session
        .mutate_world_creature(target_guid, |c| {
            c.unit_mut()
                .world_mut()
                .relocate(Position::new(10.0, 0.0, 0.0, 0.0));
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 22, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let frames = drain_frames(&send_rx);
    assert!(has_opcode(&frames, ServerOpcodes::SpellGo));
}

#[tokio::test]
async fn line_of_sight_blocked_and_ignore_los_attribute_like_cpp() {
    #[derive(Debug)]
    struct BlockingLos;
    impl wow_map::StaticVMapLineOfSightProvider for BlockingLos {
        fn is_in_line_of_sight(&self, _query: wow_map::VMapLineOfSightQuery) -> bool {
            false
        }
    }

    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_030);
    let target_guid = test_creature_guid(61_031);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::ZERO,
    );
    spawn_creature(
        &canonical,
        target_guid,
        Position::new(10.0, 0.0, 0.0, 0.0),
        true,
    );
    session.core.live_terrain = Some(Arc::new(
        crate::terrain::LiveTerrainHeights::new_with_static_vmap_line_of_sight(
            "/tmp/rustycore-cast-prereq-los-test",
            Arc::new(BlockingLos),
        ),
    ));
    configure_cast_visuals(&mut session);
    session.set_known_spells_like_cpp(vec![PREREQ_SPELL_ID, SIBLING_SPELL_ID]);

    let mut store = SpellStore::new();
    store.insert(PREREQ_SPELL_ID, damage_spell(PREREQ_SPELL_ID, 0));
    store.insert(SIBLING_SPELL_ID, damage_spell(SIBLING_SPELL_ID, 0));
    let mut ignore_los_attrs = [0u32; 15];
    ignore_los_attrs[2] = attributes::SPELL_ATTR2_IGNORE_LINE_OF_SIGHT;
    store.insert_spell_misc_attributes_like_cpp(SIBLING_SPELL_ID, ignore_los_attrs);
    session.set_spell_store(Arc::new(store));

    // Normal spell -> LineOfSight
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 30, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
        Some(SpellCastResult::LineOfSight as i32)
    );

    // Ground dst -> LineOfSight
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(
            player_guid,
            player_guid,
            PREREQ_SPELL_ID,
            31,
            Some(Position::new(10.0, 0.0, 0.0, 0.0))
        )
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
        Some(SpellCastResult::LineOfSight as i32)
    );

    // SPELL_ATTR2_IGNORE_LINE_OF_SIGHT -> allowed!
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, SIBLING_SPELL_ID, 32, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let frames = drain_frames(&send_rx);
    assert!(has_opcode(&frames, ServerOpcodes::SpellGo));
}

#[tokio::test]
async fn movement_blocks_timed_cast_allows_instant_and_cast_while_walking_and_interrupts_active_cast_like_cpp()
 {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_040);
    let target_guid = test_creature_guid(61_041);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::ZERO,
    );
    spawn_creature(
        &canonical,
        target_guid,
        Position::new(10.0, 0.0, 0.0, 0.0),
        true,
    );
    configure_cast_visuals(&mut session);
    session.set_known_spells_like_cpp(vec![PREREQ_SPELL_ID, SIBLING_SPELL_ID]);

    let walk_aura_spell_id = 79_206;
    let mut walk_aura_spell = minimal_spell();
    walk_aura_spell.spell_id = walk_aura_spell_id;
    walk_aura_spell.effects = vec![wow_data::SpellEffectInfo {
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: aura_types::SPELL_AURA_CAST_WHILE_WALKING_ALL,
        ..Default::default()
    }];

    let mut store = SpellStore::new();
    store.insert(PREREQ_SPELL_ID, damage_spell(PREREQ_SPELL_ID, 2_000));
    store.insert_spell_cast_interrupt_flags_like_cpp(
        PREREQ_SPELL_ID,
        0,
        cast_prerequisites::SPELL_INTERRUPT_FLAG_MOVEMENT,
    );
    store.insert(SIBLING_SPELL_ID, damage_spell(SIBLING_SPELL_ID, 0));
    store.insert_spell_cast_interrupt_flags_like_cpp(
        SIBLING_SPELL_ID,
        0,
        cast_prerequisites::SPELL_INTERRUPT_FLAG_MOVEMENT,
    );
    store.insert(walk_aura_spell_id, walk_aura_spell);
    session.set_spell_store(Arc::new(store));

    // 1. Moving rejects timed cast with Moving
    session
        .mutate_canonical_player_like_cpp(|p| {
            p.unit_mut()
                .set_movement_flags_like_cpp(MovementFlag::FORWARD);
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 40, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
        Some(SpellCastResult::Moving as i32)
    );

    // 2. Instant cast succeeds while moving
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, SIBLING_SPELL_ID, 41, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert!(has_opcode(&drain_frames(&send_rx), ServerOpcodes::SpellGo));

    // 3. Timed cast succeeds while moving when SPELL_AURA_CAST_WHILE_WALKING_ALL is active
    wow_world_spell::insert_player_visible_aura_like_cpp(
        &mut session,
        wow_entities::AuraApplicationLikeCpp {
            spell_id: walk_aura_spell_id,
            difficulty_id: 0,
            caster_guid: player_guid,
            slot: 0,
            duration_total: 15_000,
            duration_remaining: 15_000,
            stack_count: 1,
            aura_flags: 0,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: std::time::Instant::now(),
        },
    );
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 42, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert!(has_opcode(
        &drain_frames(&send_rx),
        ServerOpcodes::SpellStart
    ));
    assert!(session.active_spell_cast_snapshot_like_cpp().is_some());

    // Clear active cast & walking aura, stand still, start timed cast, then move -> interrupts!
    session
        .mutate_cast_execution_like_cpp(|exec| exec.active = None)
        .unwrap();
    session
        .mutate_canonical_player_like_cpp(|p| {
            p.unit_mut()
                .subsystems_mut()
                .auras
                .remove_runtime_application_like_cpp(0);
            p.unit_mut()
                .set_movement_flags_like_cpp(MovementFlag::empty());
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 43, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let _ = drain_frames(&send_rx);
    assert!(session.active_spell_cast_snapshot_like_cpp().is_some());

    // Movement packet with FORWARD interrupts active timed cast
    let interrupted =
        wow_world_spell::interrupt_active_player_cast_on_movement_like_cpp(&mut session);
    assert!(interrupted);
    assert!(session.active_spell_cast_snapshot_like_cpp().is_none());
    let interrupt_frames = drain_frames(&send_rx);
    assert_eq!(
        find_cast_failed(&interrupt_frames).map(|r| r.0),
        Some(SpellCastResult::Interrupted as i32)
    );
    assert!(has_opcode(&interrupt_frames, ServerOpcodes::SpellFailure));
    assert!(has_opcode(
        &interrupt_frames,
        ServerOpcodes::SpellFailedOther
    ));
}

#[tokio::test]
async fn caster_cc_flags_and_dead_target_with_attribute_overrides_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_050);
    let dead_target = test_creature_guid(61_051);
    let alive_target = test_creature_guid(61_052);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::ZERO,
    );
    spawn_creature(
        &canonical,
        dead_target,
        Position::new(5.0, 0.0, 0.0, 0.0),
        false,
    );
    spawn_creature(
        &canonical,
        alive_target,
        Position::new(5.0, 0.0, 0.0, 0.0),
        true,
    );
    configure_cast_visuals(&mut session);
    session.set_known_spells_like_cpp(vec![PREREQ_SPELL_ID, SIBLING_SPELL_ID, 135, 136]);

    // Hydrate SpellCategories so prevention_type (Silence=1, Pacify=2) is authoritative
    let categories = SpellCategoriesStore::from_entries([
        SpellCategoriesEntry {
            id: 1,
            spell_id: PREREQ_SPELL_ID as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: cast_prerequisites::SPELL_PREVENTION_TYPE_SILENCE as i8,
            start_recovery_category: 0,
            charge_category: 0,
        },
        SpellCategoriesEntry {
            id: 2,
            spell_id: 136,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: cast_prerequisites::SPELL_PREVENTION_TYPE_PACIFY as i8,
            start_recovery_category: 0,
            charge_category: 0,
        },
    ]);
    let mut store = SpellStore::new().hydrate_effective_core_db2_like_cpp(
        wow_data::EffectiveCoreSpellDb2StoresLikeCpp::new(
            categories,
            SpellMiscStore::from_entries([]),
            wow_data::spell_db2::SpellEffectDb2Store::from_entries([]),
            wow_data::spell_db2::SpellShapeshiftStore::from_entries([]),
            wow_data::spell_db2::SpellInterruptsStore::from_entries([]),
            wow_data::spell_db2::SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            wow_data::spell_db2::SpellCastingRequirementsStore::from_entries([]),
            wow_data::spell_db2::SpellPowerStore::from_entries([]),
            wow_data::spell_db2::SpellPowerDifficultyStore::from_entries([]),
        ),
    );
    store.insert(PREREQ_SPELL_ID, damage_spell(PREREQ_SPELL_ID, 0));
    store.insert(SIBLING_SPELL_ID, damage_spell(SIBLING_SPELL_ID, 0));
    let mut override_attrs = [0u32; 15];
    override_attrs[2] = attributes::SPELL_ATTR2_ALLOW_DEAD_TARGET;
    override_attrs[5] = attributes::SPELL_ATTR5_ALLOW_WHILE_STUNNED
        | attributes::SPELL_ATTR5_ALLOW_WHILE_CONFUSED
        | attributes::SPELL_ATTR5_ALLOW_WHILE_FLEEING;
    store.insert_spell_misc_attributes_like_cpp(SIBLING_SPELL_ID, override_attrs);
    let mut res_spell = minimal_spell();
    res_spell.spell_id = 135;
    res_spell.effect_type = spell_effect_types::SPELL_EFFECT_RESURRECT;
    store.insert(135, res_spell);
    store.insert(136, damage_spell(136, 0));
    session.set_spell_store(Arc::new(store));

    // Check Stunned / Confused / Fleeing / Silenced / Pacified
    for (flag, spell_id, expected, id) in [
        (
            UnitFlags::STUNNED,
            PREREQ_SPELL_ID,
            SpellCastResult::Stunned,
            50,
        ),
        (
            UnitFlags::CONFUSED,
            PREREQ_SPELL_ID,
            SpellCastResult::Confused,
            51,
        ),
        (
            UnitFlags::FLEEING,
            PREREQ_SPELL_ID,
            SpellCastResult::Fleeing,
            52,
        ),
        (
            UnitFlags::SILENCED,
            PREREQ_SPELL_ID,
            SpellCastResult::Silenced,
            53,
        ),
        (UnitFlags::PACIFIED, 136, SpellCastResult::Pacified, 54),
    ] {
        session
            .mutate_canonical_player_like_cpp(|p| p.unit_mut().set_unit_flags_like_cpp(flag))
            .unwrap();
        assert!(crate::player_cast::request(
            &mut session,
            cast_request(player_guid, alive_target, spell_id, id, None)
        ));
        session.tick_pending_spell_cast_request_like_cpp().await;
        assert_eq!(
            find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
            Some(expected as i32),
            "UnitFlag {flag:?} must produce {expected:?}"
        );
    }

    // Override spell allowed while stunned
    session
        .mutate_canonical_player_like_cpp(|p| {
            p.unit_mut().set_unit_flags_like_cpp(UnitFlags::STUNNED);
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, alive_target, SIBLING_SPELL_ID, 55, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert!(has_opcode(&drain_frames(&send_rx), ServerOpcodes::SpellGo));

    // Clear CC, test dead target -> TargetsDead vs SPELL_ATTR2_ALLOW_DEAD_TARGET
    session
        .mutate_canonical_player_like_cpp(|p| {
            p.unit_mut().set_unit_flags_like_cpp(UnitFlags::empty());
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, dead_target, PREREQ_SPELL_ID, 56, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
        Some(SpellCastResult::TargetsDead as i32)
    );

    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, dead_target, SIBLING_SPELL_ID, 57, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert!(has_opcode(&drain_frames(&send_rx), ServerOpcodes::SpellGo));
}

#[tokio::test]
async fn client_reagents_prepare_reject_launch_debit_midcast_removal_and_no_reagent_aura_like_cpp()
{
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_060);
    let target_guid = test_creature_guid(61_062);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::ZERO,
    );
    spawn_creature(
        &canonical,
        target_guid,
        Position::new(5.0, 0.0, 0.0, 0.0),
        true,
    );
    crate::native_death_test_fixtures::prepare(&mut session);
    configure_cast_visuals(&mut session);
    session.set_known_spells_like_cpp(vec![PREREQ_SPELL_ID, SIBLING_SPELL_ID]);

    let mut store = SpellStore::new();
    store.insert(PREREQ_SPELL_ID, damage_spell(PREREQ_SPELL_ID, 0));
    store.insert(SIBLING_SPELL_ID, damage_spell(SIBLING_SPELL_ID, 1_500));
    store.install_effective_cast_costs_like_cpp(
        wow_data::SpellCastCostStoreLikeCpp::from_effective_rows_like_cpp(
            [
                wow_data::SpellReagentsEntry {
                    id: 1,
                    spell_id: PREREQ_SPELL_ID,
                    reagent: [REAGENT_ITEM_ENTRY as i32, 0, 0, 0, 0, 0, 0, 0],
                    reagent_count: [2, 0, 0, 0, 0, 0, 0, 0],
                },
                wow_data::SpellReagentsEntry {
                    id: 2,
                    spell_id: SIBLING_SPELL_ID,
                    reagent: [REAGENT_ITEM_ENTRY as i32, 0, 0, 0, 0, 0, 0, 0],
                    reagent_count: [2, 0, 0, 0, 0, 0, 0, 0],
                },
            ],
            [],
        ),
    );
    session.set_spell_store(Arc::new(store));

    // 1. Only 1 reagent in backpack (needs 2) -> prepare rejects with Reagents + fail_arg1 = item_id
    let reagent_guid = ObjectGuid::create_item(1, 61_061);
    session.insert_inventory_item_like_cpp(
        INVENTORY_SLOT_ITEM_START,
        crate::session::InventoryItem {
            guid: reagent_guid,
            entry_id: REAGENT_ITEM_ENTRY,
            db_guid: reagent_guid.counter() as u64,
            inventory_type: Some(wow_constants::InventoryType::NonEquip as u8),
        },
    );
    let stack_one = session.make_inventory_item_object(
        reagent_guid,
        REAGENT_ITEM_ENTRY,
        player_guid,
        1,
        0,
        ItemContext::None,
        INVENTORY_SLOT_ITEM_START,
    );
    session.insert_inventory_item_object(stack_one);
    session
        .core
        .with_owned_player_mut_like_cpp(|p| {
            p.set_inventory_slot_count(16);
            p.store_top_level_item(INVENTORY_SLOT_ITEM_START, reagent_guid)
                .unwrap();
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 60, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)),
        Some((
            SpellCastResult::Reagents as i32,
            REAGENT_ITEM_ENTRY as i32,
            0
        ))
    );

    // 2. Give 3 reagents -> instant cast succeeds and debits 2, leaving 1!
    session
        .core
        .with_owned_player_mut_like_cpp(|p| {
            p.inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .get_mut(&reagent_guid)
                .unwrap()
                .set_count(3);
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, PREREQ_SPELL_ID, 61, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let frames = drain_frames(&send_rx);
    assert!(has_opcode(&frames, ServerOpcodes::SpellGo));
    let remaining = session
        .core
        .with_owned_player_like_cpp(|p| {
            p.inventory_runtime_like_cpp()
                .item_objects()
                .get(&reagent_guid)
                .map(|i| i.count())
        })
        .flatten();
    assert_eq!(
        remaining,
        Some(1),
        "2 of 3 reagents must be debited on launch"
    );

    // 3. Timed cast: start with 2 reagents, drop to 1 mid-cast -> launch fails with Reagents and no SpellGo!
    session
        .core
        .with_owned_player_mut_like_cpp(|p| {
            p.inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .get_mut(&reagent_guid)
                .unwrap()
                .set_count(2);
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, SIBLING_SPELL_ID, 62, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert!(has_opcode(
        &drain_frames(&send_rx),
        ServerOpcodes::SpellStart
    ));

    session
        .core
        .with_owned_player_mut_like_cpp(|p| {
            p.inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .get_mut(&reagent_guid)
                .unwrap()
                .set_count(1);
        })
        .unwrap();
    session
        .mutate_cast_execution_like_cpp(|exec| {
            if let Some(active) = exec.active.as_mut() {
                active.cast_time_ms = 0;
            }
        })
        .unwrap();
    tick_active_cast(&mut session).await;
    let late_frames = drain_frames(&send_rx);
    assert_eq!(
        find_cast_failed(&late_frames),
        Some((
            SpellCastResult::Reagents as i32,
            REAGENT_ITEM_ENTRY as i32,
            0
        ))
    );
    assert!(!has_opcode(&late_frames, ServerOpcodes::SpellGo));
}

#[tokio::test]
async fn category_cooldown_charges_and_gcd_not_persisted_as_spell_cooldown_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_070);
    let target_guid = test_creature_guid(61_071);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::ZERO,
    );
    spawn_creature(
        &canonical,
        target_guid,
        Position::new(5.0, 0.0, 0.0, 0.0),
        true,
    );
    crate::native_death_test_fixtures::prepare(&mut session);
    session
        .core
        .with_owned_player_mut_like_cpp(|p| {
            let history = &mut p.unit_mut().subsystems_mut().spells.history;
            history.cooldowns_loaded = true;
            history.charges_loaded = true;
        })
        .unwrap();
    configure_cast_visuals(&mut session);

    let cat_spell_a = 20_001;
    let cat_spell_b = 20_002;
    let charge_spell = 20_003;
    let gcd_only_spell = 20_004;
    session.set_known_spells_like_cpp(vec![cat_spell_a, cat_spell_b, charge_spell, gcd_only_spell]);

    let exact_keys = [
        (cat_spell_a as u32, 0),
        (cat_spell_b as u32, 0),
        (charge_spell as u32, 0),
        (gcd_only_spell as u32, 0),
    ];
    let mut store = crate::selected_spell_fixtures::canonical_spell_store(exact_keys)
        .hydrate_effective_core_db2_like_cpp(wow_data::EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([
                SpellCategoriesEntry {
                    id: 1,
                    spell_id: cat_spell_a as u32,
                    difficulty_id: 0,
                    category: 42,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 0,
                },
                SpellCategoriesEntry {
                    id: 2,
                    spell_id: cat_spell_b as u32,
                    difficulty_id: 0,
                    category: 42,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 0,
                },
                SpellCategoriesEntry {
                    id: 3,
                    spell_id: charge_spell as u32,
                    difficulty_id: 0,
                    category: 0,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 77,
                },
            ]),
            SpellMiscStore::from_entries([]),
            wow_data::spell_db2::SpellEffectDb2Store::from_entries([]),
            wow_data::spell_db2::SpellShapeshiftStore::from_entries([]),
            wow_data::spell_db2::SpellInterruptsStore::from_entries([]),
            wow_data::spell_db2::SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([
                SpellCooldownsEntry {
                    id: 1,
                    spell_id: cat_spell_a as u32,
                    difficulty_id: 0,
                    category_recovery_time: 10_000,
                    recovery_time: 0,
                    start_recovery_time: 0,
                },
                SpellCooldownsEntry {
                    id: 2,
                    spell_id: gcd_only_spell as u32,
                    difficulty_id: 0,
                    category_recovery_time: 0,
                    recovery_time: 0,
                    start_recovery_time: 1_500,
                },
            ]),
            wow_data::spell_db2::SpellCastingRequirementsStore::from_entries([]),
            wow_data::spell_db2::SpellPowerStore::from_entries([]),
            wow_data::spell_db2::SpellPowerDifficultyStore::from_entries([]),
        ));
    store.insert(cat_spell_a, damage_spell(cat_spell_a, 0));
    store.insert(cat_spell_b, damage_spell(cat_spell_b, 0));
    store.insert(charge_spell, damage_spell(charge_spell, 0));
    let mut gcd_spell = damage_spell(gcd_only_spell, 0);
    gcd_spell.cooldown_ms = 1_500;
    gcd_spell.recovery_time_ms = 0;
    store.insert(gcd_only_spell, gcd_spell);
    session.set_spell_store(Arc::new(store));
    session.catalogs.spell_catalogs.spell_category_store =
        Some(Arc::new(SpellCategoryStore::from_entries([
            category_entry(42, 0, 0),
            category_entry(77, 2, 15_000),
        ])));

    // 1. Cast cat_spell_a -> succeeds and starts category 42 cooldown, blocking cat_spell_b!
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, cat_spell_a, 70, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert!(has_opcode(&drain_frames(&send_rx), ServerOpcodes::SpellGo));

    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, cat_spell_b, 71, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
        Some(SpellCastResult::NotReady as i32),
        "sibling spell in active cooldown category must fail with NotReady"
    );

    // 2. Charge spell (max 2 charges): casts 1 and 2 succeed, cast 3 fails with NotReady!
    for id in [72, 73] {
        assert!(crate::player_cast::request(
            &mut session,
            cast_request(player_guid, target_guid, charge_spell, id, None)
        ));
        session.tick_pending_spell_cast_request_like_cpp().await;
        assert!(has_opcode(&drain_frames(&send_rx), ServerOpcodes::SpellGo));
    }
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, charge_spell, 74, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert_eq!(
        find_cast_failed(&drain_frames(&send_rx)).map(|r| r.0),
        Some(SpellCastResult::NotReady as i32),
        "3rd cast after consuming 2/2 charges must fail with NotReady"
    );

    // 3. GCD-only spell (recovery_time_ms=0, cooldown_ms=1500) must NOT persist a spell cooldown row!
    assert!(crate::player_cast::request(
        &mut session,
        cast_request(player_guid, target_guid, gcd_only_spell, 75, None)
    ));
    session.tick_pending_spell_cast_request_like_cpp().await;
    assert!(has_opcode(&drain_frames(&send_rx), ServerOpcodes::SpellGo));
    let persisted_gcd = session
        .core
        .with_owned_player_like_cpp(|p| {
            p.unit()
                .subsystems()
                .spells
                .history
                .cooldown(gcd_only_spell as u32)
                .is_some()
        })
        .unwrap();
    assert!(
        !persisted_gcd,
        "GCD-only spell must not persist a per-spell cooldown row in SpellHistory"
    );
}
