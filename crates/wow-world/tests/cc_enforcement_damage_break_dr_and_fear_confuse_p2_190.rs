// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.190 integration tests:
//! - Live CC `UnitState::{STUNNED, CONFUSED, FLEEING, ROOT}` enforcement (`ROOT_2`,
//!   `ROOT_DISABLE_GRAVITY`, `STUN_DISABLE_GRAVITY`), creature melee gate (`UnitState` +
//!   `UnitFlags::PACIFIED`), and creature non-instant cast cancellation on CC apply.
//! - Live creature Fear (`FleeingMovementGenerator`) and Confuse (`ConfusedMovementGenerator`)
//!   movement ticks, `NOT_MOVE` (`STUNNED | ROOT`) spline interruption, and clean recovery.
//! - Live damage-break aura interrupts (`SpellAuraInterruptFlags::Damage` `0x2` including
//!   fully-absorbed hits, `NonPeriodicDamage` `0x0100_0000` direct-only, `REACTIVE_DAMAGE_PROC`
//!   exemption, and self-spell exclusion) across creature, player, and periodic DoT paths.
//! - Live Diminishing Returns (`100% -> 50% -> 25% -> Immune` + `SMSG_SPELL_MISS_LOG`, PvP 8s cap,
//!   `DRTYPE_PLAYER` PvE exemption, Boss Taunt DR `100%/65%/42.25%/27.46%/Immune`, positive spell
//!   exemption, and 18s post-removal reset).

use std::sync::Arc;

use wow_constants::{
    CreatureFlagsExtra, DeathState, MovementFlag, ServerOpcodes, SpellState, UnitFlags, UnitState,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{attributes, aura_types, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesStore, SpellClassOptionsEntry, SpellClassOptionsStore, SpellCooldownsStore,
    SpellDurationEntry, SpellDurationStore, SpellEffectDb2Entry, SpellEffectDb2Store,
    SpellEffectInfo, SpellInfo, SpellInterruptsEntry, SpellInterruptsStore, SpellMiscEntry,
    SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    AuraRef, Creature, CreatureAiState, CurrentSpellRef, CurrentSpellSlot, DIMINISHING_STUN,
    DiminishingLevel, MapObjectRecord, Player, SpellCastMetadata,
};
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, SharedCanonicalMapManager, WorldSession};
use wow_world_core::creature_movement::{ChaseTargetSnapshotLikeCpp, CreatureMovementLikeCpp};
use wow_world_core::session::{
    CreatureAggroConfigLikeCpp, MMapRuntimeConfigLikeCpp, SessionHubHostLikeCpp,
};
use wow_world_creature::{
    AdmittedCreatureExecutionMapLikeCpp, AdmittedCreatureExecutionObjectLikeCpp,
    run_creature_melee_phase_on_manager_like_cpp, step_creature_movement_on_view_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_entities::creature_aggro_contracts::CreatureMeleeTickOutcomeLikeCpp;
use wow_world_spell::{
    SPELL_AURA_INTERRUPT_FLAG_DAMAGE_LIKE_CPP,
    SPELL_AURA_INTERRUPT_FLAG_NON_PERIODIC_DAMAGE_LIKE_CPP,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    interrupt_creature_auras_on_damage_like_cpp, interrupt_unit_auras_on_damage_like_cpp,
    sync_creature_cc_unit_flags_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const SPELL_POLYMORPH: i32 = 118;
const SPELL_KIDNEY_SHOT: i32 = 408;
const SPELL_FEAR: i32 = 5_782;
const SPELL_TAUNT: i32 = 355;
const SPELL_FIREBALL: i32 = 133;
const SPELL_REACTIVE_PROC: i32 = 91_201;
const SPELL_NON_PERIODIC_CC: i32 = 6_770; // Sap (NonPeriodicDamage)
const SPELL_ROOT_2: i32 = 91_202;
const SPELL_ABSORB_SHIELD: i32 = 91_203;
const SPELL_POSITIVE_BUFF: i32 = 1_243;

fn spawn_player(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    pos: Position,
    faction: u32,
) -> wow_map::PlayerHandle {
    let mut player = Player::new(Some(1), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_level(80);
        u.set_max_health(10_000);
        u.set_health(10_000);
        u.set_death_state(DeathState::Alive);
        u.set_faction(faction);
        u.world_mut().object_mut().add_to_world();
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

fn spawn_creature(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    entry: u32,
    pos: Position,
    hp: u64,
    flags_extra: u32,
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
        u.set_faction(14);
        u.world_mut().object_mut().add_to_world();
    }
    creature.set_flags_extra_runtime_like_cpp(flags_extra);
    creature.set_ai_home_position(pos);
    let mut guard = canonical.lock().unwrap();
    guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

fn setup_session(
    player_guid: ObjectGuid,
    pos: Position,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    SharedCanonicalMapManager,
) {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, wow_map::ManagedMapKind::World);
    let handle = spawn_player(&canonical, player_guid, pos, 1);
    let (send_tx, send_rx) = flume::bounded(256);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        1,
        "Mage".to_string(),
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
    (session, send_rx, canonical)
}

fn spell_info(spell_id: i32, effect: u32, aura: i32, bp: i32, target1: u32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: effect,
        effect_base_points: bp,
        effect_bonus_coefficient: 0.0,
        aura_type: (aura != 0).then_some(aura),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect,
            effect_aura: aura,
            effect_base_points: bp,
            effect_mechanic: 0,
            effect_amplitude: 0.0,
            effect_die_sides: 0,
            effect_bonus_coefficient_from_ap: 0.0,
            effect_spell_class_mask: [0; 4],
            effect_misc_value_1: 1,
            effect_misc_value_2: 0,
            effect_trigger_spell: 0,
            effect_radius_index_1: 0,
            position_facing: 0.0,
            chain_targets: 0,
            implicit_target_1: target1,
            implicit_target_2: 0,
            polarity_metadata: None,
        }],
    }
}

fn db2_effect(
    id: u32,
    spell_id: u32,
    effect: u32,
    aura: i16,
    bp: i32,
    target1: u8,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: aura,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura_period: 0,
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
        effect_base_points: bp,
        effect_die_sides: 0,
        effect_misc_value: [1, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [i16::from(target1), 0],
    }
}

fn install_p2_190_catalogs(session: &mut WorldSession) {
    let mut base = SpellStore::new();
    for (id, eff, aura, bp, t1) in [
        (
            SPELL_POLYMORPH,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_MOD_CONFUSE,
            0,
            6,
        ),
        (
            SPELL_KIDNEY_SHOT,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_MOD_STUN,
            0,
            6,
        ),
        (
            SPELL_FEAR,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_MOD_FEAR,
            0,
            6,
        ),
        (
            SPELL_TAUNT,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_MOD_TAUNT,
            0,
            6,
        ),
        (
            SPELL_FIREBALL,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            200,
            6,
        ),
        (
            SPELL_REACTIVE_PROC,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            50,
            6,
        ),
        (
            SPELL_NON_PERIODIC_CC,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_MOD_STUN,
            0,
            6,
        ),
        (
            SPELL_ROOT_2,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_MOD_ROOT_2,
            0,
            6,
        ),
        (
            SPELL_ABSORB_SHIELD,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_SCHOOL_ABSORB,
            5_000,
            1,
        ),
        (
            SPELL_POSITIVE_BUFF,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_MOD_STAT,
            20,
            25,
        ),
    ] {
        base.insert(id, spell_info(id, eff, aura, bp, t1));
    }

    let mut no_miss_attrs = [0_i32; 15];
    no_miss_attrs[7] = attributes::SPELL_ATTR7_NO_ATTACK_MISS as i32;

    let mut reactive_attrs = no_miss_attrs;
    reactive_attrs[4] = attributes::SPELL_ATTR4_REACTIVE_DAMAGE_PROC as i32;

    let misc_entries = [
        SpellMiscEntry {
            id: 1,
            spell_id: SPELL_POLYMORPH as u32,
            attributes: no_miss_attrs,
            duration_index: 1,
            school_mask: 64,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 2,
            spell_id: SPELL_KIDNEY_SHOT as u32,
            attributes: no_miss_attrs,
            duration_index: 2,
            school_mask: 1,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 3,
            spell_id: SPELL_FEAR as u32,
            attributes: no_miss_attrs,
            duration_index: 3,
            school_mask: 32,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 4,
            spell_id: SPELL_TAUNT as u32,
            attributes: no_miss_attrs,
            duration_index: 4,
            school_mask: 1,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 5,
            spell_id: SPELL_FIREBALL as u32,
            attributes: no_miss_attrs,
            school_mask: 4,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 6,
            spell_id: SPELL_REACTIVE_PROC as u32,
            attributes: reactive_attrs,
            school_mask: 4,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 7,
            spell_id: SPELL_NON_PERIODIC_CC as u32,
            attributes: no_miss_attrs,
            duration_index: 3,
            school_mask: 1,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 8,
            spell_id: SPELL_ROOT_2 as u32,
            attributes: no_miss_attrs,
            duration_index: 2,
            school_mask: 16,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 9,
            spell_id: SPELL_ABSORB_SHIELD as u32,
            duration_index: 1,
            school_mask: 2,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 10,
            spell_id: SPELL_POSITIVE_BUFF as u32,
            duration_index: 1,
            school_mask: 2,
            ..Default::default()
        },
    ];
    let interrupt_entries = [
        SpellInterruptsEntry {
            id: 1,
            difficulty_id: 0,
            interrupt_flags: 0,
            aura_interrupt_flags: [SPELL_AURA_INTERRUPT_FLAG_DAMAGE_LIKE_CPP as i32, 0],
            channel_interrupt_flags: [0, 0],
            spell_id: SPELL_POLYMORPH as u32,
        },
        SpellInterruptsEntry {
            id: 2,
            difficulty_id: 0,
            interrupt_flags: 0,
            aura_interrupt_flags: [
                SPELL_AURA_INTERRUPT_FLAG_NON_PERIODIC_DAMAGE_LIKE_CPP as i32,
                0,
            ],
            channel_interrupt_flags: [0, 0],
            spell_id: SPELL_NON_PERIODIC_CC as u32,
        },
    ];
    let spell_store = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries(misc_entries.clone()),
            SpellEffectDb2Store::from_entries([
                db2_effect(
                    1,
                    SPELL_POLYMORPH as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_MOD_CONFUSE as i16,
                    0,
                    6,
                ),
                db2_effect(
                    2,
                    SPELL_KIDNEY_SHOT as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_MOD_STUN as i16,
                    0,
                    6,
                ),
                db2_effect(
                    3,
                    SPELL_FEAR as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_MOD_FEAR as i16,
                    0,
                    6,
                ),
                db2_effect(
                    4,
                    SPELL_TAUNT as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_MOD_TAUNT as i16,
                    0,
                    6,
                ),
                db2_effect(
                    5,
                    SPELL_FIREBALL as u32,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    0,
                    200,
                    6,
                ),
                db2_effect(
                    6,
                    SPELL_REACTIVE_PROC as u32,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    0,
                    50,
                    6,
                ),
                db2_effect(
                    7,
                    SPELL_NON_PERIODIC_CC as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_MOD_STUN as i16,
                    0,
                    6,
                ),
                db2_effect(
                    8,
                    SPELL_ROOT_2 as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_MOD_ROOT_2 as i16,
                    0,
                    6,
                ),
                db2_effect(
                    9,
                    SPELL_ABSORB_SHIELD as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_SCHOOL_ABSORB as i16,
                    5_000,
                    1,
                ),
                db2_effect(
                    10,
                    SPELL_POSITIVE_BUFF as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_MOD_STAT as i16,
                    20,
                    25,
                ),
            ]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries(interrupt_entries),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    let duration_store = Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: 1,
            duration: 50_000,
            duration_per_level: 0,
            max_duration: 50_000,
        },
        SpellDurationEntry {
            id: 2,
            duration: 6_000,
            duration_per_level: 0,
            max_duration: 6_000,
        },
        SpellDurationEntry {
            id: 3,
            duration: 20_000,
            duration_per_level: 0,
            max_duration: 20_000,
        },
        SpellDurationEntry {
            id: 4,
            duration: 3_000,
            duration_per_level: 0,
            max_duration: 3_000,
        },
    ]));
    let misc_store = Arc::new(SpellMiscStore::from_entries(misc_entries));
    let class_options_store = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_POLYMORPH,
            modal_next_spell: 0,
            spell_class_set: 3, // SPELLFAMILY_MAGE
            spell_class_mask: [0x0100_0000, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_KIDNEY_SHOT,
            modal_next_spell: 0,
            spell_class_set: 8, // SPELLFAMILY_ROGUE
            spell_class_mask: [0x0020_0000, 0, 0, 0],
        },
    ]));

    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(session);
    cat.spell_catalogs.spell_store = Some(spell_store);
    cat.spell_catalogs.spell_duration_store = Some(duration_store);
    cat.spell_catalogs.spell_misc_store = Some(misc_store);
    cat.spell_catalogs
        .set_spell_class_options_store(class_options_store);
}

async fn cast_spell(
    session: &mut WorldSession,
    guid_gen: &ObjectGuidGenerator,
    catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
) {
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        guid_gen,
        catalogs,
        spell_id,
        target_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
}

fn drain_miss_reasons(rx: &flume::Receiver<Vec<u8>>) -> Vec<(i32, u8)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        let mut pkt = WorldPacket::from_bytes(&bytes);
        if pkt.read_uint16().ok() == Some(ServerOpcodes::SpellMissLog as u16)
            && let Ok(spell_id) = pkt.read_int32()
            && pkt.read_packed_guid().is_ok()
            && let Ok(count) = pkt.read_uint32()
        {
            for _ in 0..count {
                if pkt.read_packed_guid().is_ok()
                    && let Ok(reason) = pkt.read_uint8()
                {
                    out.push((spell_id, reason));
                }
            }
        }
    }
    out
}

#[tokio::test]
async fn creature_cc_unit_states_block_melee_cancel_cast_and_drive_fear_confuse_movement_like_cpp()
{
    let player_guid = ObjectGuid::create_player(1, 90_101);
    let mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 4_001, 90_201);
    let (mut session, _send_rx, canonical) =
        setup_session(player_guid, Position::new(0.0, 0.0, 0.0, 0.0));
    install_p2_190_catalogs(&mut session);
    spawn_creature(
        &canonical,
        mob_guid,
        4_001,
        Position::new(2.0, 0.0, 0.0, 0.0),
        5_000,
        0,
    );

    // Put creature in combat with an active cast and ready melee swing.
    {
        let mut guard = canonical.lock().unwrap();
        let mob = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        mob.set_ai_state(CreatureAiState::InCombat);
        mob.ai_ownership_mut().combat_target = Some(player_guid);
        mob.unit_mut().add_unit_state(UnitState::CASTING.bits());
        mob.unit_mut().subsystems_mut().spells.set_current_spell(
            CurrentSpellSlot::Generic,
            CurrentSpellRef::new(SPELL_FIREBALL as u32, Some(mob_guid), None)
                .with_state(SpellState::Preparing),
        );
    }

    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::new(0, 1);

    // 1. Polymorph sets UnitFlags::CONFUSED + UnitState::CONFUSED and cancels creature cast!
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_POLYMORPH,
        mob_guid,
        cast_id,
    )
    .await;
    {
        let mut guard = canonical.lock().unwrap();
        let mob = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        assert!(
            mob.unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::CONFUSED)
        );
        assert!(mob.unit().has_unit_state(UnitState::CONFUSED.bits()));
        assert!(!mob.unit().has_unit_state(UnitState::CASTING.bits()));
        assert!(
            mob.unit()
                .current_spell(CurrentSpellSlot::Generic)
                .is_none()
        );
    }

    // 2. Creature melee phase rejects Confused creature (0 swings ready).
    {
        let mut guard = canonical.lock().unwrap();
        let maps = [AdmittedCreatureExecutionMapLikeCpp {
            map_id: 0,
            instance_id: 0,
            incarnation: 0,
        }];
        let selection = [AdmittedCreatureExecutionObjectLikeCpp {
            map_id: 0,
            instance_id: 0,
            incarnation: 0,
            creature_guid: mob_guid,
            record_identity: 0,
        }];
        let config = CreatureAggroConfigLikeCpp::default();
        let mut melee_out = CreatureMeleeTickOutcomeLikeCpp::default();
        run_creature_melee_phase_on_manager_like_cpp(
            &mut guard,
            &maps,
            &selection,
            &config,
            &mut melee_out,
        );
        assert_eq!(melee_out.swings_ready, 0);
        assert!(melee_out.melee_precondition_rejections >= 1);
    }

    // 3. Movement tick while CONFUSED launches ConfusedMovementGenerator -> CONFUSED_MOVE + MonsterMove!
    let mmap_cfg = MMapRuntimeConfigLikeCpp::default();
    let chase_snap = Some(ChaseTargetSnapshotLikeCpp {
        guid: player_guid,
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        combat_reach: 1.5,
        in_world: true,
        in_water: Some(false),
    });
    {
        let mut guard = canonical.lock().unwrap();
        let mob = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        // Seed RNG deterministically so ConfusedMovementGenerator picks a non-trivial
        // wander distance rather than occasionally rolling near 0 yards (whose ~1 ms
        // spline can finish before step 4 asserts NOT_MOVE halts the active spline).
        mob.runtime_like_cpp_mut().seed_runtime_rng_like_cpp(1);
        let mut view = CreatureMovementLikeCpp::canonical_like_cpp(mob);
        let pkt = step_creature_movement_on_view_like_cpp(
            &mut view,
            mob_guid,
            &mmap_cfg,
            None,
            &|_| None,
            None,
            chase_snap,
            100,
        );
        assert!(pkt.is_some(), "Confused creature must emit MonsterMove");
        assert!(
            view.creature.ai_ownership().move_duration_ms >= 500,
            "seeded Confused wander spline should have a non-trivial duration (got {} ms)",
            view.creature.ai_ownership().move_duration_ms
        );
        assert!(
            view.creature
                .unit()
                .has_unit_state(UnitState::CONFUSED_MOVE.bits())
        );
        assert!(
            view.creature
                .runtime_like_cpp()
                .active_confused_generator
                .is_some()
        );
    }

    // 4. Adding ROOT_2 sets MovementFlag::ROOT + UnitState::ROOT (NOT_MOVE) and halts Confuse spline!
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_ROOT_2,
        mob_guid,
        cast_id,
    )
    .await;
    {
        let mut guard = canonical.lock().unwrap();
        let mob = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        assert!(
            mob.unit()
                .movement_flags_like_cpp()
                .contains(MovementFlag::ROOT)
        );
        assert!(mob.unit().has_unit_state(UnitState::ROOT.bits()));
        let mut view = CreatureMovementLikeCpp::canonical_like_cpp(mob);
        let stop_pkt = step_creature_movement_on_view_like_cpp(
            &mut view,
            mob_guid,
            &mmap_cfg,
            None,
            &|_| None,
            None,
            chase_snap,
            100,
        );
        assert!(
            stop_pkt.is_some(),
            "NOT_MOVE must emit MonsterMoveStop to halt active spline"
        );
        assert!(
            !view
                .creature
                .unit()
                .has_unit_state(UnitState::CONFUSED_MOVE.bits())
        );
    }

    // 5. Clear Polymorph + Root, apply Fear -> launches FleeingMovementGenerator (FLEEING_MOVE)!
    {
        let mut guard = canonical.lock().unwrap();
        let mob = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        mob.unit_mut().subsystems_mut().auras.applied_auras.clear();
        mob.unit_mut()
            .subsystems_mut()
            .auras
            .applied_aura_types
            .clear();
    }
    sync_creature_cc_unit_flags_like_cpp(&mut session, mob_guid);
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_FEAR,
        mob_guid,
        cast_id,
    )
    .await;
    {
        let mut guard = canonical.lock().unwrap();
        let mob = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        assert!(mob.unit().has_unit_state(UnitState::FLEEING.bits()));
        let mut view = CreatureMovementLikeCpp::canonical_like_cpp(mob);
        let flee_pkt = step_creature_movement_on_view_like_cpp(
            &mut view,
            mob_guid,
            &mmap_cfg,
            None,
            &|_| None,
            None,
            chase_snap,
            100,
        );
        assert!(flee_pkt.is_some(), "Feared creature must emit MonsterMove");
        assert!(
            view.creature
                .unit()
                .has_unit_state(UnitState::FLEEING_MOVE.bits())
        );
        assert!(
            view.creature
                .runtime_like_cpp()
                .active_fleeing_generator
                .is_some()
        );
    }
}

#[tokio::test]
async fn damage_break_interrupts_damage_and_non_periodic_auras_with_absorb_and_reactive_gates_like_cpp()
 {
    let player_guid = ObjectGuid::create_player(1, 90_102);
    let mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 4_002, 90_202);
    let (mut session, _send_rx, canonical) =
        setup_session(player_guid, Position::new(0.0, 0.0, 0.0, 0.0));
    install_p2_190_catalogs(&mut session);
    spawn_creature(
        &canonical,
        mob_guid,
        4_002,
        Position::new(5.0, 0.0, 0.0, 0.0),
        5_000,
        0,
    );

    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::new(0, 2);

    // Apply both Polymorph (`Damage` 0x2) and Sap (`NonPeriodicDamage` 0x0100_0000).
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_POLYMORPH,
        mob_guid,
        cast_id,
    )
    .await;
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_NON_PERIODIC_CC,
        mob_guid,
        cast_id,
    )
    .await;

    // 1. Reactive damage proc (`SPELL_ATTR4_REACTIVE_DAMAGE_PROC`) does NOT break Polymorph (`Damage`),
    //    and self-spell ID never breaks its own aura.
    let self_broken = interrupt_creature_auras_on_damage_like_cpp(
        &mut session,
        mob_guid,
        Some(SPELL_POLYMORPH),
        false,
        true,
        true,
    );
    assert_eq!(
        self_broken, 0,
        "aura must never self-break on its own spell ID"
    );

    let reactive_dot_broken = interrupt_creature_auras_on_damage_like_cpp(
        &mut session,
        mob_guid,
        Some(SPELL_REACTIVE_PROC),
        false,
        true,
        true,
    );
    assert_eq!(
        reactive_dot_broken, 0,
        "REACTIVE_DAMAGE_PROC must not break Damage auras"
    );

    // 2. Periodic DoT tick (`is_direct_damage = false`) breaks Polymorph (`Damage`) ONLY,
    //    leaving `NonPeriodicDamage` (Sap) intact!
    let dot_broken = interrupt_creature_auras_on_damage_like_cpp(
        &mut session,
        mob_guid,
        Some(SPELL_FIREBALL),
        false,
        true,
        true,
    );
    assert_eq!(dot_broken, 1);
    {
        let guard = canonical.lock().unwrap();
        let mob = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        assert!(!mob.unit().has_unit_state(UnitState::CONFUSED.bits()));
        assert!(
            mob.unit().has_unit_state(UnitState::STUNNED.bits()),
            "Sap must survive periodic DoT"
        );
    }

    // 3. Re-apply Polymorph + fully absorbed direct hit (`positive_damage = false, absorbed_or_positive = true`):
    //    breaks Polymorph (`Damage`) even with 0 HP lost, while Sap (`NonPeriodicDamage`) survives!
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_POLYMORPH,
        mob_guid,
        cast_id,
    )
    .await;
    let absorbed_broken = interrupt_creature_auras_on_damage_like_cpp(
        &mut session,
        mob_guid,
        Some(SPELL_FIREBALL),
        true,
        false,
        true,
    );
    assert_eq!(
        absorbed_broken, 1,
        "fully absorbed hit must break Damage aura"
    );
    {
        let guard = canonical.lock().unwrap();
        let mob = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        assert!(!mob.unit().has_unit_state(UnitState::CONFUSED.bits()));
        assert!(mob.unit().has_unit_state(UnitState::STUNNED.bits()));
    }

    // 4. Positive direct Fireball breaks Sap (`NonPeriodicDamage`) live through `apply_damage_from_caster_like_cpp`!
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_FIREBALL,
        mob_guid,
        cast_id,
    )
    .await;
    {
        let guard = canonical.lock().unwrap();
        let mob = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        assert!(
            !mob.unit().has_unit_state(UnitState::STUNNED.bits()),
            "direct Fireball must break Sap"
        );
        assert!(mob.unit().subsystems().auras.applied_auras.is_empty());
    }

    // 5. Pure unit helper: 0 damage & 0 absorb breaks nothing.
    let store = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session)
        .spell_catalogs
        .spell_store
        .clone();
    {
        let mut guard = canonical.lock().unwrap();
        let mob = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        let none = interrupt_unit_auras_on_damage_like_cpp(
            mob.unit_mut(),
            false,
            store.as_deref(),
            None,
            None,
            0,
            Some(SPELL_FIREBALL),
            true,
            false,
            false,
            1_000,
        );
        assert!(none.is_empty());
    }
}

#[tokio::test]
async fn diminishing_returns_stun_pvp_cap_boss_taunt_dr_and_18s_reset_like_cpp() {
    let caster_guid = ObjectGuid::create_player(1, 90_103);
    let pvp_victim_guid = ObjectGuid::create_player(1, 90_104);
    let normal_mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 4_003, 90_203);
    let boss_mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 4_004, 90_204);

    let (mut session, send_rx, canonical) =
        setup_session(caster_guid, Position::new(0.0, 0.0, 0.0, 0.0));
    install_p2_190_catalogs(&mut session);
    let _pvp_handle = spawn_player(
        &canonical,
        pvp_victim_guid,
        Position::new(4.0, 0.0, 0.0, 0.0),
        2,
    );
    spawn_creature(
        &canonical,
        normal_mob_guid,
        4_003,
        Position::new(3.0, 0.0, 0.0, 0.0),
        5_000,
        0,
    );
    spawn_creature(
        &canonical,
        boss_mob_guid,
        4_004,
        Position::new(5.0, 0.0, 0.0, 0.0),
        50_000,
        CreatureFlagsExtra::OBEYS_TAUNT_DIMINISHING_RETURNS.bits(),
    );

    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::new(0, 3);

    // 1. Stun DR (`DRTYPE_ALL`, Kidney Shot 6000ms) on normal creature: 6000 -> 3000 -> 1500 -> Immune!
    for expected in [6_000_i32, 3_000, 1_500] {
        let _ = drain_miss_reasons(&send_rx);
        cast_spell(
            &mut session,
            &guid_gen,
            &catalogs,
            SPELL_KIDNEY_SHOT,
            normal_mob_guid,
            cast_id,
        )
        .await;
        let guard = canonical.lock().unwrap();
        let mob = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(normal_mob_guid)
            .unwrap();
        let dur = mob
            .unit()
            .subsystems()
            .auras
            .loaded_aura_state_like_cpp(AuraRef::new(SPELL_KIDNEY_SHOT as u32, caster_guid))
            .expect("Kidney Shot loaded creature aura state")
            .duration_ms;
        assert_eq!(dur, expected, "Kidney Shot DR duration mismatch");
    }
    let _ = drain_miss_reasons(&send_rx);
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_KIDNEY_SHOT,
        normal_mob_guid,
        cast_id,
    )
    .await;
    assert_eq!(
        drain_miss_reasons(&send_rx),
        vec![(SPELL_KIDNEY_SHOT, 4)],
        "4th Kidney Shot must emit SPELL_MISS_IMMUNE (4)"
    );

    // Verify 18s post-removal DR reset back to Level1.
    {
        let mut guard = canonical.lock().unwrap();
        let mob = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(normal_mob_guid)
            .unwrap();
        let auras = &mut mob.unit_mut().subsystems_mut().auras;
        auras.diminishing[DIMINISHING_STUN].stack = 0;
        auras.diminishing[DIMINISHING_STUN].hit_time_ms = 1_000;
        assert_eq!(
            auras.get_diminishing(DIMINISHING_STUN, 10_000),
            DiminishingLevel::Immune
        );
        assert_eq!(
            auras.get_diminishing(DIMINISHING_STUN, 19_001),
            DiminishingLevel::Level1
        );
    }

    // 2. PvP Polymorph (`DRTYPE_PLAYER`, 50,000ms base):
    //    - On normal creature: stays 50,000ms every cast (no PvP cap, no DR).
    for _ in 0..4 {
        cast_spell(
            &mut session,
            &guid_gen,
            &catalogs,
            SPELL_POLYMORPH,
            normal_mob_guid,
            cast_id,
        )
        .await;
        let guard = canonical.lock().unwrap();
        let mob = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(normal_mob_guid)
            .unwrap();
        let dur = mob
            .unit()
            .subsystems()
            .auras
            .loaded_aura_state_like_cpp(AuraRef::new(SPELL_POLYMORPH as u32, caster_guid))
            .expect("Polymorph loaded creature aura state")
            .duration_ms;
        assert_eq!(
            dur, 50_000,
            "DRTYPE_PLAYER must not diminish on normal creature"
        );
    }
    //    - On remote Player (PvP): 8s cap -> 8000 -> 4000 -> 2000 -> Immune!
    for expected in [8_000_i32, 4_000, 2_000] {
        let _ = drain_miss_reasons(&send_rx);
        cast_spell(
            &mut session,
            &guid_gen,
            &catalogs,
            SPELL_POLYMORPH,
            pvp_victim_guid,
            cast_id,
        )
        .await;
        let guard = canonical.lock().unwrap();
        let pvp = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(pvp_victim_guid)
            .unwrap();
        let dur = pvp
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .find(|a| a.spell_id == SPELL_POLYMORPH)
            .unwrap()
            .duration_total;
        assert_eq!(dur, expected, "PvP Polymorph cap + DR duration mismatch");
    }
    let _ = drain_miss_reasons(&send_rx);
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_POLYMORPH,
        pvp_victim_guid,
        cast_id,
    )
    .await;
    assert_eq!(drain_miss_reasons(&send_rx), vec![(SPELL_POLYMORPH, 4)]);

    // 3. Boss Taunt DR (`OBEYS_TAUNT_DIMINISHING_RETURNS`, 3000ms):
    //    C++ `int32(duration * mod)` with `float` (`0.65f`, `0.4225f`, `0.274625f`):
    //    3000 -> 1949 -> 1267 -> 823 -> Immune!
    for expected in [3_000_i32, 1_949, 1_267, 823] {
        let _ = drain_miss_reasons(&send_rx);
        cast_spell(
            &mut session,
            &guid_gen,
            &catalogs,
            SPELL_TAUNT,
            boss_mob_guid,
            cast_id,
        )
        .await;
        let guard = canonical.lock().unwrap();
        let boss = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(boss_mob_guid)
            .unwrap();
        let active = boss
            .runtime_like_cpp()
            .active_taunts_like_cpp
            .iter()
            .find(|t| t.spell_id == SPELL_TAUNT as u32)
            .expect("Boss Taunt active taunt state");
        let dur = active
            .due_at_ms
            .expect("Boss Taunt finite due_at_ms")
            .saturating_sub(boss.runtime_like_cpp().runtime_elapsed_ms_like_cpp())
            as i32;
        assert_eq!(dur, expected, "Boss Taunt DR duration mismatch");
    }
    let _ = drain_miss_reasons(&send_rx);
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_TAUNT,
        boss_mob_guid,
        cast_id,
    )
    .await;
    assert_eq!(
        drain_miss_reasons(&send_rx),
        vec![(SPELL_TAUNT, 4)],
        "5th Boss Taunt must emit SPELL_MISS_IMMUNE (4)"
    );

    // 4. Positive buff on a player never incurs DR or the 8s PvP cap.
    for _ in 0..4 {
        let _ = drain_miss_reasons(&send_rx);
        cast_spell(
            &mut session,
            &guid_gen,
            &catalogs,
            SPELL_POSITIVE_BUFF,
            pvp_victim_guid,
            cast_id,
        )
        .await;
        let guard = canonical.lock().unwrap();
        let pvp = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(pvp_victim_guid)
            .unwrap();
        let dur = pvp
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .find(|a| a.spell_id == SPELL_POSITIVE_BUFF)
            .expect("Positive buff applied on player")
            .duration_total;
        assert_eq!(dur, 50_000, "Positive buff must not incur PvP cap or DR");
    }
    assert!(drain_miss_reasons(&send_rx).is_empty());
}
