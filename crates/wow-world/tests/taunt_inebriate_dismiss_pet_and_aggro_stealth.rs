// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.168 integration tests:
//! 1. Paladin `Hand of Reckoning` (`62124`) -> triggered `67485` on non-player,
//!    non-totem targets not targeting the caster, including threatless targets
//!    (`SpellEffects.cpp:2709-2719`).
//! 2. `Spell::EffectInebriate` `Drunken Vomit` (`67468`) 25% roll when already
//!    at 100 inebriation and clamped delta keeps 100 (`SpellEffects.cpp:3474-3481`).
//! 3. `Spell::EffectDismissPet` unified with canonical live `Pet` despawn on `Map`,
//!    `ExecuteLogEffectUnsummonObject`, `ClearPetSpells`, and out-of-range
//!    `UpdateObject` (`SpellEffects.cpp:3527-3539`).
//! 4. `CreatureAggro` live stealth/invisibility detection via `creature_addon`
//!    auras (`16`/`17`/`18`/`19`/`154`/`228`) and the `Object.cpp:1735-1737`
//!    creature stealth-alert aggro-distance cap.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, ServerOpcodes, UnitFlags};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::{SpellEffectInfo, SpellInfo, SpellMiscEntry, SpellMiscStore, SpellStore};
use wow_entities::{
    Creature, CreatureAddonAuraApplicationLikeCpp, CreatureAddonAuraEffectLikeCpp,
    CreatureAddonLifecycleRecordLikeCpp, MapObjectRecord, Pet, PetType, Player, SpellCastMetadata,
    Unit,
};
use wow_map::{MapKey, MapManager};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureAggroCandidateLikeCpp, WorldSession};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::canonical_creatures::all_canonical_creatures_selection_like_cpp;
use wow_world_creature::{
    AdmittedCanonicalCreatureStoreLikeCpp, run_creature_aggro_phase_on_store_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    SPELL_DRUNKEN_VOMIT_LIKE_CPP, SPELL_HAND_OF_RECKONING_DAMAGE_LIKE_CPP,
    SPELL_HAND_OF_RECKONING_LIKE_CPP,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    should_trigger_drunken_vomit_like_cpp, should_trigger_hand_of_reckoning_damage_like_cpp,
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

fn make_spell_info(
    spell_id: i32,
    effect_type: u32,
    effect_base_points: i32,
    effects: Vec<SpellEffectInfo>,
) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type,
        effect_base_points,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects,
    }
}

fn spawn_session_with_player(
    canonical: &Arc<Mutex<MapManager>>,
    registry: &Arc<PlayerRegistry>,
    player_low: i64,
    pos: Position,
) -> (WorldSession, ObjectGuid, flume::Receiver<Vec<u8>>) {
    let guid = ObjectGuid::create_player(1, player_low);
    let mut player = Player::new(Some(player_low as u64), false);
    player.unit_mut().world_mut().object_mut().create(guid);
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
                &format!("P2168_{player_low}"),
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
        format!("P2168_{player_low}"),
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
    (session, guid, srx)
}

fn spawn_creature(
    canonical: &Arc<Mutex<MapManager>>,
    entry: u32,
    low: i64,
    pos: Position,
    can_have_threat_list: bool,
) -> ObjectGuid {
    let guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, entry, low);
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(entry);
    creature.unit_mut().world_mut().set_map(0, 0).unwrap();
    creature.unit_mut().world_mut().relocate(pos);
    creature.unit_mut().set_level(80);
    creature.set_faction(14);
    creature.unit_mut().set_max_health(5_000);
    creature.unit_mut().set_health(5_000);
    creature.unit_mut().set_death_state(DeathState::Alive);
    creature
        .unit_mut()
        .subsystems_mut()
        .combat
        .owner_can_have_threat_list = can_have_threat_list;
    creature.unit_mut().world_mut().object_mut().add_to_world();
    let _ = canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap());
    guid
}

#[tokio::test]
async fn p2_168_hand_of_reckoning_triggers_67485_on_non_player_non_targeting_only() {
    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let pos = Position::new(10.0, 10.0, 0.0, 0.0);
    let (mut session, player_guid, srx) =
        spawn_session_with_player(&canonical, &registry, 68_101, pos);

    let other_player_guid = ObjectGuid::create_player(1, 68_199);
    let mob_guid = spawn_creature(
        &canonical,
        1_900,
        68_102,
        Position::new(13.0, 10.0, 0.0, 0.0),
        true,
    );
    let targeting_mob_guid = spawn_creature(
        &canonical,
        1_901,
        68_103,
        Position::new(14.0, 10.0, 0.0, 0.0),
        true,
    );
    let threatless_mob_guid = spawn_creature(
        &canonical,
        1_902,
        68_104,
        Position::new(15.0, 10.0, 0.0, 0.0),
        false,
    );
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        map.with_creature_mut_like_cpp(mob_guid, |c| {
            c.unit_mut().set_target(other_player_guid);
            c.unit_mut()
                .subsystems_mut()
                .combat
                .add_threat(other_player_guid, 100.0);
            c.unit_mut().subsystems_mut().combat.current_victim_guid = Some(other_player_guid);
        });
        map.with_creature_mut_like_cpp(targeting_mob_guid, |c| {
            c.unit_mut().set_target(player_guid);
            c.unit_mut().subsystems_mut().combat.current_victim_guid = Some(player_guid);
        });
    }

    let mut spell_store = SpellStore::new();
    spell_store.insert(
        SPELL_HAND_OF_RECKONING_LIKE_CPP,
        make_spell_info(
            SPELL_HAND_OF_RECKONING_LIKE_CPP,
            0,
            0,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_ATTACK_ME,
                ..Default::default()
            }],
        ),
    );
    spell_store.insert(
        SPELL_HAND_OF_RECKONING_DAMAGE_LIKE_CPP,
        make_spell_info(
            SPELL_HAND_OF_RECKONING_DAMAGE_LIKE_CPP,
            wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            500,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 500,
                ..Default::default()
            }],
        ),
    );
    let mut no_miss_attrs = [0u32; 15];
    no_miss_attrs[7] = wow_data::spell::attributes::SPELL_ATTR7_NO_ATTACK_MISS;
    spell_store.insert_spell_misc_attributes_like_cpp(
        SPELL_HAND_OF_RECKONING_DAMAGE_LIKE_CPP,
        no_miss_attrs,
    );
    session.set_spell_store(Arc::new(spell_store));
    session.set_spell_misc_store(Arc::new(SpellMiscStore::from_entries([
        SpellMiscEntry {
            id: 62_124,
            spell_id: SPELL_HAND_OF_RECKONING_LIKE_CPP as u32,
            school_mask: 0x02,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 67_485,
            spell_id: SPELL_HAND_OF_RECKONING_DAMAGE_LIKE_CPP as u32,
            school_mask: 0x02,
            ..Default::default()
        },
    ])));

    // Direct predicate checks matching C++ SpellEffects.cpp:2715-2719.
    assert!(should_trigger_hand_of_reckoning_damage_like_cpp(
        &session,
        SPELL_HAND_OF_RECKONING_LIKE_CPP,
        mob_guid,
    ));
    assert!(!should_trigger_hand_of_reckoning_damage_like_cpp(
        &session,
        SPELL_HAND_OF_RECKONING_LIKE_CPP,
        targeting_mob_guid,
    ));
    assert!(!should_trigger_hand_of_reckoning_damage_like_cpp(
        &session,
        SPELL_HAND_OF_RECKONING_LIKE_CPP,
        other_player_guid,
    ));
    assert!(
        should_trigger_hand_of_reckoning_damage_like_cpp(
            &session,
            SPELL_HAND_OF_RECKONING_LIKE_CPP,
            threatless_mob_guid,
        ),
        "Hand of Reckoning must still trigger 67485 on non-player targets without a threat list"
    );

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::create_world_object(
        HighGuid::Cast,
        0,
        1,
        0,
        0,
        SPELL_HAND_OF_RECKONING_LIKE_CPP as u32,
        1,
    );

    // 1. Cast on mob targeting someone else -> triggers 67485 damage AND taunts.
    let _ = drain_opcodes(&srx);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        SPELL_HAND_OF_RECKONING_LIKE_CPP,
        mob_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: mob_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("Hand of Reckoning on mob should execute");
    let mob_hp_after = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(mob_guid, |c| c.current_hp())
        .unwrap();
    assert!(
        mob_hp_after < 5_000,
        "Hand of Reckoning must damage non-targeting mob via triggered 67485 (hp={mob_hp_after})"
    );
    let ops = drain_opcodes(&srx);
    let spell_go_count = ops
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .count();
    assert!(
        spell_go_count >= 2,
        "expected SpellGo for both triggered 67485 and parent 62124, got {spell_go_count}"
    );

    // 2. Cast on mob ALREADY targeting caster -> does NOT trigger 67485.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        SPELL_HAND_OF_RECKONING_LIKE_CPP,
        targeting_mob_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: targeting_mob_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("Hand of Reckoning on already-targeting mob should execute cleanly");
    let targeting_hp_after = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(targeting_mob_guid, |c| c.current_hp())
        .unwrap();
    assert_eq!(
        targeting_hp_after, 5_000,
        "Hand of Reckoning must NOT trigger 67485 when target already targets the caster"
    );

    // 3. Cast on threatless non-player mob -> STILL triggers 67485 before CanHaveThreatList gate!
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        SPELL_HAND_OF_RECKONING_LIKE_CPP,
        threatless_mob_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: threatless_mob_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("Hand of Reckoning on threatless non-player should execute");
    let threatless_hp_after = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(threatless_mob_guid, |c| c.current_hp())
        .unwrap();
    assert!(
        threatless_hp_after < 5_000,
        "Hand of Reckoning must damage threatless non-player target via 67485 (hp={threatless_hp_after})"
    );
}

#[tokio::test]
async fn p2_168_effect_inebriate_drunken_vomit_67468_gate_and_execution() {
    // Pure C++ boundary checks (SpellEffects.cpp:3474-3479).
    assert!(!should_trigger_drunken_vomit_like_cpp(90, 30, 0));
    assert!(!should_trigger_drunken_vomit_like_cpp(100, -10, 0));
    assert!(should_trigger_drunken_vomit_like_cpp(100, 10, 0));
    assert!(should_trigger_drunken_vomit_like_cpp(100, 10, 24));
    assert!(!should_trigger_drunken_vomit_like_cpp(100, 10, 25));
    assert!(should_trigger_drunken_vomit_like_cpp(100, 0, 10));

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let (mut session, player_guid, srx) = spawn_session_with_player(
        &canonical,
        &registry,
        68_201,
        Position::new(10.0, 10.0, 0.0, 0.0),
    );
    {
        let mut mgr = canonical.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.set_inebriation_like_cpp(80);
    }

    const DRINK_SPELL: i32 = 68_250;
    let mut spell_store = SpellStore::new();
    spell_store.insert(
        DRINK_SPELL,
        make_spell_info(
            DRINK_SPELL,
            0,
            0,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_INEBRIATE,
                effect_base_points: 20,
                ..Default::default()
            }],
        ),
    );
    spell_store.insert(
        SPELL_DRUNKEN_VOMIT_LIKE_CPP,
        make_spell_info(
            SPELL_DRUNKEN_VOMIT_LIKE_CPP,
            wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            0,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: wow_data::spell::aura_types::SPELL_AURA_DUMMY,
                ..Default::default()
            }],
        ),
    );
    session.set_spell_store(Arc::new(spell_store));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id =
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, DRINK_SPELL as u32, 1);

    // Transitioning 80 -> 100 must NOT trigger Drunken Vomit (currentDrunkValue != 100).
    let _ = drain_opcodes(&srx);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        DRINK_SPELL,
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
    .expect("first inebriate cast 80 -> 100 should succeed");
    let first_spell_go_count = drain_opcodes(&srx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .count();
    assert_eq!(
        first_spell_go_count, 1,
        "transitioning from 80 to 100 must not trigger Drunken Vomit"
    );

    // Over 64 trials at 25% probability once already at 100, failure rate is 0.75^64 < 1e-8.
    let mut vomit_triggered = false;
    for _ in 0..64 {
        let _ = drain_opcodes(&srx);
        execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            &mut session,
            &item_gen,
            &catalogs,
            DRINK_SPELL,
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
        .expect("inebriate cast should succeed");
        let spell_go_count = drain_opcodes(&srx)
            .into_iter()
            .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
            .count();
        if spell_go_count >= 2 {
            vomit_triggered = true;
            break;
        }
    }
    assert!(
        vomit_triggered,
        "Drunken Vomit (67468) must trigger when already at 100 inebriation"
    );
}

#[tokio::test]
async fn p2_168_effect_dismiss_pet_unifies_canonical_pet_despawn_and_unsummon_log() {
    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let pos = Position::new(10.0, 10.0, 0.0, 0.0);
    let (mut session, player_guid, srx) =
        spawn_session_with_player(&canonical, &registry, 68_301, pos);

    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 700, 68_302);
    let other_pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 700, 68_399);
    {
        let mut pet = Pet::new(player_guid, PetType::Hunter);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(pet_guid);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .set_map(0, 0)
            .unwrap();
        pet.creature_mut().unit_mut().world_mut().relocate(pos);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .add_to_world();

        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let _ = map.insert_map_object_record(MapObjectRecord::new_pet(pet).unwrap());
        let player = map.get_typed_player_mut(player_guid).unwrap();
        player.set_pet_guid_like_cpp(Some(pet_guid));
        player
            .pet_lifecycle_state_mut_like_cpp()
            .stable
            .current_pet_index = Some(0);
        let unit = player.unit_mut();
        unit.set_minion_guid_like_cpp(Some(pet_guid));
        unit.subsystems_mut().control.set_pet_guid(pet_guid);
        unit.subsystems_mut()
            .control
            .controlled_guids
            .insert(pet_guid);
        let mut flags = unit.unit_flags_like_cpp();
        flags.insert(UnitFlags::PET_IN_COMBAT);
        unit.set_unit_flags_like_cpp(flags);
    }

    const DISMISS_PET_SPELL: i32 = 2_641;
    let mut spell_store = SpellStore::new();
    spell_store.insert(
        DISMISS_PET_SPELL,
        make_spell_info(
            DISMISS_PET_SPELL,
            0,
            0,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_DISMISS_PET,
                ..Default::default()
            }],
        ),
    );
    session.set_spell_store(Arc::new(spell_store));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id =
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, DISMISS_PET_SPELL as u32, 1);

    // Negative: targeting a different pet GUID must leave our canonical pet untouched.
    let _ = drain_opcodes(&srx);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        DISMISS_PET_SPELL,
        other_pet_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: other_pet_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("dismissing non-owned pet should no-op");
    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        assert!(!map.get_typed_pet(pet_guid).unwrap().is_removed());
        assert_eq!(
            map.get_typed_player(player_guid)
                .unwrap()
                .gameplay_state()
                .pet_guid,
            Some(pet_guid)
        );
    }

    // Positive: dismissing our live canonical pet removes it, cleans up player, and emits packets.
    let _ = drain_opcodes(&srx);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        DISMISS_PET_SPELL,
        pet_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: pet_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("dismissing active canonical pet should succeed");

    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        assert!(
            map.get_typed_pet(pet_guid).unwrap().is_removed(),
            "canonical pet must be marked removed"
        );
        let player = map.get_typed_player(player_guid).unwrap();
        assert_eq!(player.gameplay_state().pet_guid, None);
        assert_eq!(
            player
                .pet_lifecycle_state_like_cpp()
                .stable
                .current_pet_index,
            None
        );
        assert_eq!(
            player.unit().subsystems().control.pet_guid(),
            ObjectGuid::EMPTY
        );
        assert!(
            !player
                .unit()
                .subsystems()
                .control
                .controlled_guids
                .contains(&pet_guid)
        );
        assert_eq!(player.unit().minion_guid_like_cpp(), None);
        assert!(
            !player
                .unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::PET_IN_COMBAT)
        );
    }
    let opcodes: Vec<u16> = drain_opcodes(&srx).into_iter().map(|(op, _)| op).collect();
    assert!(
        opcodes.contains(
            &(<wow_packet::packets::pet::ClearPetSpells as wow_packet::ServerPacket>::OPCODE
                as u16)
        ),
        "expected ClearPetSpells in {opcodes:?}"
    );
    assert!(
        opcodes.contains(&(ServerOpcodes::UpdateObject as u16)),
        "expected out-of-range UpdateObject in {opcodes:?}"
    );
    assert!(
        opcodes.contains(&(ServerOpcodes::SpellExecuteLog as u16)),
        "expected SpellExecuteLog (ExecuteLogEffectUnsummonObject) in {opcodes:?}"
    );
    assert!(
        opcodes.contains(&(ServerOpcodes::SpellGo as u16)),
        "expected SpellGo in {opcodes:?}"
    );
}

#[test]
fn p2_168_creature_aggro_addon_visibility_auras_and_stealth_alert_aggro_cap() {
    let config = wow_world_test_support::creature_ai::aggro_hostile_config_like_cpp();

    let make_candidate = |player_low: i64, pos: Position, level: u8, vis: Unit| {
        let mut c = CreatureAggroCandidateLikeCpp {
            player_guid: ObjectGuid::create_player(1, player_low),
            map_id: 0,
            instance_id: 0,
            map_difficulty_id: 0,
            position: pos,
            player_visibility_represented: true,
            player_phase_shift: wow_entities::PhaseShift::default(),
            player_visibility_detection: vis.visibility_detection_like_cpp().clone(),
            player_combat_reach: 1.5,
            player_detected_range_aura_mod: 0.0,
            player_liquid_status_like_cpp: 0,
            player_level: level,
            player_gray_level: 0,
            player_unit_flags: 0,
            player_unit_flags2: 0,
            player_unit_state: 0,
            player_is_game_master: false,
            player_is_contested_pvp: false,
            player_faction_template_id: 1,
            player_reputation_standings: Vec::new(),
            player_reputation_state_flags: Vec::new(),
            player_forced_reputation_ranks: Vec::new(),
            player_forced_reputation_faction_ids: Vec::new(),
            player_school_immunity_mask: 0,
            player_damage_immunity_mask: 0,
            player_has_confuse_aura: false,
            player_has_breakable_stun_aura: false,
            player_vehicle_guid: None,
        };
        c.player_gray_level = level.saturating_sub(10);
        c
    };

    // 1. creature_addon SPELL_AURA_MOD_INVISIBILITY_DETECT (19) & DETECT_STEALTH (228)
    //    auto-sync onto creature.unit().visibility_detection_like_cpp() and drive aggro.
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let detector_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 68_401, 68_401);
    let mut detector = Creature::new(false);
    detector
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(detector_guid);
    detector.unit_mut().world_mut().set_map(0, 0).unwrap();
    detector
        .unit_mut()
        .world_mut()
        .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
    detector.unit_mut().set_level(80);
    detector.set_faction(14);
    detector.unit_mut().set_max_health(5_000);
    detector.unit_mut().set_health(5_000);
    detector.unit_mut().set_death_state(DeathState::Alive);
    detector.ai_ownership_mut().aggro_radius = 15.0;
    detector.unit_mut().world_mut().object_mut().add_to_world();
    let addon = CreatureAddonLifecycleRecordLikeCpp {
        aura_applications: vec![
            CreatureAddonAuraApplicationLikeCpp {
                spell_id: 18_950,
                effect_mask: 1,
                flags: 0x100,
                spell_visual_id: 0,
                effects: vec![CreatureAddonAuraEffectLikeCpp {
                    aura_type: 19, // SPELL_AURA_MOD_INVISIBILITY_DETECT
                    amount: 150,
                    misc_value: 0,
                    effect_index: 0,
                }],
            },
            CreatureAddonAuraApplicationLikeCpp {
                spell_id: 29_113,
                effect_mask: 1,
                flags: 0x100,
                spell_visual_id: 0,
                effects: vec![CreatureAddonAuraEffectLikeCpp {
                    aura_type: 228, // SPELL_AURA_DETECT_STEALTH (unconditional)
                    amount: 0,
                    misc_value: 0,
                    effect_index: 0,
                }],
            },
        ],
        ..Default::default()
    };
    assert!(detector.apply_creatures_addon_lifecycle_like_cpp(Some(&addon)));
    assert_eq!(
        detector
            .unit()
            .visibility_detection_like_cpp()
            .invisibility_detect_value_like_cpp(0),
        150
    );
    assert_ne!(
        detector
            .unit()
            .visibility_detection_like_cpp()
            .stealth_detect_unconditional_flags_like_cpp()
            & 1,
        0
    );
    let _ = mgr
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(detector).unwrap());

    let mut invis_and_stealthed = Unit::new(true);
    invis_and_stealthed.set_invisibility_like_cpp(0, 100);
    invis_and_stealthed.set_stealth_like_cpp(0, 999);
    let cand = make_candidate(
        68_402,
        Position::new(15.0, 10.0, 0.0, 0.0),
        80,
        invis_and_stealthed,
    );
    let (maps, objects) = all_canonical_creatures_selection_like_cpp(&mgr);
    let mut store = AdmittedCanonicalCreatureStoreLikeCpp::new_like_cpp(&mut mgr, &maps, &objects);
    let out = run_creature_aggro_phase_on_store_like_cpp(&mut store, None, &[cand], &config);
    assert_eq!(out.visibility_rejections, 0, "out={out:?}");
    assert_eq!(
        out.aggro_starts, 1,
        "creature with addon 19+228 must detect & aggro"
    );

    // 2. C++ Object.cpp:1735-1737 creature stealth-alert aggro-distance cap:
    //    Level-1 creature (effective_aggro_range = 5.0) with stealth_detect=395
    //    facing level-80 stealthed player (stealth=408) at dist=7.0:
    //    alert visibility_range = 8.63 >= 5.0 -> alert MUST be suppressed!
    let mut mgr_cap = MapManager::new(300_000, 10);
    mgr_cap.create_world_map(0, 0);
    let low_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 68_410, 68_410);
    let mut low = Creature::new(false);
    low.unit_mut().world_mut().object_mut().create(low_guid);
    low.unit_mut().world_mut().set_map(0, 0).unwrap();
    low.unit_mut()
        .world_mut()
        .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
    low.unit_mut().set_level(1);
    low.set_faction(14);
    low.unit_mut().set_max_health(100);
    low.unit_mut().set_health(100);
    low.unit_mut().set_death_state(DeathState::Alive);
    low.unit_mut().set_stealth_detect_like_cpp(0, 395);
    low.unit_mut().world_mut().object_mut().add_to_world();
    let _ = mgr_cap
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(low).unwrap());

    let mut stealthed = Unit::new(true);
    stealthed.set_stealth_like_cpp(0, 408);
    let cap_cand = make_candidate(68_411, Position::new(17.0, 10.0, 0.0, 0.0), 80, stealthed);
    let (maps_cap, objects_cap) = all_canonical_creatures_selection_like_cpp(&mgr_cap);
    let mut store_cap =
        AdmittedCanonicalCreatureStoreLikeCpp::new_like_cpp(&mut mgr_cap, &maps_cap, &objects_cap);
    let out_cap =
        run_creature_aggro_phase_on_store_like_cpp(&mut store_cap, None, &[cap_cand], &config);
    assert_eq!(out_cap.visibility_rejections, 1);
    assert_eq!(
        out_cap.alert_triggers, 0,
        "Object.cpp:1735-1737 must suppress alert when alert range >= effective aggro distance: out_cap={out_cap:?}"
    );
}
