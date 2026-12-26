// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Issue #32 `[M3.3] Complete aura lifecycle, periodic effects and gameplay modifiers`:
//! - Periodic aura ticks (`AuraEffect::Update` / `PeriodicTick`):
//!   `SPELL_AURA_PERIODIC_DAMAGE`, `SPELL_AURA_PERIODIC_DAMAGE_PERCENT`,
//!   `SPELL_AURA_PERIODIC_HEAL`, `SPELL_AURA_PERIODIC_ENERGIZE`,
//!   `SPELL_AURA_PERIODIC_LEECH`, and `SPELL_AURA_PERIODIC_TRIGGER_SPELL`
//!   emitting `SMSG_SPELL_PERIODIC_AURA_LOG` on players and creatures, preserving
//!   lag remainder and honoring `total_ticks`.
//! - Unit CC state handlers (`MOD_STUN`, `MOD_ROOT`, `MOD_FEAR`, `MOD_CONFUSE`,
//!   `MOD_SILENCE`, `MOD_PACIFY`) synchronizing `UnitFlags` + `MovementFlag::ROOT`
//!   across apply, overlap, remove, cast interruption, and death cleanup.
//! - `SPELL_EFFECT_DISPEL` (`DispelType`, `DISPEL_ALL_MASK`, count limit,
//!   `SMSG_SPELL_DISPELL_LOG`, and CC flag resync on both player and creature).

use super::*;
use crate::handlers::test_support::session_helpers::creature_spawn_catalogs;
use std::time::Instant;
use wow_constants::{PowerType, UnitFlags, movement::MovementFlag};
use wow_data::spell::{attributes, aura_types, dispel_types, spell_effect_types};
use wow_data::spell_db2::{SpellDurationEntry, SpellDurationStore};
use wow_entities::Creature;
use wow_world_spell::{
    clear_non_death_persistent_player_auras_on_death_like_cpp, insert_player_visible_aura_like_cpp,
    sync_player_cc_unit_flags_like_cpp, tick_periodic_auras_like_cpp,
};

const DOT_SPELL_ID: i32 = 32_101;
const HOT_SPELL_ID: i32 = 32_102;
const ENERGIZE_AURA_SPELL_ID: i32 = 32_103;
const LEECH_SPELL_ID: i32 = 32_104;
const TRIGGER_AURA_SPELL_ID: i32 = 32_105;
const TRIGGERED_HEAL_SPELL_ID: i32 = 32_106;
const PCT_DOT_SPELL_ID: i32 = 32_107;
const STUN_AURA_1_ID: i32 = 32_201;
const STUN_AURA_2_ID: i32 = 32_202;
const ROOT_AURA_ID: i32 = 32_203;
const SILENCE_AURA_ID: i32 = 32_204;
const POISON_AURA_ID: i32 = 32_205;
const CURSE_AURA_ID: i32 = 32_206;
const DISPEL_MAGIC_SPELL_ID: i32 = 32_301;
const DISPEL_ALL_SPELL_ID: i32 = 32_302;
const CAST_TIMED_SPELL_ID: i32 = 32_303;

fn drain_frames(send_rx: &flume::Receiver<Vec<u8>>) -> Vec<Vec<u8>> {
    std::iter::from_fn(|| send_rx.try_recv().ok()).collect()
}

fn find_opcode_frames(frames: &[Vec<u8>], opcode: ServerOpcodes) -> Vec<&[u8]> {
    frames
        .iter()
        .filter(|f| f.len() >= 2 && u16::from_le_bytes([f[0], f[1]]) == opcode as u16)
        .map(Vec::as_slice)
        .collect()
}

fn read_periodic_log_first_effect(bytes: &[u8]) -> (ObjectGuid, i32, i32, i32, i32) {
    let mut pkt = wow_packet::WorldPacket::from_bytes(bytes);
    assert_eq!(
        pkt.read_uint16().expect("opcode"),
        ServerOpcodes::SpellPeriodicAuraLog as u16
    );
    let target = pkt.read_packed_guid().expect("target");
    let _caster = pkt.read_packed_guid().expect("caster");
    let spell_id = pkt.read_int32().expect("spell_id");
    let count = pkt.read_uint32().expect("count");
    assert!(count >= 1);
    let _log_bit = pkt.read_bit().expect("log_bit");
    pkt.reset_bits();
    let effect = pkt.read_int32().expect("effect");
    let amount = pkt.read_int32().expect("amount");
    let _orig = pkt.read_int32().expect("orig");
    let over = pkt.read_int32().expect("over");
    (target, spell_id, effect, amount, over)
}

fn read_dispell_log_spell_ids(bytes: &[u8]) -> (ObjectGuid, i32, Vec<i32>) {
    let mut pkt = wow_packet::WorldPacket::from_bytes(bytes);
    assert_eq!(
        pkt.read_uint16().expect("opcode"),
        ServerOpcodes::SpellDispellLog as u16
    );
    let _is_steal = pkt.read_bit().expect("is_steal");
    let _is_break = pkt.read_bit().expect("is_break");
    pkt.reset_bits();
    let target = pkt.read_packed_guid().expect("target");
    let _caster = pkt.read_packed_guid().expect("caster");
    let by_spell = pkt.read_int32().expect("by_spell");
    let count = pkt.read_uint32().expect("count");
    let mut ids = Vec::new();
    for _ in 0..count {
        let id = pkt.read_int32().expect("dispelled_spell_id");
        let _harmful = pkt.read_bit().expect("harmful");
        let has_rolled = pkt.read_bit().expect("has_rolled");
        let has_needed = pkt.read_bit().expect("has_needed");
        pkt.reset_bits();
        if has_rolled {
            let _ = pkt.read_int32().expect("rolled");
        }
        if has_needed {
            let _ = pkt.read_int32().expect("needed");
        }
        ids.push(id);
    }
    (target, by_spell, ids)
}

fn make_spell(spell_id: i32, effects: Vec<wow_data::SpellEffectInfo>) -> SpellInfo {
    let mut spell = minimal_spell();
    spell.spell_id = spell_id;
    spell.effects = effects;
    spell
}

fn visible_aura(
    spell_id: i32,
    caster_guid: ObjectGuid,
    slot: u8,
    duration_ms: i32,
) -> wow_entities::AuraApplicationLikeCpp {
    wow_entities::AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid,
        slot,
        duration_total: duration_ms,
        duration_remaining: duration_ms,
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
    }
}

fn configure_visuals(session: &mut WorldSession) {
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
    creature
        .unit_mut()
        .set_death_state(wow_constants::DeathState::Alive);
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

async fn run_periodic_tick(session: &mut WorldSession, diff_ms: u32) {
    let generators = s12::id_gens(&session);
    let creature_spawns = creature_spawn_catalogs(&session);
    tick_periodic_auras_like_cpp(session, diff_ms, generators.item.as_ref(), &creature_spawns)
        .await;
}

#[tokio::test]
async fn periodic_dot_hot_energize_leech_pct_and_trigger_spell_ticks() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 32_001);
    let creature_guid = test_creature_guid(32_101);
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
    configure_visuals(&mut session);

    // Initialize player health (130 / 200) and mana (50 / 200).
    {
        let mut manager = canonical.lock().unwrap();
        let player = manager
            .find_map_mut(571, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        player.unit_mut().set_max_health(200);
        player.unit_mut().set_health(130);
        player.unit_mut().set_max_power(PowerType::Mana, 200);
        player.unit_mut().set_power(PowerType::Mana, 50);
    }

    let mut store = crate::selected_spell_fixtures::canonical_spell_store([
        (DOT_SPELL_ID as u32, 0),
        (HOT_SPELL_ID as u32, 0),
        (ENERGIZE_AURA_SPELL_ID as u32, 0),
        (LEECH_SPELL_ID as u32, 0),
        (TRIGGER_AURA_SPELL_ID as u32, 0),
        (TRIGGERED_HEAL_SPELL_ID as u32, 0),
        (PCT_DOT_SPELL_ID as u32, 0),
    ]);
    store.insert(
        DOT_SPELL_ID,
        make_spell(
            DOT_SPELL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_PERIODIC_DAMAGE,
                effect_base_points: 40,
                ..Default::default()
            }],
        ),
    );
    store.insert_spell_effect_aura_period_like_cpp(DOT_SPELL_ID, 0, 0, 3_000);
    store.insert_spell_duration_index_like_cpp(DOT_SPELL_ID, 0, 1);

    // Player HoT: 50 heal / 2000ms over 6000ms
    store.insert(
        HOT_SPELL_ID,
        make_spell(
            HOT_SPELL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_PERIODIC_HEAL,
                effect_base_points: 50,
                ..Default::default()
            }],
        ),
    );
    store.insert_spell_effect_aura_period_like_cpp(HOT_SPELL_ID, 0, 0, 2_000);

    // Player Periodic Energize: +35 Mana / 1000ms
    store.insert(
        ENERGIZE_AURA_SPELL_ID,
        make_spell(
            ENERGIZE_AURA_SPELL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_PERIODIC_ENERGIZE,
                effect_base_points: 35,
                effect_misc_value_1: PowerType::Mana as i32,
                ..Default::default()
            }],
        ),
    );
    store.insert_spell_effect_aura_period_like_cpp(ENERGIZE_AURA_SPELL_ID, 0, 0, 1_000);

    // Creature Periodic Leech: 30 dmg / 1000ms, heals player for 30
    store.insert(
        LEECH_SPELL_ID,
        make_spell(
            LEECH_SPELL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_PERIODIC_LEECH,
                effect_base_points: 30,
                effect_amplitude: 1.0,
                ..Default::default()
            }],
        ),
    );
    store.insert_spell_effect_aura_period_like_cpp(LEECH_SPELL_ID, 0, 0, 1_000);
    store.insert_spell_duration_index_like_cpp(LEECH_SPELL_ID, 0, 2);

    // Triggered Heal Spell & Periodic Trigger Spell Aura
    store.insert(
        TRIGGERED_HEAL_SPELL_ID,
        make_spell(
            TRIGGERED_HEAL_SPELL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_HEAL,
                effect_base_points: 15,
                ..Default::default()
            }],
        ),
    );
    store.insert(
        TRIGGER_AURA_SPELL_ID,
        make_spell(
            TRIGGER_AURA_SPELL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL,
                effect_trigger_spell: TRIGGERED_HEAL_SPELL_ID,
                ..Default::default()
            }],
        ),
    );
    store.insert_spell_effect_aura_period_like_cpp(TRIGGER_AURA_SPELL_ID, 0, 0, 1_000);

    // Player Periodic Damage %: 10% of 200 max HP = 20 dmg / 1000ms
    store.insert(
        PCT_DOT_SPELL_ID,
        make_spell(
            PCT_DOT_SPELL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT,
                effect_base_points: 10,
                ..Default::default()
            }],
        ),
    );
    store.insert_spell_effect_aura_period_like_cpp(PCT_DOT_SPELL_ID, 0, 0, 1_000);

    session.set_spell_store(Arc::new(store));
    session.set_spell_duration_store(Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: 1,
            duration: 9_000,
            duration_per_level: 0,
            max_duration: 9_000,
        },
        SpellDurationEntry {
            id: 2,
            duration: 3_000,
            duration_per_level: 0,
            max_duration: 3_000,
        },
    ])));
    set_known_spells(&mut session, vec![DOT_SPELL_ID, LEECH_SPELL_ID]);

    // 1. Cast DoT on creature (9s / 3s = 3 total ticks).
    let mut dot_req = request(player_guid, 1);
    dot_req.spell_id = DOT_SPELL_ID;
    dot_req.target_guid = creature_guid;
    assert!(crate::player_cast::request(&mut session, dot_req));
    s14::tick_cast(&mut session).await;
    let _ = drain_frames(&send_rx);

    let creature_hp = || {
        canonical
            .lock()
            .unwrap()
            .find_map(571, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .unit()
            .data()
            .health
    };
    assert_eq!(creature_hp(), 500);

    // Advance 1500ms -> 0 ticks
    run_periodic_tick(&mut session, 1_500).await;
    assert_eq!(creature_hp(), 500);

    // Advance 2000ms (total 3500ms) -> 1 tick (40 dmg, 500ms remainder preserved)
    run_periodic_tick(&mut session, 2_000).await;
    assert_eq!(creature_hp(), 460);
    let frames1 = drain_frames(&send_rx);
    let logs1 = find_opcode_frames(&frames1, ServerOpcodes::SpellPeriodicAuraLog);
    assert_eq!(logs1.len(), 1);
    assert_eq!(
        read_periodic_log_first_effect(logs1[0]),
        (
            creature_guid,
            DOT_SPELL_ID,
            aura_types::SPELL_AURA_PERIODIC_DAMAGE,
            40,
            0
        )
    );

    // Advance 6000ms (500 + 6000 = 6500ms) -> ticks 2 & 3 (80 more dmg -> 380 HP)
    run_periodic_tick(&mut session, 6_000).await;
    assert_eq!(creature_hp(), 380);
    let _ = drain_frames(&send_rx);

    // Advance another 3000ms -> capped at total_ticks = 3, no 4th tick!
    run_periodic_tick(&mut session, 3_000).await;
    assert_eq!(creature_hp(), 380);

    // 2. Player HoT (130 -> 180 -> 200 with 30 overheal) + Periodic Energize (+35 mana/s).
    insert_player_visible_aura_like_cpp(
        &mut session,
        visible_aura(HOT_SPELL_ID, player_guid, 0, 6_000),
    );
    insert_player_visible_aura_like_cpp(
        &mut session,
        visible_aura(ENERGIZE_AURA_SPELL_ID, player_guid, 1, 4_000),
    );
    let _ = drain_frames(&send_rx);

    run_periodic_tick(&mut session, 2_000).await;
    let (hp1, mana1) = {
        let manager = canonical.lock().unwrap();
        let p = manager
            .find_map(571, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        (p.unit().data().health, p.unit().data().power[0])
    };
    assert_eq!(hp1, 180);
    assert_eq!(mana1, 120); // 50 + 2 * 35
    let _ = drain_frames(&send_rx);

    run_periodic_tick(&mut session, 2_000).await;
    let frames_hot2 = drain_frames(&send_rx);
    let periodic_logs = find_opcode_frames(&frames_hot2, ServerOpcodes::SpellPeriodicAuraLog);
    let hot_entry = periodic_logs
        .iter()
        .map(|f| read_periodic_log_first_effect(f))
        .find(|(_, id, _, _, _)| *id == HOT_SPELL_ID)
        .expect("HoT tick must emit SMSG_SPELL_PERIODIC_AURA_LOG");
    assert_eq!(hot_entry.3, 50); // amount
    assert_eq!(hot_entry.4, 30); // overheal (180 + 50 vs 200 max)

    // 3. Player Periodic Damage % (10% of 200 = 20 dmg -> 180 HP) & Periodic Trigger Spell (+15 heal -> 195 HP).
    remove_aura(&mut session, 0).expect("remove aura 0");
    remove_aura(&mut session, 1).expect("remove aura 1");
    insert_player_visible_aura_like_cpp(
        &mut session,
        visible_aura(PCT_DOT_SPELL_ID, creature_guid, 2, 3_000),
    );
    run_periodic_tick(&mut session, 1_000).await;
    let hp_after_pct = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(hp_after_pct, 180);
    remove_aura(&mut session, 2).expect("remove aura 2");

    insert_player_visible_aura_like_cpp(
        &mut session,
        visible_aura(TRIGGER_AURA_SPELL_ID, player_guid, 3, 3_000),
    );
    let _ = drain_frames(&send_rx);
    run_periodic_tick(&mut session, 1_000).await;
    let hp_after_trigger = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(hp_after_trigger, 195);
    remove_aura(&mut session, 3).expect("remove aura 3");

    // 4. Creature Periodic Leech: damages creature by 30 (380 -> 350) & heals player (150 -> 180)!
    {
        let mut manager = canonical.lock().unwrap();
        manager
            .find_map_mut(571, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap()
            .unit_mut()
            .set_health(150);
    }
    let mut leech_req = request(player_guid, 2);
    leech_req.spell_id = LEECH_SPELL_ID;
    leech_req.target_guid = creature_guid;
    assert!(crate::player_cast::request(&mut session, leech_req));
    s14::tick_cast(&mut session).await;
    let _ = drain_frames(&send_rx);
    run_periodic_tick(&mut session, 1_000).await;
    assert_eq!(creature_hp(), 350);
    let hp_after_leech = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(hp_after_leech, 180);
}

#[tokio::test]
async fn crowd_control_auras_sync_unit_flags_root_cast_interrupt_overlap_and_death() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 32_002);
    let creature_guid = test_creature_guid(32_201);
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
    configure_visuals(&mut session);

    let mut store = crate::selected_spell_fixtures::canonical_spell_store([
        (STUN_AURA_1_ID as u32, 0),
        (STUN_AURA_2_ID as u32, 0),
        (ROOT_AURA_ID as u32, 0),
        (SILENCE_AURA_ID as u32, 0),
        (CAST_TIMED_SPELL_ID as u32, 0),
        (8_326, 0),
    ]);
    store.insert(
        STUN_AURA_1_ID,
        make_spell(
            STUN_AURA_1_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_MOD_STUN,
                ..Default::default()
            }],
        ),
    );
    store.insert(
        STUN_AURA_2_ID,
        make_spell(
            STUN_AURA_2_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_MOD_STUN,
                ..Default::default()
            }],
        ),
    );
    store.insert(
        ROOT_AURA_ID,
        make_spell(
            ROOT_AURA_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_MOD_ROOT,
                ..Default::default()
            }],
        ),
    );
    store.insert(
        SILENCE_AURA_ID,
        make_spell(
            SILENCE_AURA_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_MOD_SILENCE,
                ..Default::default()
            }],
        ),
    );
    let mut timed_cast = make_spell(CAST_TIMED_SPELL_ID, vec![]);
    timed_cast.cast_time_ms = 2_000;
    store.insert(CAST_TIMED_SPELL_ID, timed_cast);
    // Ghost aura (8326) with ALLOW_CAST_WHILE_DEAD should survive death cleanup.
    let mut ghost_spell = make_spell(8_326, vec![]);
    ghost_spell.spell_id = 8_326;
    store.insert(8_326, ghost_spell);
    let mut ghost_attrs = [0u32; 15];
    ghost_attrs[0] = attributes::SPELL_ATTR0_ALLOW_CAST_WHILE_DEAD;
    store.insert_spell_misc_attributes_like_cpp(8_326, ghost_attrs);

    session.set_spell_store(Arc::new(store));
    set_known_spells(
        &mut session,
        vec![STUN_AURA_1_ID, ROOT_AURA_ID, CAST_TIMED_SPELL_ID],
    );

    // 1. Cast Stun + Root on creature -> sets STUNNED and MovementFlag::ROOT on creature.
    let mut stun_c = request(player_guid, 10);
    stun_c.spell_id = STUN_AURA_1_ID;
    stun_c.target_guid = creature_guid;
    assert!(crate::player_cast::request(&mut session, stun_c));
    s14::tick_cast(&mut session).await;

    let mut root_c = request(player_guid, 11);
    root_c.spell_id = ROOT_AURA_ID;
    root_c.target_guid = creature_guid;
    assert!(crate::player_cast::request(&mut session, root_c));
    s14::tick_cast(&mut session).await;

    {
        let manager = canonical.lock().unwrap();
        let c = manager
            .find_map(571, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap();
        assert!(c.unit().unit_flags_like_cpp().contains(UnitFlags::STUNNED));
        assert!(
            c.unit()
                .movement_flags_like_cpp()
                .contains(MovementFlag::ROOT)
        );
    }

    // 2. Start a timed cast on player, then apply Stun #1 + Stun #2 -> interrupts cast & keeps STUNNED until BOTH removed!
    let mut cast_req = request(player_guid, 12);
    cast_req.spell_id = CAST_TIMED_SPELL_ID;
    assert!(crate::player_cast::request(&mut session, cast_req));
    s14::tick_cast(&mut session).await;
    let _ = drain_frames(&send_rx);

    insert_player_visible_aura_like_cpp(
        &mut session,
        visible_aura(STUN_AURA_1_ID, creature_guid, 0, 5_000),
    );
    insert_player_visible_aura_like_cpp(
        &mut session,
        visible_aura(STUN_AURA_2_ID, creature_guid, 1, 5_000),
    );
    sync_player_cc_unit_flags_like_cpp(&mut session);

    let frames = drain_frames(&send_rx);
    assert!(
        !find_opcode_frames(&frames, ServerOpcodes::CastFailed).is_empty(),
        "applying Stun must interrupt active timed cast"
    );

    let player_flags = || {
        let manager = canonical.lock().unwrap();
        let p = manager
            .find_map(571, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        (
            p.unit().unit_flags_like_cpp(),
            p.unit().movement_flags_like_cpp(),
        )
    };
    assert!(player_flags().0.contains(UnitFlags::STUNNED));

    // Removing Stun #1 leaves Stun #2 active -> STILL stunned!
    remove_aura(&mut session, 0).expect("remove stun 1");
    sync_player_cc_unit_flags_like_cpp(&mut session);
    assert!(player_flags().0.contains(UnitFlags::STUNNED));

    // Removing Stun #2 clears STUNNED!
    remove_aura(&mut session, 1).expect("remove stun 2");
    sync_player_cc_unit_flags_like_cpp(&mut session);
    assert!(!player_flags().0.contains(UnitFlags::STUNNED));

    // 3. Death cleanup clears Silence/Root auras & flags while keeping Ghost (8326)!
    insert_player_visible_aura_like_cpp(
        &mut session,
        visible_aura(SILENCE_AURA_ID, creature_guid, 2, 5_000),
    );
    insert_player_visible_aura_like_cpp(
        &mut session,
        visible_aura(ROOT_AURA_ID, creature_guid, 3, 5_000),
    );
    insert_player_visible_aura_like_cpp(&mut session, visible_aura(8_326, player_guid, 4, -1));
    sync_player_cc_unit_flags_like_cpp(&mut session);
    assert!(player_flags().0.contains(UnitFlags::SILENCED));
    assert!(player_flags().1.contains(MovementFlag::ROOT));

    clear_non_death_persistent_player_auras_on_death_like_cpp(&mut session);
    assert!(!player_flags().0.contains(UnitFlags::SILENCED));
    assert!(!player_flags().1.contains(MovementFlag::ROOT));
    let remaining_spells: Vec<i32> = canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
        .map(|a| a.spell_id)
        .collect();
    assert_eq!(remaining_spells, vec![8_326]);
}

#[tokio::test]
async fn dispel_effect_filters_by_dispel_type_all_mask_limit_and_resyncs_cc() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 32_003);
    let creature_guid = test_creature_guid(32_301);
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
    configure_visuals(&mut session);

    let mut store = crate::selected_spell_fixtures::canonical_spell_store([
        (STUN_AURA_1_ID as u32, 0),
        (POISON_AURA_ID as u32, 0),
        (CURSE_AURA_ID as u32, 0),
        (DISPEL_MAGIC_SPELL_ID as u32, 0),
        (DISPEL_ALL_SPELL_ID as u32, 0),
    ]);
    // Magic stun aura
    store.insert(
        STUN_AURA_1_ID,
        make_spell(
            STUN_AURA_1_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_MOD_STUN,
                ..Default::default()
            }],
        ),
    );
    store.insert_spell_dispel_type_like_cpp(STUN_AURA_1_ID, 0, dispel_types::DISPEL_MAGIC as i8);

    // Poison & Curse auras (negative debuffs so friendly self-dispel removes them per C++).
    store.insert(
        POISON_AURA_ID,
        make_spell(
            POISON_AURA_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_PERIODIC_DAMAGE,
                ..Default::default()
            }],
        ),
    );
    store.insert_spell_dispel_type_like_cpp(POISON_AURA_ID, 0, dispel_types::DISPEL_POISON as i8);
    store.insert(
        CURSE_AURA_ID,
        make_spell(
            CURSE_AURA_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_PERIODIC_DAMAGE,
                ..Default::default()
            }],
        ),
    );
    store.insert_spell_dispel_type_like_cpp(CURSE_AURA_ID, 0, dispel_types::DISPEL_CURSE as i8);

    // Dispel Magic (count = 1, misc_value_1 = DISPEL_MAGIC)
    store.insert(
        DISPEL_MAGIC_SPELL_ID,
        make_spell(
            DISPEL_MAGIC_SPELL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_DISPEL,
                effect_base_points: 1,
                effect_misc_value_1: dispel_types::DISPEL_MAGIC as i32,
                ..Default::default()
            }],
        ),
    );
    // Dispel All (count = 1, misc_value_1 = DISPEL_ALL)
    store.insert(
        DISPEL_ALL_SPELL_ID,
        make_spell(
            DISPEL_ALL_SPELL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_DISPEL,
                effect_base_points: 1,
                effect_misc_value_1: dispel_types::DISPEL_ALL as i32,
                ..Default::default()
            }],
        ),
    );
    // Allow casting Dispel Magic while stunned in this test fixture so self-dispel exercises the full cast route.
    let mut allow_stun_attrs = [0u32; 15];
    allow_stun_attrs[5] = attributes::SPELL_ATTR5_ALLOW_WHILE_STUNNED;
    store.insert_spell_misc_attributes_like_cpp(DISPEL_MAGIC_SPELL_ID, allow_stun_attrs);

    session.set_spell_store(Arc::new(store));
    set_known_spells(
        &mut session,
        vec![STUN_AURA_1_ID, DISPEL_MAGIC_SPELL_ID, DISPEL_ALL_SPELL_ID],
    );

    // 1. Apply Magic Stun (slot 0), Poison (slot 1), Curse (slot 2) on player.
    insert_player_visible_aura_like_cpp(
        &mut session,
        visible_aura(STUN_AURA_1_ID, creature_guid, 0, 10_000),
    );
    insert_player_visible_aura_like_cpp(
        &mut session,
        visible_aura(POISON_AURA_ID, creature_guid, 1, 10_000),
    );
    insert_player_visible_aura_like_cpp(
        &mut session,
        visible_aura(CURSE_AURA_ID, creature_guid, 2, 10_000),
    );
    sync_player_cc_unit_flags_like_cpp(&mut session);
    let _ = drain_frames(&send_rx);

    // Cast Dispel Magic on self -> removes ONLY Magic Stun, clears STUNNED, emits SMSG_SPELL_DISPELL_LOG!
    let mut dispel_req = request(player_guid, 20);
    dispel_req.spell_id = DISPEL_MAGIC_SPELL_ID;
    dispel_req.target_guid = player_guid;
    assert!(crate::player_cast::request(&mut session, dispel_req));
    s14::tick_cast(&mut session).await;

    let frames1 = drain_frames(&send_rx);
    let logs1 = find_opcode_frames(&frames1, ServerOpcodes::SpellDispellLog);
    assert_eq!(logs1.len(), 1);
    let (target, by_spell, ids) = read_dispell_log_spell_ids(logs1[0]);
    assert_eq!(target, player_guid);
    assert_eq!(by_spell, DISPEL_MAGIC_SPELL_ID);
    assert_eq!(ids, vec![STUN_AURA_1_ID]);

    {
        let manager = canonical.lock().unwrap();
        let p = manager
            .find_map(571, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        assert!(!p.unit().unit_flags_like_cpp().contains(UnitFlags::STUNNED));
        let remaining: Vec<i32> = p
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .map(|a| a.spell_id)
            .collect();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.contains(&POISON_AURA_ID));
        assert!(remaining.contains(&CURSE_AURA_ID));
    }

    // 2. Cast Dispel All (count = 1) -> removes ONLY 1 of Poison/Curse (count limit enforced!).
    let mut dispel_all_req = request(player_guid, 21);
    dispel_all_req.spell_id = DISPEL_ALL_SPELL_ID;
    dispel_all_req.target_guid = player_guid;
    assert!(crate::player_cast::request(&mut session, dispel_all_req));
    s14::tick_cast(&mut session).await;
    let frames2 = drain_frames(&send_rx);
    let logs2 = find_opcode_frames(&frames2, ServerOpcodes::SpellDispellLog);
    assert_eq!(logs2.len(), 1);
    assert_eq!(read_dispell_log_spell_ids(logs2[0]).2.len(), 1);

    // 3. Apply Magic Stun on creature, then Dispel Magic on creature -> removes aura & clears STUNNED!
    let mut stun_c = request(player_guid, 22);
    stun_c.spell_id = STUN_AURA_1_ID;
    stun_c.target_guid = creature_guid;
    assert!(crate::player_cast::request(&mut session, stun_c));
    s14::tick_cast(&mut session).await;
    let _ = drain_frames(&send_rx);
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(571, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .unit()
            .unit_flags_like_cpp()
            .contains(UnitFlags::STUNNED)
    );

    // Make the creature friendly to the caster so friendly Dispel Magic removes its negative stun
    // (C++ `Unit::GetDispellableAuraList` strips negative auras on friendly targets, positive buffs on hostiles).
    {
        let mut manager = canonical.lock().unwrap();
        let map = manager.find_map_mut(571, 0).unwrap().map_mut();
        map.get_typed_player_mut(player_guid)
            .unwrap()
            .unit_mut()
            .set_faction(35);
        map.get_typed_creature_mut(creature_guid)
            .unwrap()
            .unit_mut()
            .set_faction(35);
    }

    let mut dispel_c = request(player_guid, 23);
    dispel_c.spell_id = DISPEL_MAGIC_SPELL_ID;
    dispel_c.target_guid = creature_guid;
    assert!(crate::player_cast::request(&mut session, dispel_c));
    s14::tick_cast(&mut session).await;
    let c_frames = drain_frames(&send_rx);
    let c_logs = find_opcode_frames(&c_frames, ServerOpcodes::SpellDispellLog);
    assert_eq!(c_logs.len(), 1);
    assert_eq!(
        read_dispell_log_spell_ids(c_logs[0]),
        (creature_guid, DISPEL_MAGIC_SPELL_ID, vec![STUN_AURA_1_ID])
    );
    assert!(
        !canonical
            .lock()
            .unwrap()
            .find_map(571, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .unit()
            .unit_flags_like_cpp()
            .contains(UnitFlags::STUNNED)
    );
}
