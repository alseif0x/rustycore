// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Issue #35 `[M3.6] Channeled spells, missiles/travel-time, ground-AOE + DynamicObject`:
//! - Channeled spell start (`SMSG_SPELL_CHANNEL_START`), update/finish (`SMSG_SPELL_CHANNEL_UPDATE`),
//!   cancel (`CMSG_CANCEL_CHANNELLING`), movement interruption, target-death cancellation, and
//!   post-channel spell-queue window (`<= 400ms`).
//! - Damage pushback & interruption (`Unit::DealDamage` -> `Spell::Delayed` / `SMSG_SPELL_DELAYED`,
//!   `Spell::DelayedChannel` / `SMSG_SPELL_CHANNEL_UPDATE` + `DynamicObject::Delay`, 2-hit cap,
//!   `SPELL_AURA_REDUCE_PUSHBACK`, DoT / self / `NO_PUSHBACK` exclusions, `DamageCancels` &
//!   `ZeroDamageCancels`).
//! - Missile travel time (`Spell::CalculateDelayMomentForDst` / `AddUnitTarget`), non-zero
//!   `MissileTrajectory.TravelTime` in `SMSG_SPELL_GO`, deferred hit delivery (`SPELL_STATE_DELAYED`),
//!   and in-flight target-death discard.
//! - Ground-AOE `SPELL_EFFECT_PERSISTENT_AREA_AURA` (`DynamicObjectType::AreaSpell`), dynamic
//!   target entry/exit tracking, and death/transfer teardown.

use super::*;
use crate::handlers::test_support::session_helpers::{creature_spawn_catalogs, pending_spell_cast};
use std::time::{Duration, Instant};
use wow_constants::SpellState;
use wow_data::spell::{attributes, aura_types, cast_prerequisites, spell_effect_types};
use wow_data::spell_db2::{
    SpellDurationEntry, SpellDurationStore, SpellRadiusEntry, SpellRadiusStore,
};
use wow_entities::{
    Creature, CurrentSpellSlot, DynamicObjectType, SpellCastLocationLikeCpp,
    SpellCastTargetsLikeCpp,
};
use wow_world_spell::{
    DamagePushbackOutcomeLikeCpp, apply_damage_pushback_and_interrupt_like_cpp,
    interrupt_active_player_cast_on_movement_like_cpp,
    teardown_player_spells_on_death_or_transfer_like_cpp,
};

const CHANNEL_SPELL_ID: i32 = 15_407;
const FOLLOWUP_SPELL_ID: i32 = 134;
const MISSILE_SPELL_ID: i32 = 133;
const AREA_SPELL_ID: i32 = 26_573;
const PUSHBACK_REDUCE_AURA_SPELL_ID: i32 = 90_149;
const NO_PUSHBACK_SRC_SPELL_ID: i32 = 90_150;

fn drain_frames(send_rx: &flume::Receiver<Vec<u8>>) -> Vec<Vec<u8>> {
    std::iter::from_fn(|| send_rx.try_recv().ok()).collect()
}

fn has_opcode(frames: &[Vec<u8>], opcode: ServerOpcodes) -> bool {
    frames
        .iter()
        .any(|f| f.len() >= 2 && u16::from_le_bytes([f[0], f[1]]) == opcode as u16)
}

fn find_opcode_frames(frames: &[Vec<u8>], opcode: ServerOpcodes) -> Vec<&[u8]> {
    frames
        .iter()
        .filter(|f| f.len() >= 2 && u16::from_le_bytes([f[0], f[1]]) == opcode as u16)
        .map(Vec::as_slice)
        .collect()
}

fn read_channel_start(bytes: &[u8]) -> (ObjectGuid, i32, u32) {
    let mut pkt = wow_packet::WorldPacket::from_bytes(bytes);
    assert_eq!(
        pkt.read_uint16().expect("opcode"),
        ServerOpcodes::SpellChannelStart as u16
    );
    let caster = pkt.read_packed_guid().expect("caster");
    let spell_id = pkt.read_int32().expect("spell_id");
    let _visual = wow_packet::packets::spell::SpellCastVisual::read(&mut pkt).expect("visual");
    let duration = pkt.read_uint32().expect("duration");
    (caster, spell_id, duration)
}

fn read_channel_update(bytes: &[u8]) -> (ObjectGuid, i32) {
    let mut pkt = wow_packet::WorldPacket::from_bytes(bytes);
    assert_eq!(
        pkt.read_uint16().expect("opcode"),
        ServerOpcodes::SpellChannelUpdate as u16
    );
    let caster = pkt.read_packed_guid().expect("caster");
    let remaining = pkt.read_int32().expect("remaining");
    (caster, remaining)
}

fn read_spell_delayed(bytes: &[u8]) -> (ObjectGuid, u32) {
    let mut pkt = wow_packet::WorldPacket::from_bytes(bytes);
    assert_eq!(
        pkt.read_uint16().expect("opcode"),
        ServerOpcodes::SpellDelayed as u16
    );
    let caster = pkt.read_packed_guid().expect("caster");
    let delay = pkt.read_uint32().expect("actual_delay");
    (caster, delay)
}

fn read_spell_go_trajectory_travel_time(bytes: &[u8]) -> (u32, u32) {
    let mut pkt = wow_packet::WorldPacket::from_bytes(bytes);
    assert_eq!(
        pkt.read_uint16().expect("opcode"),
        ServerOpcodes::SpellGo as u16
    );
    let _caster = pkt.read_packed_guid().expect("caster");
    let _caster_unit = pkt.read_packed_guid().expect("caster_unit");
    let _cast_id = pkt.read_packed_guid().expect("cast_id");
    let _orig_cast_id = pkt.read_packed_guid().expect("orig_cast_id");
    let _spell_id = pkt.read_int32().expect("spell_id");
    let _visual = wow_packet::packets::spell::SpellCastVisual::read(&mut pkt).expect("visual");
    let cast_flags = pkt.read_uint32().expect("cast_flags");
    let _cast_flags_ex = pkt.read_uint32().expect("cast_flags_ex");
    let _cast_time = pkt.read_uint32().expect("cast_time");
    let travel_time = pkt.read_uint32().expect("travel_time");
    (cast_flags, travel_time)
}

fn spell_with_id(spell_id: i32, cast_time_ms: u32) -> SpellInfo {
    let mut spell = minimal_spell();
    spell.spell_id = spell_id;
    spell.cast_time_ms = cast_time_ms;
    spell
}

async fn tick_active_cast(session: &mut WorldSession) {
    let generators = session.id_generators_for_test_like_cpp();
    let creature_spawns = creature_spawn_catalogs(&session);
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

fn spawn_creature(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    position: Position,
    health: u64,
) {
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature.unit_mut().world_mut().object_mut().set_entry(777);
    creature.unit_mut().world_mut().set_map(571, 0).unwrap();
    creature.unit_mut().world_mut().relocate(position);
    creature.unit_mut().world_mut().set_combat_reach(1.5);
    creature.unit_mut().set_bounding_radius(0.5);
    creature.unit_mut().set_max_health(health.max(1));
    creature.unit_mut().set_health(health);
    creature.unit_mut().set_death_state(if health > 0 {
        wow_constants::DeathState::Alive
    } else {
        wow_constants::DeathState::Dead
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

#[tokio::test]
async fn channel_start_update_cancel_movement_target_death_and_queue_window() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 35_001);
    let creature_guid = test_creature_guid(35_101);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::new(0.0, 0.0, 0.0, 0.0),
    );
    spawn_creature(
        &canonical,
        creature_guid,
        Position::new(10.0, 0.0, 0.0, 0.0),
        500,
    );
    configure_cast_visuals(&mut session);

    let mut store = SpellStore::new();
    store.insert(CHANNEL_SPELL_ID, spell_with_id(CHANNEL_SPELL_ID, 0));
    let mut attrs = [0u32; 15];
    attrs[1] = attributes::SPELL_ATTR1_IS_CHANNELLED;
    store.insert_spell_misc_attributes_like_cpp(CHANNEL_SPELL_ID, attrs);
    store.insert_spell_duration_index_like_cpp(CHANNEL_SPELL_ID, 0, 10);
    store.insert_spell_interrupt_flags_like_cpp(
        CHANNEL_SPELL_ID,
        [0, 0],
        [cast_prerequisites::SPELL_AURA_INTERRUPT_FLAG_MOVING, 0],
    );
    store.insert(FOLLOWUP_SPELL_ID, spell_with_id(FOLLOWUP_SPELL_ID, 0));
    session.set_spell_store(Arc::new(store));
    session.set_spell_duration_store(Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: 10,
            duration: 1_000,
            duration_per_level: 0,
            max_duration: 1_000,
        },
    ])));
    set_known_spells(&mut session, vec![CHANNEL_SPELL_ID, FOLLOWUP_SPELL_ID]);

    // 1. Cast channeled spell: emits SMSG_SPELL_GO + SMSG_SPELL_CHANNEL_START(1000ms)
    let mut req = request(player_guid, 1);
    req.spell_id = CHANNEL_SPELL_ID;
    req.target_guid = creature_guid;
    assert!(crate::player_cast::request(&mut session, req));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let frames = drain_frames(&send_rx);
    assert!(has_opcode(&frames, ServerOpcodes::SpellGo));
    let starts = find_opcode_frames(&frames, ServerOpcodes::SpellChannelStart);
    assert_eq!(starts.len(), 1);
    let (caster, spell_id, duration) = read_channel_start(starts[0]);
    assert_eq!(caster, player_guid);
    assert_eq!(spell_id, CHANNEL_SPELL_ID);
    assert_eq!(duration, 1_000);

    // Canonical CurrentSpellSlot::Channeled installed.
    let has_slot = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .current_spell(CurrentSpellSlot::Channeled)
        .is_some_and(|s| s.spell_id == CHANNEL_SPELL_ID as u32 && s.state == SpellState::Casting);
    assert!(has_slot);

    // 2. While remaining > 400ms, another spell request is rejected with SpellInProgress.
    let mut followup_too_early = request(player_guid, 2);
    followup_too_early.spell_id = FOLLOWUP_SPELL_ID;
    assert!(!crate::player_cast::request(
        &mut session,
        followup_too_early
    ));
    let early_frames = drain_frames(&send_rx);
    assert!(has_opcode(&early_frames, ServerOpcodes::CastFailed));

    // 3. Inside <= 400ms window, follow-up spell queues cleanly without firing immediately.
    {
        let mut manager = canonical.lock().unwrap();
        let player = manager
            .find_map_mut(571, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        let ch = player
            .unit_mut()
            .subsystems_mut()
            .spells
            .execution
            .active_channel
            .as_mut()
            .unwrap();
        ch.started_at = Instant::now() - Duration::from_millis(750);
    }
    let mut followup_queued = request(player_guid, 3);
    followup_queued.spell_id = FOLLOWUP_SPELL_ID;
    assert!(!crate::player_cast::request(&mut session, followup_queued));
    assert!(pending_spell_cast(&session).is_some());

    // 4. Expire channel -> tick sends SMSG_SPELL_CHANNEL_UPDATE(0) and queued spell executes!
    {
        let mut manager = canonical.lock().unwrap();
        let player = manager
            .find_map_mut(571, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        let ch = player
            .unit_mut()
            .subsystems_mut()
            .spells
            .execution
            .active_channel
            .as_mut()
            .unwrap();
        ch.started_at = Instant::now() - Duration::from_millis(1_100);
    }
    tick_active_cast(&mut session).await;
    session.tick_pending_spell_cast_request_like_cpp().await;
    let end_frames = drain_frames(&send_rx);
    let updates = find_opcode_frames(&end_frames, ServerOpcodes::SpellChannelUpdate);
    assert_eq!(updates.len(), 1);
    assert_eq!(read_channel_update(updates[0]), (player_guid, 0));
    assert!(
        has_opcode(&end_frames, ServerOpcodes::SpellGo),
        "queued follow-up spell must launch once channel finishes"
    );

    // 5. Movement interrupts an active channel with SpellAuraInterruptFlags::Moving.
    let mut req_move = request(player_guid, 4);
    req_move.spell_id = CHANNEL_SPELL_ID;
    req_move.target_guid = creature_guid;
    assert!(crate::player_cast::request(&mut session, req_move));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let _ = drain_frames(&send_rx);
    assert!(interrupt_active_player_cast_on_movement_like_cpp(
        &mut session
    ));
    let move_frames = drain_frames(&send_rx);
    let move_updates = find_opcode_frames(&move_frames, ServerOpcodes::SpellChannelUpdate);
    assert_eq!(move_updates.len(), 1);
    assert_eq!(read_channel_update(move_updates[0]), (player_guid, 0));

    // 6. CMSG_CANCEL_CHANNELLING cancels an active channel and sends SpellChannelUpdate(0).
    let mut req_cancel = request(player_guid, 5);
    req_cancel.spell_id = CHANNEL_SPELL_ID;
    req_cancel.target_guid = creature_guid;
    assert!(crate::player_cast::request(&mut session, req_cancel));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let _ = drain_frames(&send_rx);
    let mut cancel_bytes = Vec::with_capacity(8);
    cancel_bytes.extend_from_slice(&CHANNEL_SPELL_ID.to_le_bytes());
    cancel_bytes.extend_from_slice(&0_i32.to_le_bytes());
    let cancel_pkt = wow_packet::WorldPacket::from_bytes(&cancel_bytes);
    cancel_channelling(&mut session, cancel_pkt).await;
    let cancel_frames = drain_frames(&send_rx);
    let cancel_updates = find_opcode_frames(&cancel_frames, ServerOpcodes::SpellChannelUpdate);
    assert_eq!(cancel_updates.len(), 1);
    assert_eq!(read_channel_update(cancel_updates[0]), (player_guid, 0));

    // 7. Target death stops a single-target channel early on next tick (C++ UpdateChanneledTargetList).
    let mut req_target_dies = request(player_guid, 6);
    req_target_dies.spell_id = CHANNEL_SPELL_ID;
    req_target_dies.target_guid = creature_guid;
    assert!(crate::player_cast::request(&mut session, req_target_dies));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let _ = drain_frames(&send_rx);
    {
        let mut manager = canonical.lock().unwrap();
        let creature = manager
            .find_map_mut(571, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(creature_guid)
            .unwrap();
        creature.unit_mut().set_health(0);
        creature
            .unit_mut()
            .set_death_state(wow_constants::DeathState::Dead);
    }
    tick_active_cast(&mut session).await;
    let death_frames = drain_frames(&send_rx);
    let death_updates = find_opcode_frames(&death_frames, ServerOpcodes::SpellChannelUpdate);
    assert_eq!(death_updates.len(), 1);
    assert_eq!(read_channel_update(death_updates[0]), (player_guid, 0));
}

#[tokio::test]
async fn damage_pushback_and_interruption_on_casts_and_channels() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 35_002);
    let attacker_guid = test_creature_guid(35_201);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::new(0.0, 0.0, 0.0, 0.0),
    );
    spawn_creature(
        &canonical,
        attacker_guid,
        Position::new(5.0, 0.0, 0.0, 0.0),
        500,
    );
    configure_cast_visuals(&mut session);

    let mut store = SpellStore::new();
    // 2000ms cast with DamagePushbackPlayerOnly
    store.insert(MISSILE_SPELL_ID, spell_with_id(MISSILE_SPELL_ID, 2_000));
    store.insert_spell_cast_interrupt_flags_like_cpp(
        MISSILE_SPELL_ID,
        0,
        cast_prerequisites::SPELL_INTERRUPT_FLAG_DAMAGE_PUSHBACK_PLAYER_ONLY,
    );
    // DamageCancels + ZeroDamageCancels cast
    store.insert(FOLLOWUP_SPELL_ID, spell_with_id(FOLLOWUP_SPELL_ID, 2_000));
    store.insert_spell_cast_interrupt_flags_like_cpp(
        FOLLOWUP_SPELL_ID,
        0,
        cast_prerequisites::SPELL_INTERRUPT_FLAG_DAMAGE_CANCELS
            | cast_prerequisites::SPELL_INTERRUPT_FLAG_ZERO_DAMAGE_CANCELS,
    );
    // Source spell with SPELL_ATTR6_NO_PUSHBACK
    store.insert(
        NO_PUSHBACK_SRC_SPELL_ID,
        spell_with_id(NO_PUSHBACK_SRC_SPELL_ID, 0),
    );
    let mut no_pb_attrs = [0u32; 15];
    no_pb_attrs[6] = attributes::SPELL_ATTR6_NO_PUSHBACK;
    store.insert_spell_misc_attributes_like_cpp(NO_PUSHBACK_SRC_SPELL_ID, no_pb_attrs);

    // Aura spell with SPELL_AURA_REDUCE_PUSHBACK (50%)
    let mut reduce_pb_spell = spell_with_id(PUSHBACK_REDUCE_AURA_SPELL_ID, 0);
    reduce_pb_spell.effects = vec![wow_data::SpellEffectInfo {
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: aura_types::SPELL_AURA_REDUCE_PUSHBACK,
        effect_base_points: 50,
        ..Default::default()
    }];
    store.insert(PUSHBACK_REDUCE_AURA_SPELL_ID, reduce_pb_spell);

    // 4000ms channeled spell with DamageChannelDuration + PersistentAreaAura
    let mut ch_spell = spell_with_id(CHANNEL_SPELL_ID, 0);
    ch_spell.effects = vec![wow_data::SpellEffectInfo {
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA,
        effect_radius_index_1: 1,
        ..Default::default()
    }];
    store.insert(CHANNEL_SPELL_ID, ch_spell);
    let mut ch_attrs = [0u32; 15];
    ch_attrs[1] = attributes::SPELL_ATTR1_IS_SELF_CHANNELLED;
    store.insert_spell_misc_attributes_like_cpp(CHANNEL_SPELL_ID, ch_attrs);
    store.insert_spell_duration_index_like_cpp(CHANNEL_SPELL_ID, 0, 20);
    store.insert_spell_interrupt_flags_like_cpp(
        CHANNEL_SPELL_ID,
        [0, 0],
        [
            cast_prerequisites::SPELL_AURA_INTERRUPT_FLAG_DAMAGE_CHANNEL_DURATION,
            0,
        ],
    );

    session.set_spell_store(Arc::new(store));
    session.set_spell_duration_store(Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: 20,
            duration: 4_000,
            duration_per_level: 0,
            max_duration: 4_000,
        },
    ])));
    session.set_spell_radius_store(Arc::new(SpellRadiusStore::from_entries([
        SpellRadiusEntry {
            id: 1,
            radius: 8.0,
            radius_per_level: 0.0,
            radius_min: 8.0,
            radius_max: 8.0,
        },
    ])));
    set_known_spells(
        &mut session,
        vec![MISSILE_SPELL_ID, FOLLOWUP_SPELL_ID, CHANNEL_SPELL_ID],
    );

    // 1. Start 2000ms cast, backdate 1200ms elapsed so two full 500ms delays fit cleanly.
    let mut cast_req = request(player_guid, 10);
    cast_req.spell_id = MISSILE_SPELL_ID;
    assert!(crate::player_cast::request(&mut session, cast_req));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let _ = drain_frames(&send_rx);
    {
        let mut manager = canonical.lock().unwrap();
        let player = manager
            .find_map_mut(571, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        player
            .unit_mut()
            .subsystems_mut()
            .spells
            .execution
            .active
            .as_mut()
            .unwrap()
            .cast_start_time = Instant::now() - Duration::from_millis(1_200);
    }

    // Exclusions: DoT, self-damage, SPELL_ATTR6_NO_PUSHBACK -> Noop
    assert_eq!(
        apply_damage_pushback_and_interrupt_like_cpp(&mut session, attacker_guid, 50, None, true),
        DamagePushbackOutcomeLikeCpp::Noop
    );
    assert_eq!(
        apply_damage_pushback_and_interrupt_like_cpp(&mut session, player_guid, 50, None, false),
        DamagePushbackOutcomeLikeCpp::Noop
    );
    assert_eq!(
        apply_damage_pushback_and_interrupt_like_cpp(
            &mut session,
            attacker_guid,
            50,
            Some(NO_PUSHBACK_SRC_SPELL_ID),
            false
        ),
        DamagePushbackOutcomeLikeCpp::Noop
    );

    // Hit 1 -> 500ms delay + SMSG_SPELL_DELAYED(500)
    assert_eq!(
        apply_damage_pushback_and_interrupt_like_cpp(&mut session, attacker_guid, 50, None, false),
        DamagePushbackOutcomeLikeCpp::CastDelayed {
            actual_delay_ms: 500
        }
    );
    let frames_1 = drain_frames(&send_rx);
    let delayed_1 = find_opcode_frames(&frames_1, ServerOpcodes::SpellDelayed);
    assert_eq!(delayed_1.len(), 1);
    assert_eq!(read_spell_delayed(delayed_1[0]), (player_guid, 500));

    // Apply 50% pushback resistance aura -> Hit 2 delays by 250ms!
    wow_world_spell::insert_player_visible_aura_like_cpp(
        &mut session,
        wow_entities::AuraApplicationLikeCpp {
            spell_id: PUSHBACK_REDUCE_AURA_SPELL_ID,
            difficulty_id: 0,
            caster_guid: player_guid,
            slot: 0,
            duration_total: 30_000,
            duration_remaining: 30_000,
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
            applied_at: Instant::now(),
        },
    );
    assert_eq!(
        apply_damage_pushback_and_interrupt_like_cpp(&mut session, attacker_guid, 50, None, false),
        DamagePushbackOutcomeLikeCpp::CastDelayed {
            actual_delay_ms: 250
        }
    );
    let _ = drain_frames(&send_rx);

    // Hit 3 -> capped at 2 pushbacks per cast (`IsDelayableNoMore`)!
    assert_eq!(
        apply_damage_pushback_and_interrupt_like_cpp(&mut session, attacker_guid, 50, None, false),
        DamagePushbackOutcomeLikeCpp::Noop
    );
    // Cancel active cast & remove resistance aura
    cancel_client_cast_req(&mut session, Some(MISSILE_SPELL_ID));
    {
        let mut manager = canonical.lock().unwrap();
        let player = manager
            .find_map_mut(571, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        let _ = player
            .unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(0);
    }
    let _ = drain_frames(&send_rx);

    // 2. ZeroDamageCancels interrupts active cast even on 0 damage.
    let mut zero_req = request(player_guid, 11);
    zero_req.spell_id = FOLLOWUP_SPELL_ID;
    assert!(crate::player_cast::request(&mut session, zero_req));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let _ = drain_frames(&send_rx);
    assert_eq!(
        apply_damage_pushback_and_interrupt_like_cpp(&mut session, attacker_guid, 0, None, false),
        DamagePushbackOutcomeLikeCpp::CastInterrupted
    );
    let cancel_frames = drain_frames(&send_rx);
    assert!(has_opcode(&cancel_frames, ServerOpcodes::CastFailed));
    assert!(has_opcode(&cancel_frames, ServerOpcodes::SpellFailure));

    // 3. Channeled pushback: 25% of 4000ms = 1000ms per hit, max 2 hits, delays DynamicObject too!
    let mut ch_req = request(player_guid, 12);
    ch_req.spell_id = CHANNEL_SPELL_ID;
    ch_req.target_data = SpellCastTargetsLikeCpp {
        dst_location: Some(SpellCastLocationLikeCpp {
            transport: ObjectGuid::EMPTY,
            position: Position::new(2.0, 0.0, 0.0, 0.0),
        }),
        ..Default::default()
    };
    assert!(crate::player_cast::request(&mut session, ch_req));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let _ = drain_frames(&send_rx);

    let dyn_guid = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .subsystems()
        .spells
        .execution
        .active_channel
        .as_ref()
        .and_then(|c| c.dynamic_object_guid)
        .expect("channeled area spell must bind its DynamicObject");
    let dur_before = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_dynamic_object(dyn_guid)
        .unwrap()
        .duration_ms();

    let hit1 =
        apply_damage_pushback_and_interrupt_like_cpp(&mut session, attacker_guid, 100, None, false);
    assert!(matches!(
        hit1,
        DamagePushbackOutcomeLikeCpp::ChannelDelayed {
            actual_delay_ms: 1_000,
            ..
        }
    ));
    let ch_frames_1 = drain_frames(&send_rx);
    let ch_upd_1 = find_opcode_frames(&ch_frames_1, ServerOpcodes::SpellChannelUpdate);
    assert_eq!(ch_upd_1.len(), 1);
    let (_, rem_after_1) = read_channel_update(ch_upd_1[0]);
    assert!((2_500..=3_000).contains(&rem_after_1));
    let dur_after_1 = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_dynamic_object(dyn_guid)
        .unwrap()
        .duration_ms();
    assert_eq!(dur_before - dur_after_1, 1_000);

    // Hit 2 -> another 1000ms cut; Hit 3 -> capped at 2!
    assert!(matches!(
        apply_damage_pushback_and_interrupt_like_cpp(&mut session, attacker_guid, 100, None, false),
        DamagePushbackOutcomeLikeCpp::ChannelDelayed {
            actual_delay_ms: 1_000,
            ..
        }
    ));
    assert_eq!(
        apply_damage_pushback_and_interrupt_like_cpp(&mut session, attacker_guid, 100, None, false),
        DamagePushbackOutcomeLikeCpp::Noop
    );
}

#[tokio::test]
async fn missile_travel_time_defers_impact_and_publishes_nonzero_trajectory_time() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 35_003);
    let creature_guid = test_creature_guid(35_301);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::new(0.0, 0.0, 0.0, 0.0),
    );
    // Creature 20 yards away, 500 HP.
    spawn_creature(
        &canonical,
        creature_guid,
        Position::new(20.0, 0.0, 0.0, 0.0),
        500,
    );
    configure_cast_visuals(&mut session);

    let mut store = SpellStore::new();
    let mut missile_spell = spell_with_id(MISSILE_SPELL_ID, 0);
    missile_spell.effect_type = spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE;
    missile_spell.effect_base_points = 75;
    missile_spell.effects = vec![wow_data::SpellEffectInfo {
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
        effect_base_points: 75,
        ..Default::default()
    }];
    store.insert(MISSILE_SPELL_ID, missile_spell);
    store.insert_spell_speed_and_launch_delay_like_cpp(MISSILE_SPELL_ID, 0, 20.0, 0.0);
    session.set_spell_store(Arc::new(store));
    set_known_spells(&mut session, vec![MISSILE_SPELL_ID]);

    // 1. Cast missile spell with trajectory metadata -> SMSG_SPELL_GO carries non-zero TravelTime,
    //    and creature takes ZERO damage immediately at launch!
    let mut req = request(player_guid, 20);
    req.spell_id = MISSILE_SPELL_ID;
    req.target_guid = creature_guid;
    req.target_data = SpellCastTargetsLikeCpp {
        dst_location: Some(SpellCastLocationLikeCpp {
            transport: ObjectGuid::EMPTY,
            position: Position::new(20.0, 0.0, 0.0, 0.0),
        }),
        ..Default::default()
    };
    req.metadata.request_has_trajectory_like_cpp = true;
    req.metadata.request_trajectory_speed_like_cpp = 40.0;
    req.metadata.request_trajectory_pitch_like_cpp = 0.0;
    assert!(crate::player_cast::request(&mut session, req));
    session.tick_pending_spell_cast_request_like_cpp().await;

    let launch_frames = drain_frames(&send_rx);
    let go_frames = find_opcode_frames(&launch_frames, ServerOpcodes::SpellGo);
    assert_eq!(go_frames.len(), 1);
    let (cast_flags, travel_time) = read_spell_go_trajectory_travel_time(go_frames[0]);
    assert_ne!(
        cast_flags & 0x0002_0000,
        0,
        "CAST_FLAG_ADJUST_MISSILE must be set when HasTraj()"
    );
    assert_eq!(
        travel_time, 500,
        "20 yd at 40 yd/s horizontal trajectory speed must publish 500ms TravelTime"
    );

    // Creature is still at full 500 HP while missile is in flight!
    let hp_before_impact = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_creature(creature_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(hp_before_impact, 500);

    let pending_count = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .subsystems()
        .spells
        .execution
        .delayed_impacts
        .len();
    assert_eq!(pending_count, 1);

    // 2. Arrive missile (`fire_at <= now`) -> tick delivers impact without duplicating SMSG_SPELL_GO!
    {
        let mut manager = canonical.lock().unwrap();
        let player = manager
            .find_map_mut(571, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        player
            .unit_mut()
            .subsystems_mut()
            .spells
            .execution
            .delayed_impacts[0]
            .fire_at = Instant::now() - Duration::from_millis(1);
    }
    tick_active_cast(&mut session).await;

    let impact_frames = drain_frames(&send_rx);
    assert!(
        !has_opcode(&impact_frames, ServerOpcodes::SpellGo),
        "delayed impact must never re-send SMSG_SPELL_GO"
    );
    let hp_after_impact = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_creature(creature_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert!(
        hp_after_impact < 500,
        "delayed missile impact must damage target upon arrival (hp={hp_after_impact})"
    );

    // 3. Target dies in-flight -> delayed impact is cleanly dropped on arrival (`Spell.cpp:2752`).
    let mut req2 = request(player_guid, 21);
    req2.spell_id = MISSILE_SPELL_ID;
    req2.target_guid = creature_guid;
    assert!(crate::player_cast::request(&mut session, req2));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let _ = drain_frames(&send_rx);
    {
        let mut manager = canonical.lock().unwrap();
        let map = manager.find_map_mut(571, 0).unwrap().map_mut();
        let creature = map.get_typed_creature_mut(creature_guid).unwrap();
        creature.unit_mut().set_health(0);
        creature
            .unit_mut()
            .set_death_state(wow_constants::DeathState::Dead);
        let player = map.get_typed_player_mut(player_guid).unwrap();
        player
            .unit_mut()
            .subsystems_mut()
            .spells
            .execution
            .delayed_impacts[0]
            .fire_at = Instant::now() - Duration::from_millis(1);
    }
    tick_active_cast(&mut session).await;
    let dead_impact_frames = drain_frames(&send_rx);
    assert!(!has_opcode(
        &dead_impact_frames,
        ServerOpcodes::SpellNonMeleeDamageLog
    ));
}

#[tokio::test]
async fn persistent_area_aura_dynamic_object_tracks_entry_exit_and_tears_down() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 35_004);
    let creature_a = test_creature_guid(35_401);
    let creature_b = test_creature_guid(35_402);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::new(0.0, 0.0, 0.0, 0.0),
    );
    // creature_a starts inside the 8yd area at (10, 0); creature_b starts outside at (30, 0).
    spawn_creature(
        &canonical,
        creature_a,
        Position::new(12.0, 0.0, 0.0, 0.0),
        500,
    );
    spawn_creature(
        &canonical,
        creature_b,
        Position::new(30.0, 0.0, 0.0, 0.0),
        500,
    );
    configure_cast_visuals(&mut session);

    let mut store = SpellStore::new();
    let mut area_spell = spell_with_id(AREA_SPELL_ID, 0);
    area_spell.effects = vec![wow_data::SpellEffectInfo {
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA,
        effect_radius_index_1: 5,
        ..Default::default()
    }];
    store.insert(AREA_SPELL_ID, area_spell);
    store.insert_spell_duration_index_like_cpp(AREA_SPELL_ID, 0, 30);
    session.set_spell_store(Arc::new(store));
    session.set_spell_duration_store(Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: 30,
            duration: 6_000,
            duration_per_level: 0,
            max_duration: 6_000,
        },
    ])));
    session.set_spell_radius_store(Arc::new(SpellRadiusStore::from_entries([
        SpellRadiusEntry {
            id: 5,
            radius: 8.0,
            radius_per_level: 0.0,
            radius_min: 8.0,
            radius_max: 8.0,
        },
    ])));
    set_known_spells(&mut session, vec![AREA_SPELL_ID]);

    // 1. Cast ground-AOE at (10, 0, 0) -> spawns DynamicObjectType::AreaSpell on Map.
    let mut req = request(player_guid, 30);
    req.spell_id = AREA_SPELL_ID;
    req.target_guid = ObjectGuid::EMPTY;
    req.target_data = SpellCastTargetsLikeCpp {
        dst_location: Some(SpellCastLocationLikeCpp {
            transport: ObjectGuid::EMPTY,
            position: Position::new(10.0, 0.0, 0.0, 0.0),
        }),
        ..Default::default()
    };
    assert!(crate::player_cast::request(&mut session, req));
    session.tick_pending_spell_cast_request_like_cpp().await;
    let _ = drain_frames(&send_rx);

    let (dyn_guid, initial_targets) = {
        let manager = canonical.lock().unwrap();
        let map = manager.find_map(571, 0).unwrap().map();
        let player = map.get_typed_player(player_guid).unwrap();
        let area = &player
            .unit()
            .subsystems()
            .spells
            .execution
            .active_area_spells[0];
        let dyn_obj = map
            .get_typed_dynamic_object(area.dynamic_object_guid)
            .expect("AreaSpell DynamicObject must exist on canonical Map");
        assert_eq!(
            dyn_obj.data().dynamic_object_type,
            DynamicObjectType::AreaSpell as u8
        );
        assert_eq!(dyn_obj.data().spell_id, AREA_SPELL_ID);
        assert!((dyn_obj.data().radius - 8.0).abs() < 0.01);
        (area.dynamic_object_guid, area.inside_targets.clone())
    };
    assert!(initial_targets.contains(&creature_a));
    assert!(!initial_targets.contains(&creature_b));

    // 2. Relocate creature_a out of radius (35, 0) and creature_b into radius (11, 0), then tick!
    {
        let mut manager = canonical.lock().unwrap();
        let map = manager.find_map_mut(571, 0).unwrap().map_mut();
        map.get_typed_creature_mut(creature_a)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(35.0, 0.0, 0.0, 0.0));
        map.get_typed_creature_mut(creature_b)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(11.0, 0.0, 0.0, 0.0));
    }
    tick_active_cast(&mut session).await;

    let updated_targets = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .subsystems()
        .spells
        .execution
        .active_area_spells[0]
        .inside_targets
        .clone();
    assert!(
        !updated_targets.contains(&creature_a),
        "creature_a exited radius"
    );
    assert!(
        updated_targets.contains(&creature_b),
        "creature_b entered radius"
    );

    // 3. Death / transfer teardown removes DynamicObject from Map and clears active area spells!
    teardown_player_spells_on_death_or_transfer_like_cpp(&mut session);
    let manager = canonical.lock().unwrap();
    let map = manager.find_map(571, 0).unwrap().map();
    assert!(
        map.get_typed_dynamic_object(dyn_guid).is_none(),
        "DynamicObject must be removed from map on teardown"
    );
    assert!(
        map.get_typed_player(player_guid)
            .unwrap()
            .unit()
            .subsystems()
            .spells
            .execution
            .active_area_spells
            .is_empty()
    );
}
