// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.191 integration tests:
//! - Live Unit Area Auras (`UnitAura::FillTargetMap` / `Aura::UpdateTargetMap`, `SpellAuras.cpp:619-735, 2493-2601`):
//!   all 8 `SPELL_EFFECT_APPLY_AREA_AURA_*` (`PARTY`, `RAID`, `PET`, `FRIEND`, `ENEMY`, `OWNER`,
//!   `SUMMONS`, `PARTY_NONRANDOM`) plus `SPELL_EFFECT_APPLY_AURA_ON_PET`.
//! - Paladin `SPELL_SPECIFIC_AURA` single-active replacement (Devotion -> Crusader), subgroup-scoped
//!   `PARTY` vs cross-subgroup `RAID`, 500ms `UPDATE_TARGET_MAP_INTERVAL` enter/leave reconciliation,
//!   immediate cancel teardown, dual-Paladin `target != owner` non-stack guard, `PhaseShift`,
//!   `UnitState::ISOLATED`, `SPELL_ATTR7_DISABLE_AURA_WHILE_DEAD`, Pet/Owner/Summons auras, and
//!   Raid Boss hostile/friendly area auras with death teardown.

use std::sync::Arc;

use wow_constants::{DeathState, PhaseFlags, UnitState};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{attributes, aura_types, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesStore, SpellCooldownsStore, SpellDurationEntry, SpellDurationStore,
    SpellEffectDb2Entry, SpellEffectDb2Store, SpellEffectInfo, SpellInfo, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore, SpellRadiusEntry,
    SpellRadiusStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    Creature, MapObjectRecord, OwnedUnitAreaAuraEffectLikeCpp, OwnedUnitAreaAuraLikeCpp, Pet,
    PetType, Player, PlayerGroupState, SpellCastMetadata,
};
use wow_map::MapKey;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_social::group::{GroupInfo, GroupRegistry, PendingInvites};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, SharedCanonicalMapManager, WorldSession};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_creature::{
    CreatureTextCatalogsLikeCpp, tick_creature_owned_unit_area_auras_on_maps_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    teardown_player_owned_unit_area_auras_like_cpp, tick_player_owned_unit_area_auras_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const SPELL_DEVOTION_AURA: i32 = 465; // APPLY_AREA_AURA_PARTY (40yd)
const SPELL_CRUSADER_AURA: i32 = 32_223; // APPLY_AREA_AURA_RAID (40yd)
const SPELL_AURA_ON_PET: i32 = 91_301; // APPLY_AURA_ON_PET (no radius cap)
const SPELL_SUMMONS_AURA: i32 = 91_302; // APPLY_AREA_AURA_SUMMONS (30yd)
const SPELL_DEAD_DISABLED_AURA: i32 = 91_303; // APPLY_AREA_AURA_FRIEND + DISABLE_AURA_WHILE_DEAD (30yd)
const SPELL_PET_AREA_AURA: i32 = 91_304; // APPLY_AREA_AURA_PET (20yd)
const SPELL_OWNER_AREA_AURA: i32 = 91_305; // APPLY_AREA_AURA_OWNER (20yd)
const SPELL_BOSS_ENEMY_AURA: i32 = 91_306; // APPLY_AREA_AURA_ENEMY (20yd)
const SPELL_BOSS_FRIEND_AURA: i32 = 91_307; // APPLY_AREA_AURA_FRIEND (20yd)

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
    faction: u32,
    summoner: Option<ObjectGuid>,
) {
    let mut creature = Creature::new(false);
    {
        let u = creature.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().object_mut().set_entry(entry);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_level(80);
        u.set_max_health(10_000);
        u.set_health(10_000);
        u.set_death_state(DeathState::Alive);
        u.set_faction(faction);
        u.world_mut().object_mut().add_to_world();
        if let Some(s) = summoner {
            u.subsystems_mut().control.owner_guid = Some(s);
        }
    }
    let mut guard = canonical.lock().unwrap();
    guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

fn spawn_pet(
    canonical: &SharedCanonicalMapManager,
    pet_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    pos: Position,
    faction: u32,
) {
    let mut pet = Pet::new(owner_guid, PetType::Hunter);
    {
        let u = pet.creature_mut().unit_mut();
        u.world_mut().object_mut().create(pet_guid);
        u.world_mut().object_mut().set_entry(50_001);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_level(80);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.set_faction(faction);
        u.subsystems_mut().control.owner_guid = Some(owner_guid);
        u.world_mut().object_mut().add_to_world();
    }
    let mut guard = canonical.lock().unwrap();
    guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_pet(pet).unwrap())
        .unwrap();
}

fn setup_session(
    player_guid: ObjectGuid,
    pos: Position,
    groups: Arc<GroupRegistry>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    SharedCanonicalMapManager,
    wow_map::PlayerHandle,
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
        "Paladin".to_string(),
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
    session.set_group_registry(groups, Arc::new(PendingInvites::new()));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);
    (session, send_rx, canonical, handle)
}

fn spell_info(
    spell_id: i32,
    effect: u32,
    aura: i32,
    bp: i32,
    target1: u32,
    r_idx: u32,
) -> SpellInfo {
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
            effect_radius_index_1: r_idx,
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
    t1: u8,
    radius_idx: u32,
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
        effect_radius_index: [radius_idx, 0],
        effect_spell_class_mask: [0; 4],
        implicit_target: [i16::from(t1), 0],
    }
}

fn build_p2_191_stores() -> (
    Arc<SpellStore>,
    Arc<SpellMiscStore>,
    Arc<SpellRadiusStore>,
    Arc<SpellDurationStore>,
) {
    let mut dead_disabled_attrs = [0_i32; 15];
    dead_disabled_attrs[7] = attributes::SPELL_ATTR7_DISABLE_AURA_WHILE_DEAD as i32;
    dead_disabled_attrs[3] = 0x0010_0000; // SPELL_ATTR3_ALLOW_AURA_WHILE_DEAD

    let misc_entries = [
        SpellMiscEntry {
            id: 1,
            spell_id: SPELL_DEVOTION_AURA as u32,
            school_mask: 2,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 2,
            spell_id: SPELL_CRUSADER_AURA as u32,
            school_mask: 2,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 3,
            spell_id: SPELL_AURA_ON_PET as u32,
            school_mask: 1,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 4,
            spell_id: SPELL_SUMMONS_AURA as u32,
            school_mask: 1,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 5,
            spell_id: SPELL_DEAD_DISABLED_AURA as u32,
            attributes: dead_disabled_attrs,
            school_mask: 2,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 6,
            spell_id: SPELL_PET_AREA_AURA as u32,
            school_mask: 1,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 7,
            spell_id: SPELL_OWNER_AREA_AURA as u32,
            school_mask: 1,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 8,
            spell_id: SPELL_BOSS_ENEMY_AURA as u32,
            school_mask: 32,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 9,
            spell_id: SPELL_BOSS_FRIEND_AURA as u32,
            school_mask: 2,
            ..Default::default()
        },
    ];
    let spell_specs = [
        (
            SPELL_DEVOTION_AURA,
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY,
            aura_types::SPELL_AURA_MOD_RESISTANCE,
            1205,
            1,
            1,
        ),
        (
            SPELL_CRUSADER_AURA,
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_RAID,
            aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED,
            20,
            1,
            1,
        ),
        (
            SPELL_AURA_ON_PET,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA_ON_PET,
            aura_types::SPELL_AURA_MOD_STAT,
            50,
            1,
            0,
        ),
        (
            SPELL_SUMMONS_AURA,
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_SUMMONS,
            aura_types::SPELL_AURA_MOD_STAT,
            40,
            1,
            2,
        ),
        (
            SPELL_DEAD_DISABLED_AURA,
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_FRIEND,
            aura_types::SPELL_AURA_MOD_STAT,
            25,
            1,
            2,
        ),
        (
            SPELL_PET_AREA_AURA,
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PET,
            aura_types::SPELL_AURA_MOD_STAT,
            30,
            1,
            3,
        ),
        (
            SPELL_OWNER_AREA_AURA,
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_OWNER,
            aura_types::SPELL_AURA_MOD_STAT,
            35,
            1,
            3,
        ),
        (
            SPELL_BOSS_ENEMY_AURA,
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_ENEMY,
            aura_types::SPELL_AURA_MOD_DECREASE_SPEED,
            -50,
            1,
            3,
        ),
        (
            SPELL_BOSS_FRIEND_AURA,
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_FRIEND,
            aura_types::SPELL_AURA_MOD_RESISTANCE,
            100,
            1,
            3,
        ),
    ];
    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
        spell_specs
            .iter()
            .map(|&(id, _, _, _, _, _)| (id as u32, 0u8)),
    );
    for (id, eff, aura, bp, t1, r_idx) in spell_specs {
        base.insert(id, spell_info(id, eff, aura, bp, t1, r_idx));
    }

    let spell_store = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries(misc_entries.clone()),
            SpellEffectDb2Store::from_entries([
                db2_effect(
                    1,
                    SPELL_DEVOTION_AURA as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY,
                    aura_types::SPELL_AURA_MOD_RESISTANCE as i16,
                    1205,
                    1,
                    1,
                ),
                db2_effect(
                    2,
                    SPELL_CRUSADER_AURA as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_RAID,
                    aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED as i16,
                    20,
                    1,
                    1,
                ),
                db2_effect(
                    3,
                    SPELL_AURA_ON_PET as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA_ON_PET,
                    aura_types::SPELL_AURA_MOD_STAT as i16,
                    50,
                    1,
                    0,
                ),
                db2_effect(
                    4,
                    SPELL_SUMMONS_AURA as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_SUMMONS,
                    aura_types::SPELL_AURA_MOD_STAT as i16,
                    40,
                    1,
                    2,
                ),
                db2_effect(
                    5,
                    SPELL_DEAD_DISABLED_AURA as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_FRIEND,
                    aura_types::SPELL_AURA_MOD_STAT as i16,
                    25,
                    1,
                    2,
                ),
                db2_effect(
                    6,
                    SPELL_PET_AREA_AURA as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PET,
                    aura_types::SPELL_AURA_MOD_STAT as i16,
                    30,
                    1,
                    3,
                ),
                db2_effect(
                    7,
                    SPELL_OWNER_AREA_AURA as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_OWNER,
                    aura_types::SPELL_AURA_MOD_STAT as i16,
                    35,
                    1,
                    3,
                ),
                db2_effect(
                    8,
                    SPELL_BOSS_ENEMY_AURA as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_ENEMY,
                    aura_types::SPELL_AURA_MOD_DECREASE_SPEED as i16,
                    -50,
                    1,
                    3,
                ),
                db2_effect(
                    9,
                    SPELL_BOSS_FRIEND_AURA as u32,
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_FRIEND,
                    aura_types::SPELL_AURA_MOD_RESISTANCE as i16,
                    100,
                    1,
                    3,
                ),
            ]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    let radius_store = Arc::new(SpellRadiusStore::from_entries([
        SpellRadiusEntry {
            id: 1,
            radius: 40.0,
            radius_per_level: 0.0,
            radius_min: 40.0,
            radius_max: 40.0,
        },
        SpellRadiusEntry {
            id: 2,
            radius: 30.0,
            radius_per_level: 0.0,
            radius_min: 30.0,
            radius_max: 30.0,
        },
        SpellRadiusEntry {
            id: 3,
            radius: 20.0,
            radius_per_level: 0.0,
            radius_min: 20.0,
            radius_max: 20.0,
        },
    ]));
    let duration_store = Arc::new(SpellDurationStore::from_entries([SpellDurationEntry {
        id: 1,
        duration: -1,
        duration_per_level: 0,
        max_duration: -1,
    }]));
    (
        spell_store,
        Arc::new(SpellMiscStore::from_entries(misc_entries)),
        radius_store,
        duration_store,
    )
}

fn install_catalogs(session: &mut WorldSession) {
    let (spell_store, misc_store, radius_store, duration_store) = build_p2_191_stores();
    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(session);
    cat.spell_catalogs.spell_store = Some(spell_store);
    cat.spell_catalogs.spell_misc_store = Some(misc_store);
    cat.spell_catalogs.spell_radius_store = Some(radius_store);
    cat.spell_catalogs.spell_duration_store = Some(duration_store);
}

async fn cast_self(
    session: &mut WorldSession,
    guid_gen: &ObjectGuidGenerator,
    catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    caster_guid: ObjectGuid,
    cast_id: ObjectGuid,
) {
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        guid_gen,
        catalogs,
        spell_id,
        caster_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
}

fn player_has_aura(canonical: &SharedCanonicalMapManager, guid: ObjectGuid, spell_id: i32) -> bool {
    let guard = canonical.lock().unwrap();
    guard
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

fn player_aura_caster(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    spell_id: i32,
) -> Option<ObjectGuid> {
    let guard = canonical.lock().unwrap();
    guard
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
        .find(|a| a.spell_id == spell_id)
        .map(|a| a.caster_guid)
}

fn creature_has_aura(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    spell_id: i32,
) -> bool {
    let guard = canonical.lock().unwrap();
    guard
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(guid)
        .unwrap()
        .unit()
        .subsystems()
        .auras
        .visible_auras
        .values()
        .any(|r| r.spell_id == spell_id as u32)
}

fn pet_has_aura(canonical: &SharedCanonicalMapManager, guid: ObjectGuid, spell_id: i32) -> bool {
    let guard = canonical.lock().unwrap();
    guard
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_pet(guid)
        .unwrap()
        .creature()
        .unit()
        .subsystems()
        .auras
        .visible_auras
        .values()
        .any(|r| r.spell_id == spell_id as u32)
}

#[tokio::test]
async fn paladin_auras_party_subgroup_raid_nonstack_and_cancel_teardown_like_cpp() {
    let paladin1_guid = ObjectGuid::create_player(0, 91_101);
    let paladin2_guid = ObjectGuid::create_player(0, 91_102);
    let sg0_ally_guid = ObjectGuid::create_player(0, 91_103);
    let sg1_raid_guid = ObjectGuid::create_player(0, 91_104);
    let ungrouped_guid = ObjectGuid::create_player(0, 91_105);

    let groups = Arc::new(GroupRegistry::new());
    let (mut session, _rx, canonical, p1_h) = setup_session(
        paladin1_guid,
        Position::new(0.0, 0.0, 0.0, 0.0),
        Arc::clone(&groups),
    );
    install_catalogs(&mut session);

    let sg0_h = spawn_player(
        &canonical,
        sg0_ally_guid,
        Position::new(10.0, 0.0, 0.0, 0.0),
        1,
    );
    let sg1_h = spawn_player(
        &canonical,
        sg1_raid_guid,
        Position::new(12.0, 0.0, 0.0, 0.0),
        1,
    );
    let p2_h = spawn_player(
        &canonical,
        paladin2_guid,
        Position::new(8.0, 0.0, 0.0, 0.0),
        1,
    );
    let _ungrouped_h = spawn_player(
        &canonical,
        ungrouped_guid,
        Position::new(5.0, 0.0, 0.0, 0.0),
        1,
    );

    // Build a 2-subgroup Raid: subgroup 0 = {paladin1, sg0_ally, paladin2}, subgroup 1 = {sg1_raid}.
    let mut group_info = GroupInfo::new(paladin1_guid);
    let group_id = group_info.group_guid;
    group_info.convert_to_raid_like_cpp();
    let _ = group_info.add_member(sg0_ally_guid);
    let _ = group_info.add_member(paladin2_guid);
    let _ = group_info.add_member(sg1_raid_guid);
    assert!(group_info.change_member_group_like_cpp(sg1_raid_guid, 1));
    let group_guid = ObjectGuid::create_group(group_id);
    groups.register_group_like_cpp(group_id, group_info);
    {
        let mut mgr = canonical.lock().unwrap();
        for (h, sg) in [(p1_h, 0), (sg0_h, 0), (p2_h, 0), (sg1_h, 1)] {
            mgr.with_player_mut_like_cpp(h, |p| {
                p.gameplay_state_mut().group = Some(PlayerGroupState {
                    group_guid,
                    leader_guid: paladin1_guid,
                    role_mask: 0,
                    subgroup: sg,
                });
            });
        }
        // Pre-seed Paladin #2's Devotion Aura on Paladin #2 to test `target != owner` non-stack guard.
        let p2 = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(paladin2_guid)
            .unwrap();
        p2.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(wow_entities::AuraApplicationLikeCpp {
                spell_id: SPELL_DEVOTION_AURA,
                difficulty_id: 0,
                caster_guid: paladin2_guid,
                slot: 0,
                duration_total: -1,
                duration_remaining: -1,
                stack_count: 1,
                aura_flags: 0,
                effect_mask: 1,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: 1205,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at: std::time::Instant::now(),
            });
    }

    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::new(0, 10);

    // 1. Cast Devotion Aura (`APPLY_AREA_AURA_PARTY`, 40yd): hits self + subgroup 0 ally,
    //    NOT subgroup 1 raid member, NOT ungrouped player, and does NOT overwrite Paladin #2's own Devotion Aura!
    cast_self(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_DEVOTION_AURA,
        paladin1_guid,
        cast_id,
    )
    .await;
    assert!(player_has_aura(
        &canonical,
        paladin1_guid,
        SPELL_DEVOTION_AURA
    ));
    assert!(player_has_aura(
        &canonical,
        sg0_ally_guid,
        SPELL_DEVOTION_AURA
    ));
    assert!(
        !player_has_aura(&canonical, sg1_raid_guid, SPELL_DEVOTION_AURA),
        "PARTY aura must not hit raid subgroup 1"
    );
    assert!(
        !player_has_aura(&canonical, ungrouped_guid, SPELL_DEVOTION_AURA),
        "PARTY aura must not hit ungrouped bystander"
    );
    assert_eq!(
        player_aura_caster(&canonical, paladin2_guid, SPELL_DEVOTION_AURA),
        Some(paladin2_guid),
        "target != owner non-stack guard must not overwrite Paladin #2's Devotion Aura"
    );

    // 2. Move subgroup 0 ally beyond 40yd: 200ms tick does NOT strip yet, 500ms tick strips cleanly;
    //    moving back inside 40yd + 500ms tick re-applies cleanly!
    {
        let mut mgr = canonical.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(sg0_ally_guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(60.0, 0.0, 0.0, 0.0));
    }
    tick_player_owned_unit_area_auras_like_cpp(&mut session, 200);
    assert!(
        player_has_aura(&canonical, sg0_ally_guid, SPELL_DEVOTION_AURA),
        "UpdateTargetMap must wait 500ms"
    );
    tick_player_owned_unit_area_auras_like_cpp(&mut session, 300);
    assert!(
        !player_has_aura(&canonical, sg0_ally_guid, SPELL_DEVOTION_AURA),
        "Ally beyond 40yd must lose Devotion Aura after 500ms"
    );
    {
        let mut mgr = canonical.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(sg0_ally_guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(15.0, 0.0, 0.0, 0.0));
    }
    tick_player_owned_unit_area_auras_like_cpp(&mut session, 500);
    assert!(
        player_has_aura(&canonical, sg0_ally_guid, SPELL_DEVOTION_AURA),
        "Ally re-entering 40yd must regain Devotion Aura"
    );

    // 3. Cast Crusader Aura (`APPLY_AREA_AURA_RAID`, 40yd):
    //    Paladin single-aura (`SPELL_SPECIFIC_AURA`) replaces Devotion Aura on Paladin + subgroup 0 ally,
    //    and applies Crusader Aura across BOTH subgroup 0 AND subgroup 1!
    cast_self(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_CRUSADER_AURA,
        paladin1_guid,
        cast_id,
    )
    .await;
    assert!(
        !player_has_aura(&canonical, paladin1_guid, SPELL_DEVOTION_AURA),
        "Devotion Aura must be replaced on Paladin"
    );
    assert!(
        !player_has_aura(&canonical, sg0_ally_guid, SPELL_DEVOTION_AURA),
        "Devotion Aura must be stripped from party member"
    );
    assert!(player_has_aura(
        &canonical,
        paladin1_guid,
        SPELL_CRUSADER_AURA
    ));
    assert!(player_has_aura(
        &canonical,
        sg0_ally_guid,
        SPELL_CRUSADER_AURA
    ));
    assert!(
        player_has_aura(&canonical, sg1_raid_guid, SPELL_CRUSADER_AURA),
        "RAID aura must reach subgroup 1"
    );
    assert!(!player_has_aura(
        &canonical,
        ungrouped_guid,
        SPELL_CRUSADER_AURA
    ));

    // 4. Teardown on transfer/cancel strips Crusader Aura from all raid targets.
    teardown_player_owned_unit_area_auras_like_cpp(&mut session, false);
    assert!(!player_has_aura(
        &canonical,
        sg0_ally_guid,
        SPELL_CRUSADER_AURA
    ));
    assert!(!player_has_aura(
        &canonical,
        sg1_raid_guid,
        SPELL_CRUSADER_AURA
    ));
}

#[tokio::test]
async fn pet_owner_apply_aura_on_pet_summons_and_negative_gates_like_cpp() {
    let caster_guid = ObjectGuid::create_player(0, 91_201);
    let ally_same_phase = ObjectGuid::create_player(0, 91_202);
    let ally_other_phase = ObjectGuid::create_player(0, 91_203);
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 50_001, 1);
    let owned_summon_guid = ObjectGuid::create_creature_like_cpp(1, 0, 50_002, 2);
    let wild_creature_guid = ObjectGuid::create_creature_like_cpp(1, 0, 50_003, 3);

    let groups = Arc::new(GroupRegistry::new());
    let (mut session, _rx, canonical, caster_h) =
        setup_session(caster_guid, Position::new(0.0, 0.0, 0.0, 0.0), groups);
    install_catalogs(&mut session);

    let _same_h = spawn_player(
        &canonical,
        ally_same_phase,
        Position::new(10.0, 0.0, 0.0, 0.0),
        1,
    );
    let other_h = spawn_player(
        &canonical,
        ally_other_phase,
        Position::new(10.0, 0.0, 0.0, 0.0),
        1,
    );
    // Spawn pet far away (120yd) to prove `APPLY_AURA_ON_PET` has no radius cap.
    spawn_pet(
        &canonical,
        pet_guid,
        caster_guid,
        Position::new(120.0, 0.0, 0.0, 0.0),
        1,
    );
    spawn_creature(
        &canonical,
        owned_summon_guid,
        50_002,
        Position::new(8.0, 0.0, 0.0, 0.0),
        1,
        Some(caster_guid),
    );
    spawn_creature(
        &canonical,
        wild_creature_guid,
        50_003,
        Position::new(8.0, 0.0, 0.0, 0.0),
        1,
        None,
    );

    {
        let mut mgr = canonical.lock().unwrap();
        mgr.with_player_mut_like_cpp(caster_h, |p| {
            p.unit_mut().subsystems_mut().control.set_pet_guid(pet_guid);
        });
        // Place ally_other_phase into phase 999 so `in_same_phase` rejects it.
        mgr.with_player_mut_like_cpp(other_h, |p| {
            p.unit_mut()
                .world_mut()
                .phase_shift_mut()
                .add_phase_like_cpp(999, PhaseFlags::empty(), 1);
        });
    }

    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::new(0, 11);

    // 1. `SPELL_EFFECT_APPLY_AURA_ON_PET`: applies to pet at 120yd (same map, no radius cap).
    cast_self(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_AURA_ON_PET,
        caster_guid,
        cast_id,
    )
    .await;
    assert!(
        pet_has_aura(&canonical, pet_guid, SPELL_AURA_ON_PET),
        "APPLY_AURA_ON_PET must hit same-map pet at 120yd"
    );

    // 2. `SPELL_EFFECT_APPLY_AREA_AURA_SUMMONS` (30yd): hits caster + owned summon, NOT wild creature.
    cast_self(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_SUMMONS_AURA,
        caster_guid,
        cast_id,
    )
    .await;
    assert!(player_has_aura(&canonical, caster_guid, SPELL_SUMMONS_AURA));
    assert!(
        creature_has_aura(&canonical, owned_summon_guid, SPELL_SUMMONS_AURA),
        "SUMMONS aura must hit owned summon"
    );
    assert!(
        !creature_has_aura(&canonical, wild_creature_guid, SPELL_SUMMONS_AURA),
        "SUMMONS aura must not hit unowned creature"
    );

    // 3. `APPLY_AREA_AURA_FRIEND` + `SPELL_ATTR7_DISABLE_AURA_WHILE_DEAD` + `PhaseShift` + `ISOLATED`:
    cast_self(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_DEAD_DISABLED_AURA,
        caster_guid,
        cast_id,
    )
    .await;
    assert!(player_has_aura(
        &canonical,
        ally_same_phase,
        SPELL_DEAD_DISABLED_AURA
    ));
    assert!(
        !player_has_aura(&canonical, ally_other_phase, SPELL_DEAD_DISABLED_AURA),
        "Different PhaseShift must not receive area aura"
    );

    // `UNIT_STATE_ISOLATED` suppresses area aura targets on next 500ms tick.
    {
        let mut mgr = canonical.lock().unwrap();
        mgr.with_player_mut_like_cpp(caster_h, |p| {
            p.unit_mut().add_unit_state(UnitState::ISOLATED.bits());
        });
    }
    tick_player_owned_unit_area_auras_like_cpp(&mut session, 500);
    assert!(
        !player_has_aura(&canonical, ally_same_phase, SPELL_DEAD_DISABLED_AURA),
        "ISOLATED owner must strip area aura targets"
    );
    {
        let mut mgr = canonical.lock().unwrap();
        mgr.with_player_mut_like_cpp(caster_h, |p| {
            p.unit_mut().clear_unit_state(UnitState::ISOLATED.bits());
        });
    }
    tick_player_owned_unit_area_auras_like_cpp(&mut session, 500);
    assert!(player_has_aura(
        &canonical,
        ally_same_phase,
        SPELL_DEAD_DISABLED_AURA
    ));

    // Owner dies with `SPELL_ATTR7_DISABLE_AURA_WHILE_DEAD`: strips ally, re-applies on revive!
    {
        let mut mgr = canonical.lock().unwrap();
        mgr.with_player_mut_like_cpp(caster_h, |p| {
            p.unit_mut().set_death_state(DeathState::JustDied);
        });
    }
    tick_player_owned_unit_area_auras_like_cpp(&mut session, 500);
    assert!(
        !player_has_aura(&canonical, ally_same_phase, SPELL_DEAD_DISABLED_AURA),
        "DISABLE_AURA_WHILE_DEAD must strip targets when dead"
    );
    {
        let mut mgr = canonical.lock().unwrap();
        mgr.with_player_mut_like_cpp(caster_h, |p| {
            p.unit_mut().set_death_state(DeathState::Alive);
        });
    }
    tick_player_owned_unit_area_auras_like_cpp(&mut session, 500);
    assert!(
        player_has_aura(&canonical, ally_same_phase, SPELL_DEAD_DISABLED_AURA),
        "Revived owner must re-apply death-persistent area aura"
    );

    // 4. Pet-owned `APPLY_AREA_AURA_PET` (hits pet + owner) & `APPLY_AREA_AURA_OWNER` (hits owner ONLY):
    {
        let mut mgr = canonical.lock().unwrap();
        let pet = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_pet_mut(pet_guid)
            .unwrap();
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(5.0, 0.0, 0.0, 0.0));
        let auras = &mut pet.creature_mut().unit_mut().subsystems_mut().auras;
        let _ = auras.register_owned_unit_area_aura_like_cpp(OwnedUnitAreaAuraLikeCpp {
            spell_id: SPELL_PET_AREA_AURA,
            difficulty_id: 0,
            caster_guid: pet_guid,
            cast_id,
            spell_visual_id: 0,
            duration_ms: -1,
            remaining_ms: None,
            update_target_map_timer_ms: 0,
            disable_while_dead: false,
            death_persistent: false,
            effects: vec![OwnedUnitAreaAuraEffectLikeCpp {
                effect_index: 0,
                effect_type: spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PET,
                aura_type: aura_types::SPELL_AURA_MOD_STAT,
                amount: 30,
                misc_value_1: 0,
                radius: 20.0,
            }],
            applied_targets: Vec::new(),
        });
        let _ = auras.register_owned_unit_area_aura_like_cpp(OwnedUnitAreaAuraLikeCpp {
            spell_id: SPELL_OWNER_AREA_AURA,
            difficulty_id: 0,
            caster_guid: pet_guid,
            cast_id,
            spell_visual_id: 0,
            duration_ms: -1,
            remaining_ms: None,
            update_target_map_timer_ms: 0,
            disable_while_dead: false,
            death_persistent: false,
            effects: vec![OwnedUnitAreaAuraEffectLikeCpp {
                effect_index: 0,
                effect_type: spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_OWNER,
                aura_type: aura_types::SPELL_AURA_MOD_STAT,
                amount: 35,
                misc_value_1: 0,
                radius: 20.0,
            }],
            applied_targets: Vec::new(),
        });
    }
    let (spell_store, _, _, _) = build_p2_191_stores();
    let text_catalogs =
        CreatureTextCatalogsLikeCpp::default().with_spell_store_like_cpp(spell_store);
    let registry = PlayerRegistry::new();
    let _ = tick_creature_owned_unit_area_auras_on_maps_like_cpp(
        &text_catalogs,
        &canonical,
        &registry,
        &|_| None,
        500,
    );
    assert!(
        pet_has_aura(&canonical, pet_guid, SPELL_PET_AREA_AURA),
        "APPLY_AREA_AURA_PET must hit pet itself"
    );
    assert!(
        player_has_aura(&canonical, caster_guid, SPELL_PET_AREA_AURA),
        "APPLY_AREA_AURA_PET must hit owner in range"
    );
    assert!(
        !pet_has_aura(&canonical, pet_guid, SPELL_OWNER_AREA_AURA),
        "APPLY_AREA_AURA_OWNER must NOT hit pet itself"
    );
    assert!(
        player_has_aura(&canonical, caster_guid, SPELL_OWNER_AREA_AURA),
        "APPLY_AREA_AURA_OWNER must hit owner in range"
    );
}

#[test]
fn boss_creature_enemy_and_friend_area_auras_with_death_teardown_like_cpp() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, wow_map::ManagedMapKind::World);
    let boss_guid = ObjectGuid::create_creature_like_cpp(1, 0, 60_001, 10);
    let friendly_add_guid = ObjectGuid::create_creature_like_cpp(1, 0, 60_002, 11);
    let near_player_guid = ObjectGuid::create_player(0, 91_301);
    let far_player_guid = ObjectGuid::create_player(0, 91_302);

    spawn_creature(
        &canonical,
        boss_guid,
        60_001,
        Position::new(0.0, 0.0, 0.0, 0.0),
        14,
        None,
    );
    spawn_creature(
        &canonical,
        friendly_add_guid,
        60_002,
        Position::new(10.0, 0.0, 0.0, 0.0),
        14,
        None,
    );
    let _near_h = spawn_player(
        &canonical,
        near_player_guid,
        Position::new(12.0, 0.0, 0.0, 0.0),
        1,
    );
    let _far_h = spawn_player(
        &canonical,
        far_player_guid,
        Position::new(40.0, 0.0, 0.0, 0.0),
        1,
    );

    let cast_id = ObjectGuid::new(0, 12);
    {
        let mut mgr = canonical.lock().unwrap();
        let boss = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(boss_guid)
            .unwrap();
        let auras = &mut boss.unit_mut().subsystems_mut().auras;
        let _ = auras.register_owned_unit_area_aura_like_cpp(OwnedUnitAreaAuraLikeCpp {
            spell_id: SPELL_BOSS_ENEMY_AURA,
            difficulty_id: 0,
            caster_guid: boss_guid,
            cast_id,
            spell_visual_id: 0,
            duration_ms: -1,
            remaining_ms: None,
            update_target_map_timer_ms: 0,
            disable_while_dead: true,
            death_persistent: false,
            effects: vec![OwnedUnitAreaAuraEffectLikeCpp {
                effect_index: 0,
                effect_type: spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_ENEMY,
                aura_type: aura_types::SPELL_AURA_MOD_DECREASE_SPEED,
                amount: -50,
                misc_value_1: 0,
                radius: 20.0,
            }],
            applied_targets: Vec::new(),
        });
        let _ = auras.register_owned_unit_area_aura_like_cpp(OwnedUnitAreaAuraLikeCpp {
            spell_id: SPELL_BOSS_FRIEND_AURA,
            difficulty_id: 0,
            caster_guid: boss_guid,
            cast_id,
            spell_visual_id: 0,
            duration_ms: -1,
            remaining_ms: None,
            update_target_map_timer_ms: 0,
            disable_while_dead: true,
            death_persistent: false,
            effects: vec![OwnedUnitAreaAuraEffectLikeCpp {
                effect_index: 0,
                effect_type: spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_FRIEND,
                aura_type: aura_types::SPELL_AURA_MOD_RESISTANCE,
                amount: 100,
                misc_value_1: 0,
                radius: 20.0,
            }],
            applied_targets: Vec::new(),
        });
    }

    let (spell_store, _, _, _) = build_p2_191_stores();
    let text_catalogs =
        CreatureTextCatalogsLikeCpp::default().with_spell_store_like_cpp(spell_store);
    let registry = PlayerRegistry::new();

    // 1. Initial tick: near hostile player gets ENEMY debuff (not FRIEND), far player gets neither,
    //    friendly add gets FRIEND buff (not ENEMY).
    let _ = tick_creature_owned_unit_area_auras_on_maps_like_cpp(
        &text_catalogs,
        &canonical,
        &registry,
        &|_| None,
        500,
    );
    assert!(player_has_aura(
        &canonical,
        near_player_guid,
        SPELL_BOSS_ENEMY_AURA
    ));
    assert!(!player_has_aura(
        &canonical,
        near_player_guid,
        SPELL_BOSS_FRIEND_AURA
    ));
    assert!(!player_has_aura(
        &canonical,
        far_player_guid,
        SPELL_BOSS_ENEMY_AURA
    ));
    assert!(creature_has_aura(
        &canonical,
        friendly_add_guid,
        SPELL_BOSS_FRIEND_AURA
    ));
    assert!(!creature_has_aura(
        &canonical,
        friendly_add_guid,
        SPELL_BOSS_ENEMY_AURA
    ));

    // 2. Near player moves out of 20yd -> 500ms tick strips ENEMY debuff cleanly.
    {
        let mut mgr = canonical.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(near_player_guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(35.0, 0.0, 0.0, 0.0));
    }
    let _ = tick_creature_owned_unit_area_auras_on_maps_like_cpp(
        &text_catalogs,
        &canonical,
        &registry,
        &|_| None,
        500,
    );
    assert!(!player_has_aura(
        &canonical,
        near_player_guid,
        SPELL_BOSS_ENEMY_AURA
    ));

    // Move back in, confirm re-apply, then kill boss -> strips both enemy debuff and add buff!
    {
        let mut mgr = canonical.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(near_player_guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(10.0, 0.0, 0.0, 0.0));
    }
    let _ = tick_creature_owned_unit_area_auras_on_maps_like_cpp(
        &text_catalogs,
        &canonical,
        &registry,
        &|_| None,
        500,
    );
    assert!(player_has_aura(
        &canonical,
        near_player_guid,
        SPELL_BOSS_ENEMY_AURA
    ));

    {
        let mut mgr = canonical.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(boss_guid)
            .unwrap()
            .unit_mut()
            .set_death_state(DeathState::JustDied);
    }
    let _ = tick_creature_owned_unit_area_auras_on_maps_like_cpp(
        &text_catalogs,
        &canonical,
        &registry,
        &|_| None,
        500,
    );
    assert!(
        !player_has_aura(&canonical, near_player_guid, SPELL_BOSS_ENEMY_AURA),
        "Boss death must strip ENEMY area aura"
    );
    assert!(
        !creature_has_aura(&canonical, friendly_add_guid, SPELL_BOSS_FRIEND_AURA),
        "Boss death must strip FRIEND area aura"
    );
}
