// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.192 integration tests:
//! - Live Shaman Totems & `SummonProperties.db2` Summon Dispatch (`SPELL_EFFECT_SUMMON = 28`,
//!   `SpellEffects.cpp:1807-1960`, `Totem.cpp:29-168`).
//! - `SMSG_TOTEM_CREATED` (`0x26c8`) strictly BEFORE `SMSG_UPDATE_OBJECT` (`CreateObject`),
//!   racial `spell_totem_model_store` display ID, `UnitDataValues::{summoned_by, created_by,
//!   created_by_spell}`, passive `Totem::InitSummon` party aura via P2.191, same-slot replacement,
//!   and `CMSG_TOTEM_DESTROYED` aura/slot/visibility cleanup.
//! - Active `TotemAI::UpdateAI` (`TotemAI.cpp:41-83`): nearest-hostile acquisition within
//!   `SpellRange.db2`, cooldown cadence, re-targeting after victim death, duration expiry, and
//!   owner-death teardown (`Totem::Update`).
//! - `Totemic Recall` (`SPELL_EFFECT_DESTROY_ALL_TOTEMS = 110`, `SpellEffects.cpp:4271-4306`) mana
//!   refund via spell `39104`, multi-summon `MiscValueB = 64` (`num_summons = damage`), and
//!   `Totem::IsImmunedToSpellEffect` (`Totem.cpp:145-168`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, PowerType, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{aura_types, spell_effect_types};
use wow_data::{
    CreatureTemplateLifecycleRecordLikeCpp, CreatureTemplateLifecycleStoreLikeCpp,
    EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesEntry, SpellCastTimesStore,
    SpellCastingRequirementsStore, SpellCategoriesStore, SpellCooldownsStore, SpellDurationEntry,
    SpellDurationStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellEffectInfo, SpellInfo,
    SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerCostInfoLikeCpp,
    SpellPowerDifficultyStore, SpellPowerEntry, SpellPowerStore, SpellRadiusEntry,
    SpellRadiusStore, SpellRangeEntry, SpellRangeStore, SpellShapeshiftStore, SpellStore,
    SpellTotemModelRowLikeCpp, SpellTotemModelStoreLikeCpp, SummonPropertiesEntry,
    SummonPropertiesStore,
};
use wow_entities::{
    Creature, MAX_CREATURE_SPELLS, MapObjectRecord, Player, PlayerGroupState, SpellCastMetadata,
    TotemType, UNIT_MASK_GUARDIAN, UNIT_MASK_MINION, UNIT_MASK_SUMMON, UNIT_SUMMON_SLOT_TOTEM,
};
use wow_map::{ManagedMapKind, MapKey};
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_social::group::{GroupInfo, GroupRegistry, PendingInvites};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager, WorldSession,
};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_creature::{CreatureTextCatalogsLikeCpp, tick_live_totems_on_maps_like_cpp};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    SPELL_TOTEMIC_RECALL_ENERGIZE_LIKE_CPP, SUMMON_CATEGORY_WILD_LIKE_CPP,
    SUMMON_TITLE_GUARDIAN_LIKE_CPP, SUMMON_TITLE_TOTEM_LIKE_CPP,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    totem_is_immuned_to_spell_effect_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const SPELL_STRENGTH_OF_EARTH_TOTEM: i32 = 8_075;
const SPELL_STRENGTH_OF_EARTH_AURA: i32 = 8_076;
const SPELL_STONESKIN_TOTEM: i32 = 8_071;
const SPELL_STONESKIN_AURA: i32 = 8_072;
const SPELL_SEARING_TOTEM: i32 = 3_599;
const SPELL_SEARING_BOLT: i32 = 3_606;
const SPELL_TOTEMIC_RECALL: i32 = 36_936;
const SPELL_MIRROR_IMAGE: i32 = 55_342;
const SPELL_POSITIVE_HEAL: i32 = 91_401;
const SPELL_FEAR_TEST: i32 = 91_402;
const SPELL_DOT_TEST: i32 = 91_403;
const SPELL_LEECH_TEST: i32 = 91_404;
const SPELL_TRANSFORM_TEST: i32 = 91_405;
const SPELL_DIRECT_NUKE_TEST: i32 = 91_406;

const ENTRY_STRENGTH_OF_EARTH_TOTEM: u32 = 5_874;
const ENTRY_STONESKIN_TOTEM: u32 = 5_873;
const ENTRY_SEARING_TOTEM: u32 = 2_523;
const ENTRY_MIRROR_IMAGE: u32 = 31_216;
const SUMMON_PROP_FIRE_TOTEM: u32 = 81;
const SUMMON_PROP_EARTH_TOTEM: u32 = 82;
const SUMMON_PROP_MIRROR_IMAGE: u32 = 64;
const TAUREN_RACE_ID: u8 = 6;
const TAUREN_EARTH_TOTEM_DISPLAY: u32 = 30_758;

struct P2192Stores {
    spell: Arc<SpellStore>,
    misc: Arc<SpellMiscStore>,
    duration: Arc<SpellDurationStore>,
    radius: Arc<SpellRadiusStore>,
    range: Arc<SpellRangeStore>,
    summon_props: Arc<SummonPropertiesStore>,
    templates: Arc<CreatureTemplateLifecycleStoreLikeCpp>,
    totem_models: Arc<SpellTotemModelStoreLikeCpp>,
}

fn spawn_player(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    pos: Position,
    faction: u32,
    race: u8,
) -> wow_map::PlayerHandle {
    let mut player = Player::new(Some(1), false);
    let u = player.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(80);
    u.set_race(race);
    u.set_max_health(10_000);
    u.set_health(10_000);
    u.set_max_power(PowerType::Mana, 2_000);
    u.set_power(PowerType::Mana, 1_000);
    u.set_death_state(DeathState::Alive);
    u.set_faction(faction);
    u.world_mut().object_mut().add_to_world();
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
    max_hp: u64,
) {
    let mut creature = Creature::new(false);
    let u = creature.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().object_mut().set_entry(entry);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(80);
    u.set_max_health(max_hp);
    u.set_health(max_hp);
    u.set_death_state(DeathState::Alive);
    u.set_faction(faction);
    u.world_mut().object_mut().add_to_world();
    let mut guard = canonical.lock().unwrap();
    guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

#[allow(clippy::too_many_arguments)]
fn db2_effect(
    id: u32,
    sid: i32,
    effect: u32,
    aura: i32,
    bp: i32,
    m1: i32,
    m2: i32,
    r: u32,
    t1: u32,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id: sid as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: aura as i16,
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
        effect_misc_value: [m1, m2],
        effect_radius_index: [r, 0],
        effect_spell_class_mask: [0; 4],
        implicit_target: [t1 as i16, 0],
    }
}

#[allow(clippy::too_many_arguments)]
fn make_spell_info(
    sid: i32,
    ct: u32,
    effect: u32,
    aura: i32,
    bp: i32,
    m1: i32,
    m2: i32,
    r: u32,
    t1: u32,
    mana: i32,
) -> SpellInfo {
    let power_costs = if mana > 0 {
        vec![SpellPowerCostInfoLikeCpp {
            order_index: 0,
            power_type: 0,
            mana_cost: mana,
            mana_cost_per_level: 0,
            mana_per_second: 0,
            power_cost_pct: 0.0,
            power_cost_max_pct: 0.0,
            power_pct_per_second: 0.0,
            required_aura_spell_id: 0,
            optional_cost: 0,
        }]
    } else {
        Vec::new()
    };
    SpellInfo {
        spell_id: sid,
        cast_time_ms: ct,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: effect,
        effect_base_points: bp,
        effect_bonus_coefficient: 0.0,
        aura_type: (aura != 0).then_some(aura),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs,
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
            effect_misc_value_1: m1,
            effect_misc_value_2: m2,
            effect_trigger_spell: 0,
            effect_radius_index_1: r,
            position_facing: 0.0,
            chain_targets: 0,
            implicit_target_1: t1,
            implicit_target_2: 0,
            polarity_metadata: None,
        }],
    }
}

fn build_stores() -> P2192Stores {
    let specs: &[(
        i32,
        u16,
        u16,
        u8,
        u32,
        u32,
        i32,
        i32,
        i32,
        i32,
        u32,
        u32,
        i32,
    )] = &[
        (
            SPELL_STRENGTH_OF_EARTH_TOTEM,
            1,
            0,
            8,
            0,
            spell_effect_types::SPELL_EFFECT_SUMMON,
            0,
            5,
            ENTRY_STRENGTH_OF_EARTH_TOTEM as i32,
            SUMMON_PROP_EARTH_TOTEM as i32,
            0,
            1,
            200,
        ),
        (
            SPELL_STONESKIN_TOTEM,
            1,
            0,
            8,
            0,
            spell_effect_types::SPELL_EFFECT_SUMMON,
            0,
            5,
            ENTRY_STONESKIN_TOTEM as i32,
            SUMMON_PROP_EARTH_TOTEM as i32,
            0,
            1,
            180,
        ),
        (
            SPELL_SEARING_TOTEM,
            2,
            0,
            4,
            0,
            spell_effect_types::SPELL_EFFECT_SUMMON,
            0,
            5,
            ENTRY_SEARING_TOTEM as i32,
            SUMMON_PROP_FIRE_TOTEM as i32,
            0,
            1,
            120,
        ),
        (
            SPELL_STRENGTH_OF_EARTH_AURA,
            1,
            0,
            8,
            0,
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY,
            aura_types::SPELL_AURA_MOD_STAT,
            155,
            0,
            0,
            1,
            1,
            0,
        ),
        (
            SPELL_STONESKIN_AURA,
            1,
            0,
            8,
            0,
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY,
            aura_types::SPELL_AURA_MOD_RESISTANCE,
            1_150,
            1,
            0,
            1,
            1,
            0,
        ),
        (
            SPELL_SEARING_BOLT,
            0,
            1,
            4,
            2_200,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            60,
            0,
            0,
            0,
            6,
            0,
        ),
        (
            SPELL_TOTEMIC_RECALL,
            0,
            0,
            8,
            0,
            spell_effect_types::SPELL_EFFECT_DESTROY_ALL_TOTEMS,
            0,
            25,
            0,
            0,
            0,
            1,
            0,
        ),
        (
            SPELL_MIRROR_IMAGE,
            2,
            0,
            64,
            0,
            spell_effect_types::SPELL_EFFECT_SUMMON,
            0,
            3,
            ENTRY_MIRROR_IMAGE as i32,
            SUMMON_PROP_MIRROR_IMAGE as i32,
            0,
            1,
            0,
        ),
        (
            SPELL_POSITIVE_HEAL,
            0,
            0,
            2,
            0,
            spell_effect_types::SPELL_EFFECT_HEAL,
            0,
            50,
            0,
            0,
            0,
            21,
            0,
        ),
        (
            SPELL_FEAR_TEST,
            2,
            0,
            32,
            0,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_MOD_FEAR,
            0,
            0,
            0,
            0,
            6,
            0,
        ),
        (
            SPELL_DOT_TEST,
            2,
            0,
            32,
            0,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_PERIODIC_DAMAGE,
            10,
            0,
            0,
            0,
            6,
            0,
        ),
        (
            SPELL_LEECH_TEST,
            2,
            0,
            32,
            0,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_PERIODIC_LEECH,
            10,
            0,
            0,
            0,
            6,
            0,
        ),
        (
            SPELL_TRANSFORM_TEST,
            2,
            0,
            64,
            0,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_TRANSFORM,
            0,
            0,
            0,
            0,
            6,
            0,
        ),
        (
            SPELL_DIRECT_NUKE_TEST,
            0,
            0,
            4,
            0,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            1,
            0,
            0,
            0,
            6,
            0,
        ),
    ];
    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|s| (s.0 as u32, 0u8)),
    );
    let (mut misc_entries, mut eff_entries, mut power_entries) =
        (Vec::new(), Vec::new(), Vec::new());
    for (idx, &(sid, dur_idx, rng_idx, school, ct_ms, eff, aura, bp, m1, m2, r_idx, t1, mana)) in
        specs.iter().enumerate()
    {
        let row_id = (idx + 1) as u32;
        base.insert(
            sid,
            make_spell_info(sid, ct_ms, eff, aura, bp, m1, m2, r_idx, t1, mana),
        );
        misc_entries.push(SpellMiscEntry {
            id: row_id,
            spell_id: sid as u32,
            casting_time_index: u16::from(ct_ms > 0),
            duration_index: dur_idx,
            range_index: rng_idx,
            school_mask: school,
            ..Default::default()
        });
        eff_entries.push(db2_effect(row_id, sid, eff, aura, bp, m1, m2, r_idx, t1));
        if mana > 0 {
            power_entries.push(SpellPowerEntry {
                id: row_id,
                order_index: 0,
                mana_cost: mana,
                mana_cost_per_level: 0,
                mana_per_second: 0,
                power_display_id: 0,
                alt_power_bar_id: 0,
                power_cost_pct: 0.0,
                power_cost_max_pct: 0.0,
                power_pct_per_second: 0.0,
                power_type: 0,
                required_aura_spell_id: 0,
                optional_cost: 0,
                spell_id: sid as u32,
            });
        }
    }
    let spell = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries(misc_entries.clone()),
            SpellEffectDb2Store::from_entries(eff_entries),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([SpellCastTimesEntry {
                id: 1,
                base: 2_200,
                per_level: 0,
                minimum: 2_200,
            }]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries(power_entries),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    let duration = Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: 1,
            duration: 120_000,
            duration_per_level: 0,
            max_duration: 120_000,
        },
        SpellDurationEntry {
            id: 2,
            duration: 10_000,
            duration_per_level: 0,
            max_duration: 10_000,
        },
    ]));
    let radius = Arc::new(SpellRadiusStore::from_entries([SpellRadiusEntry {
        id: 1,
        radius: 30.0,
        radius_per_level: 0.0,
        radius_min: 30.0,
        radius_max: 30.0,
    }]));
    let range = Arc::new(SpellRangeStore::from_entries([SpellRangeEntry {
        id: 1,
        display_name: "Short".into(),
        display_name_short: "20yd".into(),
        flags: 0,
        range_min: [0.0, 0.0],
        range_max: [20.0, 20.0],
    }]));
    let summon_props = Arc::new(SummonPropertiesStore::from_entries([
        SummonPropertiesEntry {
            id: SUMMON_PROP_FIRE_TOTEM,
            control: SUMMON_CATEGORY_WILD_LIKE_CPP,
            faction: 0,
            title: SUMMON_TITLE_TOTEM_LIKE_CPP,
            slot: 1,
            flags: [0, 0],
        },
        SummonPropertiesEntry {
            id: SUMMON_PROP_EARTH_TOTEM,
            control: SUMMON_CATEGORY_WILD_LIKE_CPP,
            faction: 0,
            title: SUMMON_TITLE_TOTEM_LIKE_CPP,
            slot: 2,
            flags: [0, 0],
        },
        SummonPropertiesEntry {
            id: SUMMON_PROP_MIRROR_IMAGE,
            control: SUMMON_CATEGORY_WILD_LIKE_CPP,
            faction: 0,
            title: SUMMON_TITLE_GUARDIAN_LIKE_CPP,
            slot: 0,
            flags: [0, 0],
        },
    ]));
    let mk_spells = |s0: i32| {
        let mut a = [0u32; MAX_CREATURE_SPELLS];
        a[0] = s0 as u32;
        a
    };
    let templates = Arc::new(CreatureTemplateLifecycleStoreLikeCpp::from_templates([
        CreatureTemplateLifecycleRecordLikeCpp {
            entry: ENTRY_STRENGTH_OF_EARTH_TOTEM,
            spells: mk_spells(SPELL_STRENGTH_OF_EARTH_AURA),
            ..Default::default()
        },
        CreatureTemplateLifecycleRecordLikeCpp {
            entry: ENTRY_STONESKIN_TOTEM,
            spells: mk_spells(SPELL_STONESKIN_AURA),
            ..Default::default()
        },
        CreatureTemplateLifecycleRecordLikeCpp {
            entry: ENTRY_SEARING_TOTEM,
            spells: mk_spells(SPELL_SEARING_BOLT),
            ..Default::default()
        },
        CreatureTemplateLifecycleRecordLikeCpp {
            entry: ENTRY_MIRROR_IMAGE,
            ..Default::default()
        },
    ]));
    let totem_models = Arc::new(
        SpellTotemModelStoreLikeCpp::from_rows_like_cpp(
            [SpellTotemModelRowLikeCpp {
                spell_id: SPELL_STRENGTH_OF_EARTH_TOTEM as u32,
                race_id: TAUREN_RACE_ID,
                display_id: TAUREN_EARTH_TOTEM_DISPLAY,
            }],
            |_| true,
            |_| true,
            |_| true,
        )
        .store,
    );
    P2192Stores {
        spell,
        misc: Arc::new(SpellMiscStore::from_entries(misc_entries)),
        duration,
        radius,
        range,
        summon_props,
        templates,
        totem_models,
    }
}

fn setup_shaman_session(
    player_guid: ObjectGuid,
    pos: Position,
    groups: Arc<GroupRegistry>,
    registry: Arc<PlayerRegistry>,
    stores: &P2192Stores,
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
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let handle = spawn_player(&canonical, player_guid, pos, 1, TAUREN_RACE_ID);
    let (send_tx, send_rx) = flume::bounded(256);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        1,
        "Shaman".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_player_registry(registry);
    session.set_group_registry(groups, Arc::new(PendingInvites::new()));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);
    wow_world::install_summon_properties_store_like_cpp(
        &mut session,
        Arc::clone(&stores.summon_props),
    );
    session.set_creature_template_lifecycle_store_like_cpp(Arc::clone(&stores.templates));
    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
    cat.spell_catalogs.spell_store = Some(Arc::clone(&stores.spell));
    cat.spell_catalogs.spell_misc_store = Some(Arc::clone(&stores.misc));
    cat.spell_catalogs.spell_duration_store = Some(Arc::clone(&stores.duration));
    cat.spell_catalogs.spell_radius_store = Some(Arc::clone(&stores.radius));
    cat.spell_catalogs.spell_range_store = Some(Arc::clone(&stores.range));
    cat.spell_catalogs
        .set_spell_totem_model_store(Arc::clone(&stores.totem_models));
    (session, send_rx, canonical, handle)
}

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    while let Ok(pkt) = rx.try_recv() {
        out.push(pkt);
    }
    out
}

fn packet_opcode(bytes: &[u8]) -> u16 {
    if bytes.len() >= 2 {
        u16::from_le_bytes([bytes[0], bytes[1]])
    } else {
        0
    }
}

fn player_has_aura(canonical: &SharedCanonicalMapManager, guid: ObjectGuid, spell_id: i32) -> bool {
    let guard = canonical.lock().unwrap();
    let Some(p) = guard.find_map(0, 0).unwrap().map().get_typed_player(guid) else {
        return false;
    };
    let auras = &p.unit().subsystems().auras;
    auras
        .runtime_applications_like_cpp()
        .values()
        .any(|a| a.spell_id == spell_id)
        || auras
            .visible_auras
            .values()
            .any(|r| r.spell_id == spell_id as u32)
}

fn player_slot(canonical: &SharedCanonicalMapManager, guid: ObjectGuid, slot: usize) -> ObjectGuid {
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
        .control
        .summon_slots[slot]
}

async fn cast_spell(session: &mut WorldSession, spell_id: i32, target_guid: ObjectGuid) {
    let catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        &item_gen,
        &catalogs,
        spell_id,
        target_guid,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: target_guid,
            ..SpellTargetData::default()
        },
        SpellCastMetadata {
            from_client: false,
            trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
            ..SpellCastMetadata::default()
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn passive_shaman_totem_packet_order_racial_model_party_aura_replacement_and_destroy_like_cpp()
 {
    let stores = build_stores();
    let registry = Arc::new(PlayerRegistry::new());
    let group_registry = Arc::new(GroupRegistry::new());
    let (shaman_guid, ally_guid) = (
        ObjectGuid::create_player(0, 501),
        ObjectGuid::create_player(0, 502),
    );
    let (mut session, rx, canonical, shaman_handle) = setup_shaman_session(
        shaman_guid,
        Position::new(0.0, 0.0, 0.0, 0.0),
        Arc::clone(&group_registry),
        Arc::clone(&registry),
        &stores,
    );
    let ally_handle = spawn_player(
        &canonical,
        ally_guid,
        Position::new(10.0, 0.0, 0.0, 0.0),
        1,
        1,
    );

    let mut group_info = GroupInfo::new(shaman_guid);
    let group_id = group_info.group_guid;
    let _ = group_info.add_member(ally_guid);
    let group_guid = ObjectGuid::create_group(group_id);
    group_registry.register_group_like_cpp(group_id, group_info);
    {
        let mut mgr = canonical.lock().unwrap();
        for h in [shaman_handle, ally_handle] {
            mgr.with_player_mut_like_cpp(h, |p| {
                p.gameplay_state_mut().group = Some(PlayerGroupState {
                    group_guid,
                    leader_guid: shaman_guid,
                    role_mask: 0,
                    subgroup: 0,
                });
            });
        }
    }
    let _ = drain_packets(&rx);

    // 1. Summon Strength of Earth Totem (Earth slot 2 -> client slot 1); SMSG_TOTEM_CREATED MUST precede CreateObject.
    cast_spell(&mut session, SPELL_STRENGTH_OF_EARTH_TOTEM, shaman_guid).await;
    let packets = drain_packets(&rx);
    let created_pos = packets
        .iter()
        .position(|b| packet_opcode(b) == ServerOpcodes::TotemCreated as u16)
        .expect("TotemCreated");
    let update_pos = packets
        .iter()
        .rposition(|b| packet_opcode(b) == ServerOpcodes::UpdateObject as u16)
        .expect("UpdateObject");
    assert!(
        created_pos < update_pos,
        "Totem.cpp:55 requires SMSG_TOTEM_CREATED before UpdateObject"
    );

    let mut created_pkt = WorldPacket::from_bytes(&packets[created_pos]);
    assert_eq!(
        created_pkt.read_uint16().unwrap(),
        ServerOpcodes::TotemCreated as u16
    );
    assert_eq!(created_pkt.read_uint8().unwrap(), 1);
    let totem_1_guid = created_pkt.read_packed_guid().unwrap();
    assert_eq!(created_pkt.read_int32().unwrap(), 120_000);
    assert_eq!(
        created_pkt.read_int32().unwrap(),
        SPELL_STRENGTH_OF_EARTH_TOTEM
    );
    assert_eq!(created_pkt.read_float().unwrap(), 1.0);
    assert!(!created_pkt.read_bit().unwrap());

    {
        let guard = canonical.lock().unwrap();
        let totem = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(totem_1_guid)
            .expect("totem 1");
        assert!(totem.is_totem_unit_type_like_cpp());
        assert_eq!(
            totem.unit().data().display_id,
            TAUREN_EARTH_TOTEM_DISPLAY as i32
        );
        assert_eq!(totem.max_health(), 5);
        assert_eq!(totem.unit().data().summoned_by, shaman_guid);
        assert_eq!(totem.unit().data().created_by, shaman_guid);
        assert_eq!(
            totem.unit().data().created_by_spell,
            SPELL_STRENGTH_OF_EARTH_TOTEM
        );
        let rt = totem
            .runtime_like_cpp()
            .totem_runtime_like_cpp
            .expect("totem runtime");
        assert_eq!(rt.totem_type, TotemType::Passive);
        assert_eq!(rt.slot_index, UNIT_SUMMON_SLOT_TOTEM + 1);
    }
    assert_eq!(
        player_slot(&canonical, shaman_guid, UNIT_SUMMON_SLOT_TOTEM + 1),
        totem_1_guid
    );
    assert!(player_has_aura(
        &canonical,
        shaman_guid,
        SPELL_STRENGTH_OF_EARTH_AURA
    ));
    assert!(player_has_aura(
        &canonical,
        ally_guid,
        SPELL_STRENGTH_OF_EARTH_AURA
    ));

    // 2. Same-slot replacement: Stoneskin Totem (Earth slot 2) replaces totem 1 & strips 8076.
    cast_spell(&mut session, SPELL_STONESKIN_TOTEM, shaman_guid).await;
    let packets = drain_packets(&rx);
    let mut c2 = WorldPacket::from_bytes(
        packets
            .iter()
            .find(|b| packet_opcode(b) == ServerOpcodes::TotemCreated as u16)
            .expect("second TotemCreated"),
    );
    let _ = c2.read_uint16().unwrap();
    assert_eq!(c2.read_uint8().unwrap(), 1);
    let totem_2_guid = c2.read_packed_guid().unwrap();
    assert_ne!(totem_2_guid, totem_1_guid);
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert!(map.get_typed_creature(totem_1_guid).is_none());
        assert!(map.get_typed_creature(totem_2_guid).is_some());
    }
    assert!(!player_has_aura(
        &canonical,
        shaman_guid,
        SPELL_STRENGTH_OF_EARTH_AURA
    ));
    assert!(!player_has_aura(
        &canonical,
        ally_guid,
        SPELL_STRENGTH_OF_EARTH_AURA
    ));
    assert!(player_has_aura(
        &canonical,
        shaman_guid,
        SPELL_STONESKIN_AURA
    ));
    assert!(player_has_aura(&canonical, ally_guid, SPELL_STONESKIN_AURA));

    // 3. CMSG_TOTEM_DESTROYED strips party aura, clears slot, removes from map, emits out-of-range.
    let mut destroy_pkt = WorldPacket::new_empty();
    destroy_pkt.write_uint8(1);
    destroy_pkt.write_packed_guid(&totem_2_guid);
    let destroy_pkt = WorldPacket::from_bytes(&destroy_pkt.into_data());
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::TotemDestroyed)
        .expect("handler");
    (entry.handler)(
        &mut session,
        &SessionHandlerCatalogsLikeCpp::default(),
        destroy_pkt,
    )
    .await;

    let destroy_out = drain_packets(&rx);
    assert!(
        destroy_out
            .iter()
            .any(|b| packet_opcode(b) == ServerOpcodes::AuraUpdate as u16)
    );
    assert!(
        destroy_out
            .iter()
            .any(|b| packet_opcode(b) == ServerOpcodes::UpdateObject as u16)
    );
    assert!(!player_has_aura(
        &canonical,
        shaman_guid,
        SPELL_STONESKIN_AURA
    ));
    assert!(!player_has_aura(
        &canonical,
        ally_guid,
        SPELL_STONESKIN_AURA
    ));
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(totem_2_guid)
            .is_none()
    );
    assert_eq!(
        player_slot(&canonical, shaman_guid, UNIT_SUMMON_SLOT_TOTEM + 1),
        ObjectGuid::EMPTY
    );
}

#[tokio::test]
async fn active_searing_totem_ai_target_acquisition_retarg_duration_expiry_and_owner_death_like_cpp()
 {
    let stores = build_stores();
    let registry = Arc::new(PlayerRegistry::new());
    let group_registry = Arc::new(GroupRegistry::new());
    let shaman_guid = ObjectGuid::create_player(0, 601);
    let (mut session, rx, canonical, shaman_handle) = setup_shaman_session(
        shaman_guid,
        Position::new(0.0, 0.0, 0.0, 0.0),
        Arc::clone(&group_registry),
        Arc::clone(&registry),
        &stores,
    );
    let (pkt_tx, pkt_rx) = flume::bounded(64);
    let (cmd_tx, _cmd_rx) = flume::bounded(8);
    let (phase_tx, _phase_rx) = flume::bounded(8);
    registry.register_or_replace(
        shaman_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "Shaman",
                601,
                0,
                0,
                TAUREN_RACE_ID,
                7,
                0,
                2,
                "enUS",
                Some(shaman_handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: Position::new(0.0, 0.0, 0.0, 0.0),
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: pkt_tx.clone(),
            realm_send_tx: pkt_tx,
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

    let near_mob = ObjectGuid::create_creature_like_cpp(0, 0, 9_001, 1);
    let mid_mob = ObjectGuid::create_creature_like_cpp(0, 0, 9_002, 2);
    let far_mob = ObjectGuid::create_creature_like_cpp(0, 0, 9_003, 3);
    let friendly_npc = ObjectGuid::create_creature_like_cpp(0, 0, 9_004, 4);
    spawn_creature(
        &canonical,
        near_mob,
        9_001,
        Position::new(10.0, 0.0, 0.0, 0.0),
        14,
        100,
    );
    spawn_creature(
        &canonical,
        mid_mob,
        9_002,
        Position::new(15.0, 0.0, 0.0, 0.0),
        14,
        200,
    );
    spawn_creature(
        &canonical,
        far_mob,
        9_003,
        Position::new(35.0, 0.0, 0.0, 0.0),
        14,
        200,
    );
    spawn_creature(
        &canonical,
        friendly_npc,
        9_004,
        Position::new(5.0, 0.0, 0.0, 0.0),
        35,
        200,
    );

    cast_spell(&mut session, SPELL_SEARING_TOTEM, shaman_guid).await;
    let _ = drain_packets(&rx);
    let totem_guid = player_slot(&canonical, shaman_guid, UNIT_SUMMON_SLOT_TOTEM);
    assert!(!totem_guid.is_empty());
    {
        let guard = canonical.lock().unwrap();
        let rt = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(totem_guid)
            .unwrap()
            .runtime_like_cpp()
            .totem_runtime_like_cpp
            .unwrap();
        assert_eq!(rt.totem_type, TotemType::Active);
        assert_eq!(rt.active_spell_range_cm, 2_000);
    }

    let catalogs =
        CreatureTextCatalogsLikeCpp::default().with_spell_store_like_cpp(Arc::clone(&stores.spell));
    let mut dirty_maps = Vec::new();
    let hp_of = |g: ObjectGuid| {
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(g)
            .unwrap()
            .current_health()
    };

    // Tick 1 (500ms): acquires nearest hostile `near_mob` (100 -> 40) & emits SpellGo + NonMeleeDamageLog.
    let _ = tick_live_totems_on_maps_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &|_| None,
        500,
        &mut dirty_maps,
    );
    assert_eq!(
        (
            hp_of(near_mob),
            hp_of(mid_mob),
            hp_of(far_mob),
            hp_of(friendly_npc)
        ),
        (40, 200, 200, 200)
    );
    let tick_pkts = drain_packets(&pkt_rx);
    assert!(
        tick_pkts
            .iter()
            .any(|b| packet_opcode(b) == ServerOpcodes::SpellGo as u16)
    );
    assert!(
        tick_pkts
            .iter()
            .any(|b| packet_opcode(b) == ServerOpcodes::SpellNonMeleeDamageLog as u16)
    );

    // Tick 2 (1000ms): still inside 2200ms cast cooldown -> no shot yet.
    let _ = tick_live_totems_on_maps_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &|_| None,
        1_000,
        &mut dirty_maps,
    );
    assert_eq!(hp_of(near_mob), 40);

    // Tick 3 (1500ms): cooldown elapses -> second shot kills `near_mob` (40 -> 0).
    let _ = tick_live_totems_on_maps_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &|_| None,
        1_500,
        &mut dirty_maps,
    );
    assert_eq!((hp_of(near_mob), hp_of(mid_mob)), (0, 200));

    // Tick 4 (2500ms): re-targets `mid_mob` (200 -> 140), ignoring `far_mob` and `friendly_npc`.
    let _ = tick_live_totems_on_maps_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &|_| None,
        2_500,
        &mut dirty_maps,
    );
    assert_eq!(
        (hp_of(mid_mob), hp_of(far_mob), hp_of(friendly_npc)),
        (140, 200, 200)
    );

    // Tick 5 (5000ms): total elapsed 10_500ms >= 10_000ms duration -> Totem::Update unsummons.
    dirty_maps.clear();
    let _ = tick_live_totems_on_maps_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &|_| None,
        5_000,
        &mut dirty_maps,
    );
    assert!(dirty_maps.contains(&(0, 0)));
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(totem_guid)
            .is_none()
    );
    assert_eq!(
        player_slot(&canonical, shaman_guid, UNIT_SUMMON_SLOT_TOTEM),
        ObjectGuid::EMPTY
    );

    // Owner death teardown: summon a fresh Searing Totem, kill owner, verify immediate unsummon.
    cast_spell(&mut session, SPELL_SEARING_TOTEM, shaman_guid).await;
    let totem_2_guid = player_slot(&canonical, shaman_guid, UNIT_SUMMON_SLOT_TOTEM);
    assert!(!totem_2_guid.is_empty());
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(shaman_guid)
        .unwrap()
        .unit_mut()
        .set_death_state(DeathState::Corpse);
    let _ = tick_live_totems_on_maps_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &|_| None,
        200,
        &mut dirty_maps,
    );
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(totem_2_guid)
            .is_none()
    );
    assert_eq!(
        player_slot(&canonical, shaman_guid, UNIT_SUMMON_SLOT_TOTEM),
        ObjectGuid::EMPTY
    );
}

#[tokio::test]
async fn totemic_recall_mana_refund_multi_summon_and_totem_spell_immunity_like_cpp() {
    let stores = build_stores();
    let registry = Arc::new(PlayerRegistry::new());
    let group_registry = Arc::new(GroupRegistry::new());
    let shaman_guid = ObjectGuid::create_player(0, 701);
    let (mut session, rx, canonical, _shaman_handle) = setup_shaman_session(
        shaman_guid,
        Position::new(0.0, 0.0, 0.0, 0.0),
        Arc::clone(&group_registry),
        Arc::clone(&registry),
        &stores,
    );

    // 1. Totemic Recall: Earth (200 mana) + Fire (120 mana) -> 25% = 80 mana refunded via spell 39104.
    cast_spell(&mut session, SPELL_STRENGTH_OF_EARTH_TOTEM, shaman_guid).await;
    cast_spell(&mut session, SPELL_SEARING_TOTEM, shaman_guid).await;
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(shaman_guid)
        .unwrap()
        .unit_mut()
        .set_power(PowerType::Mana, 1_000);
    let _ = drain_packets(&rx);
    cast_spell(&mut session, SPELL_TOTEMIC_RECALL, shaman_guid).await;
    let recall_pkts = drain_packets(&rx);

    let mana_after = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(shaman_guid)
        .unwrap()
        .get_power(PowerType::Mana);
    assert_eq!(mana_after, 1_080, "25% of (200 + 120) = 80 mana refunded");
    assert!(!player_has_aura(
        &canonical,
        shaman_guid,
        SPELL_STRENGTH_OF_EARTH_AURA
    ));
    let mut ep = WorldPacket::from_bytes(
        recall_pkts
            .iter()
            .find(|b| packet_opcode(b) == ServerOpcodes::SpellEnergizeLog as u16)
            .expect("SpellEnergizeLog"),
    );
    let _ = ep.read_uint16().unwrap();
    assert_eq!(ep.read_packed_guid().unwrap(), shaman_guid);
    assert_eq!(ep.read_packed_guid().unwrap(), shaman_guid);
    assert_eq!(
        ep.read_int32().unwrap(),
        SPELL_TOTEMIC_RECALL_ENERGIZE_LIKE_CPP
    );
    assert_eq!(ep.read_int32().unwrap(), 0);
    assert_eq!(ep.read_int32().unwrap(), 80);

    // 2. Multi-summon (`MiscValueB = 64`, `damage = 3` -> 3 Mirror Image guardians).
    cast_spell(&mut session, SPELL_MIRROR_IMAGE, shaman_guid).await;
    let mirror_count = {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        map.typed_combat_unit_guids_like_cpp()
            .into_iter()
            .filter_map(|g| map.get_typed_creature(g))
            .filter(|c| {
                c.entry() == ENTRY_MIRROR_IMAGE
                    && c.has_unit_type_mask_like_cpp(
                        UNIT_MASK_SUMMON | UNIT_MASK_MINION | UNIT_MASK_GUARDIAN,
                    )
                    && c.unit().data().summoned_by == shaman_guid
                    && c.unit().data().created_by_spell == SPELL_MIRROR_IMAGE
            })
            .count()
    };
    assert_eq!(
        mirror_count, 3,
        "MiscValueB=64 with damage=3 must summon 3 guardians"
    );

    // 3. Totem::IsImmunedToSpellEffect gates (positive non-self heal, Fear, DoT, Leech, Transform rejected;
    //    direct damage allowed; self-targeted positive allowed).
    cast_spell(&mut session, SPELL_STRENGTH_OF_EARTH_TOTEM, shaman_guid).await;
    let totem_guid = player_slot(&canonical, shaman_guid, UNIT_SUMMON_SLOT_TOTEM + 1);
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_creature_mut(totem_guid)
        .unwrap()
        .unit_mut()
        .set_health(2);

    for sp in [
        SPELL_POSITIVE_HEAL,
        SPELL_FEAR_TEST,
        SPELL_DOT_TEST,
        SPELL_LEECH_TEST,
        SPELL_TRANSFORM_TEST,
    ] {
        cast_spell(&mut session, sp, totem_guid).await;
    }
    {
        let guard = canonical.lock().unwrap();
        let totem = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(totem_guid)
            .unwrap();
        assert_eq!(
            totem.current_health(),
            2,
            "totem must be immune to positive non-self heal"
        );
        assert!(
            totem.unit().subsystems().auras.applied_auras.is_empty(),
            "totem must be immune to Fear/DoT/Leech/Transform"
        );
    }
    cast_spell(&mut session, SPELL_DIRECT_NUKE_TEST, totem_guid).await;
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(totem_guid)
            .unwrap()
            .current_health(),
        1,
        "direct hostile damage must hit totem"
    );
    let self_buff_info = stores.spell.get(SPELL_STRENGTH_OF_EARTH_AURA).unwrap();
    assert!(!totem_is_immuned_to_spell_effect_like_cpp(
        self_buff_info,
        &self_buff_info.effects()[0]
    ));
}
