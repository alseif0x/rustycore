// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.180 production-linked integration tests:
//! 1. Creature AI non-instant (`cast_time_ms > 0`) cast scheduling, holding
//!    `UnitState::CASTING` + `CurrentSpellSlot::Generic`, emitting `SMSG_SPELL_START`
//!    at cast start and `SMSG_SPELL_GO` with the exact same `cast_id` at `cast_end_ms`,
//!    deferring `TakePower` + cooldowns to cast completion (unless
//!    `SPELL_ATTR12_START_COOLDOWN_ON_CAST_START`), and blocking overlapping casts
//!    while keeping channeled non-instant casts fail-closed.
//! 2. Non-instant cast cancellation on player `SPELL_EFFECT_INTERRUPT_CAST` (Kick +
//!    school lockout), out-of-range at cast completion, caster death, and evade/reset
//!    emitting `SMSG_SPELL_FAILURE` + `SMSG_SPELL_FAILED_OTHER` with no `SMSG_SPELL_GO`
//!    and no power deduction.
//! 3. Complete `SpellTargetRestrictions::Targets` live evaluation (`SpellInfo::CheckExplicitTarget`,
//!    `SpellInfo.cpp:2330-2364`): `UNIT_ALLY`, `UNIT_PARTY`, `UNIT_RAID`, `UNIT_MINIPET`,
//!    `UNIT_PASSENGER`, `UNIT_DEAD`, `GAMEOBJECT`, `ITEM`, `TRADE_ITEM`, `GAMEOBJECT_ITEM`,
//!    `CORPSE_ENEMY`, `CORPSE_ALLY`, OR-disjunction (`UNIT_ENEMY | UNIT_ALLY`), and
//!    fail-closed location flags (`SOURCE_LOCATION` / `DEST_LOCATION`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, PowerType, ServerOpcodes, SpellState, UnitState};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_INTERRUPT_CAST, SPELL_EFFECT_SCHOOL_DAMAGE,
};
use wow_data::{
    DifficultyStore, DisableMgrLikeCpp, MapEntry, MapStore, SpellCooldownsEntry,
    SpellCooldownsStore, SpellDurationEntry, SpellDurationStore, SpellEffectInfo,
    SpellHitMetadataLikeCpp, SpellInfo, SpellMiscEntry, SpellMiscStore, SpellPowerCostInfoLikeCpp,
    SpellStore, SpellTargetRestrictionsEntry, SpellTargetRestrictionsStore, SpellXSpellVisualEntry,
    SpellXSpellVisualStore,
};
use wow_entities::{Creature, CurrentSpellSlot, MapObjectRecord, Player, SpellCastMetadata};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_core::runtime_plan::RecipientRule;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{
    CreatureAggroConfigLikeCpp, CreatureSpellTargetRestrictionDecisionLikeCpp,
    SessionHubHostLikeCpp, SessionState,
};
use wow_world_creature::canonical_creatures::all_canonical_creatures_selection_like_cpp;
use wow_world_creature::run_creature_spell_phase_on_manager_like_cpp;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_entities::creature_aggro_contracts::CreatureSpellTickOutcomeLikeCpp;
use wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp;
use wow_world_test_support::creature_ai::creature_ai_spell_test_config_like_cpp;

const SPELL_ATTR0_IS_ABILITY: u32 = 0x0000_0010;
const SPELL_ATTR1_IS_CHANNELLED: u32 = 0x0000_0004;
const SPELL_ATTR12_START_COOLDOWN_ON_CAST_START: u32 = 0x0080_0000;
const DURATION_INDEX_PERMANENT_AGGRO: u16 = 21;

const TARGET_FLAG_UNIT: i32 = 0x0000_0002;
const TARGET_FLAG_UNIT_RAID: i32 = 0x0000_0004;
const TARGET_FLAG_UNIT_PARTY: i32 = 0x0000_0008;
const TARGET_FLAG_ITEM: i32 = 0x0000_0010;
const TARGET_FLAG_SOURCE_LOCATION: i32 = 0x0000_0020;
const TARGET_FLAG_DEST_LOCATION: i32 = 0x0000_0040;
const TARGET_FLAG_UNIT_ENEMY: i32 = 0x0000_0080;
const TARGET_FLAG_UNIT_ALLY: i32 = 0x0000_0100;
const TARGET_FLAG_CORPSE_ENEMY: i32 = 0x0000_0200;
const TARGET_FLAG_UNIT_DEAD: i32 = 0x0000_0400;
const TARGET_FLAG_GAMEOBJECT: i32 = 0x0000_0800;
const TARGET_FLAG_TRADE_ITEM: i32 = 0x0000_1000;
const TARGET_FLAG_GAMEOBJECT_ITEM: i32 = 0x0000_4000;
const TARGET_FLAG_CORPSE_ALLY: i32 = 0x0000_8000;
const TARGET_FLAG_UNIT_MINIPET: i32 = 0x0001_0000;
const TARGET_FLAG_UNIT_PASSENGER: i32 = 0x0010_0000;

fn damage_spell(spell_id: i32, cast_time_ms: u32, mana_cost: i32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
        effect_base_points: 100,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: if mana_cost > 0 {
            vec![SpellPowerCostInfoLikeCpp {
                order_index: 0,
                power_type: PowerType::Mana as i8,
                mana_cost,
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
        },
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 100,
            implicit_target_1: 6, // TARGET_UNIT_TARGET_ENEMY
            ..Default::default()
        }],
    }
}

fn build_config(
    primary_spell: SpellInfo,
    extra_spells: Vec<(SpellInfo, [u32; 15], u32, i32)>,
    primary_attrs: [u32; 15],
    primary_recovery_ms: i32,
    range_max: f32,
) -> CreatureAggroConfigLikeCpp {
    let primary_id = primary_spell.spell_id as u32;
    let mut config =
        creature_ai_spell_test_config_like_cpp(primary_spell.clone(), false, range_max);
    let mut spell_store = SpellStore::new();
    let mut misc_entries = Vec::new();
    let mut visual_entries = Vec::new();
    let mut cooldown_entries = Vec::new();

    let register_spell = |store: &mut SpellStore,
                          miscs: &mut Vec<SpellMiscEntry>,
                          visuals: &mut Vec<SpellXSpellVisualEntry>,
                          cooldowns: &mut Vec<SpellCooldownsEntry>,
                          id_idx: u32,
                          spell: SpellInfo,
                          attrs: [u32; 15],
                          visual_id: u32,
                          recovery_ms: i32| {
        let sid = spell.spell_id;
        let sid_u32 = sid as u32;
        store.insert(sid, spell);
        store.insert_spell_misc_attributes_for_difficulty_like_cpp(sid, 0, attrs);
        store.insert_spell_hit_metadata_for_difficulty_like_cpp(
            sid,
            0,
            SpellHitMetadataLikeCpp {
                category_id: 0,
                charge_category_id: 0,
                defense_type: 2,
                spell_mechanic: 0,
                school_mask: 0x01,
                effect_mechanics: [(0_u32, 0_i32)].into_iter().collect(),
            },
        );
        let mut signed_attrs = [0_i32; 15];
        for (dst, src) in signed_attrs.iter_mut().zip(attrs.iter()) {
            *dst = *src as i32;
        }
        miscs.push(SpellMiscEntry {
            id: 90_000 + id_idx,
            attributes: signed_attrs,
            difficulty_id: 0,
            casting_time_index: 1,
            duration_index: DURATION_INDEX_PERMANENT_AGGRO,
            range_index: 71,
            school_mask: 0x01,
            speed: 0.0,
            launch_delay: 0.0,
            min_duration: 0.0,
            spell_icon_file_data_id: 0,
            active_icon_file_data_id: 0,
            content_tuning_id: 0,
            show_future_spell_player_condition_id: 0,
            spell_id: sid_u32,
        });
        visuals.push(SpellXSpellVisualEntry {
            id: 91_000 + id_idx,
            difficulty_id: 0,
            spell_visual_id: visual_id,
            probability: 1.0,
            caster_unit_condition_id: 0,
            caster_player_condition_id: 0,
            viewer_unit_condition_id: 0,
            viewer_player_condition_id: 0,
            spell_icon_file_id: 0,
            active_icon_file_id: 0,
            flags: 0,
            priority: 0,
            spell_id: sid_u32,
        });
        if recovery_ms > 0 {
            cooldowns.push(SpellCooldownsEntry {
                id: 92_000 + id_idx,
                difficulty_id: 0,
                category_recovery_time: 0,
                recovery_time: recovery_ms,
                start_recovery_time: 0,
                spell_id: sid_u32,
            });
        }
    };

    register_spell(
        &mut spell_store,
        &mut misc_entries,
        &mut visual_entries,
        &mut cooldown_entries,
        0,
        primary_spell,
        primary_attrs,
        88_180,
        primary_recovery_ms,
    );
    for (idx, (sp, attrs, vis, rec)) in extra_spells.into_iter().enumerate() {
        register_spell(
            &mut spell_store,
            &mut misc_entries,
            &mut visual_entries,
            &mut cooldown_entries,
            (idx + 1) as u32,
            sp,
            attrs,
            vis,
            rec,
        );
    }

    let _ = primary_id;
    config.spell_store = Some(Arc::new(spell_store));
    config.spell_misc_store = Some(Arc::new(SpellMiscStore::from_entries(misc_entries)));
    config.spell_x_spell_visual_store = Some(Arc::new(SpellXSpellVisualStore::from_entries(
        visual_entries,
    )));
    config.spell_cooldowns_store = Some(Arc::new(SpellCooldownsStore::from_entries(
        cooldown_entries,
    )));
    config.spell_duration_store = Some(Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: u32::from(DURATION_INDEX_PERMANENT_AGGRO),
            duration: -1,
            duration_per_level: 0,
            max_duration: -1,
        },
    ])));
    config.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
    config.disable_mgr = Some(Arc::new(DisableMgrLikeCpp::default()));
    config.map_store = Some(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: wow_data::map::MAP_COMMON,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    config
}

fn spawn_combat_pair(
    creature_counter: i64,
    player_counter: i64,
    ai_name: &str,
    spells: &[u32],
    mana: i32,
) -> (MapManager, ObjectGuid, ObjectGuid, wow_map::PlayerHandle) {
    let mut manager = MapManager::new(300_000, 10);
    let creature_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 91_800, creature_counter);
    let victim_guid = ObjectGuid::create_player(1, player_counter);
    let _ = manager.create_world_map(0, 0);

    // Player stands at (12, 10) facing +X (orientation 0.0), so creature at (10, 10)
    // is behind the player (no avoidance ambiguity for exact melee hit roll).
    let mut p = Player::new(Some(1), false);
    p.unit_mut().world_mut().object_mut().create(victim_guid);
    p.unit_mut().world_mut().set_map(0, 0).unwrap();
    p.unit_mut()
        .world_mut()
        .relocate(Position::new(12.0, 10.0, 0.0, 0.0));
    p.unit_mut().set_race(1); // Human (Humanoid)
    p.unit_mut().set_class(4); // Rogue
    p.unit_mut().set_faction(1);
    p.unit_mut().set_level(80);
    p.unit_mut().set_max_health(5_000);
    p.unit_mut().set_health(5_000);
    p.unit_mut().set_death_state(DeathState::Alive);
    p.unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_hit_aura_authority_inert_like_cpp(true);
    p.unit_mut().world_mut().object_mut().add_to_world();
    let handle = manager
        .install_detached_player_like_cpp(Box::new(p))
        .unwrap();
    manager
        .attach_player_like_cpp(
            handle,
            wow_map::MapKey::new(0, 0),
            Position::new(12.0, 10.0, 0.0, 0.0),
        )
        .unwrap();

    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(creature_guid);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut()
        .world_mut()
        .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
    c.unit_mut().set_death_state(DeathState::Alive);
    c.unit_mut().set_level(80);
    c.set_faction(14);
    c.unit_mut().set_max_health(5_000);
    c.unit_mut().set_health(5_000);
    c.set_power_type(PowerType::Mana);
    c.unit_mut().set_max_power(PowerType::Mana, mana);
    c.unit_mut().set_power(PowerType::Mana, mana);
    c.unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_hit_aura_authority_inert_like_cpp(true);
    c.unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_cast_log_aura_authority_inert_like_cpp(true);
    c.unit_mut().world_mut().object_mut().add_to_world();
    c.set_ai_identity_names_runtime_like_cpp(ai_name, "");
    for (slot, &sid) in spells.iter().enumerate() {
        c.set_spell(slot, sid);
    }
    c.enter_combat(victim_guid);
    c.unit_mut()
        .subsystems_mut()
        .combat
        .add_threat(victim_guid, 100.0);
    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();

    (manager, creature_guid, victim_guid, handle)
}

fn run_spell_tick(
    manager: &mut MapManager,
    config: &CreatureAggroConfigLikeCpp,
) -> CreatureSpellTickOutcomeLikeCpp {
    let (maps, selection) = all_canonical_creatures_selection_like_cpp(manager);
    let mut outcome = CreatureSpellTickOutcomeLikeCpp::default();
    run_creature_spell_phase_on_manager_like_cpp(manager, &maps, &selection, config, &mut outcome);
    outcome
}

fn event_opcodes(outcome: &CreatureSpellTickOutcomeLikeCpp) -> Vec<u16> {
    outcome
        .plan
        .events
        .iter()
        .map(|ev| u16::from_le_bytes([ev.packet_bytes[0], ev.packet_bytes[1]]))
        .collect()
}

fn extract_cast_id_from_spell_packet(bytes: &[u8]) -> ObjectGuid {
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    let _caster_id = pkt.read_packed_guid().expect("caster_id");
    let _caster_unit = pkt.read_packed_guid().expect("caster_unit");
    pkt.read_packed_guid().expect("cast_id")
}

#[test]
fn creature_noninstant_cast_start_hold_complete_and_cooldown_power_parity_like_cpp() {
    const SPELL_ID: i32 = 72_180;
    let mut attrs = [0_u32; 15];
    attrs[0] = SPELL_ATTR0_IS_ABILITY; // non-passive AICOND_AGGRO via permanent duration_index
    let config = build_config(
        damage_spell(SPELL_ID, 1_500, 150),
        Vec::new(),
        attrs,
        8_000,
        30.0,
    );
    let (mut manager, creature_guid, _victim_guid, _) =
        spawn_combat_pair(1, 101, "CombatAI", &[SPELL_ID as u32], 1_000);

    // Tick 1 (t = 0ms): Spell::prepare starts non-instant cast -> SMSG_SPELL_START ONLY,
    // sets UnitState::CASTING + CurrentSpellSlot::Generic, defers TakePower & cooldown.
    let tick1 = run_spell_tick(&mut manager, &config);
    assert_eq!(tick1.noninstant_casts_unrepresented, 0);
    assert_eq!(tick1.casts_ready, 1);
    assert_eq!(tick1.canonical_cast_preconditions_passed, 1);
    assert_eq!(tick1.spell_hits + tick1.spell_misses, 0);
    assert_eq!(
        event_opcodes(&tick1),
        vec![ServerOpcodes::SpellStart as u16],
        "non-instant cast start must emit SMSG_SPELL_START only (no premature SMSG_SPELL_GO)"
    );
    assert!(matches!(
        tick1.plan.events[0].recipients,
        RecipientRule::NearbyVisibleDurable { .. }
    ));
    let start_cast_id = extract_cast_id_from_spell_packet(&tick1.plan.events[0].packet_bytes);
    {
        let map = manager.find_map(0, 0).unwrap().map();
        let c = map.get_typed_creature(creature_guid).unwrap();
        assert!(c.unit().has_unit_state(UnitState::CASTING.bits()));
        let curr = c
            .unit()
            .current_spell(CurrentSpellSlot::Generic)
            .expect("CurrentSpellSlot::Generic installed");
        assert_eq!(curr.spell_id, SPELL_ID as u32);
        assert_eq!(curr.cast_id, Some(start_cast_id));
        assert_eq!(curr.cast_time_ms, 1_500);
        assert_eq!(curr.state, SpellState::Preparing);
        assert_eq!(
            c.unit().get_power(PowerType::Mana),
            1_000,
            "TakePower must NOT run at Spell::prepare"
        );
        assert!(
            !c.unit()
                .subsystems()
                .spells
                .history
                .has_cooldown(SPELL_ID as u32, 0, 0),
            "cooldown must NOT start at Spell::prepare without ATTR12_START_COOLDOWN_ON_CAST_START"
        );
    }

    // Tick 2 (t = 500ms < 1500ms): still casting -> unit_state_casting_skips == 1, no packets.
    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(creature_guid, |c| c.advance_runtime_clock_like_cpp(500));
    let tick2 = run_spell_tick(&mut manager, &config);
    assert_eq!(tick2.unit_state_casting_skips, 1);
    assert!(tick2.plan.events.is_empty());
    assert_eq!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .unit()
            .get_power(PowerType::Mana),
        1_000
    );

    // Tick 3 (t = 1500ms >= cast_end_ms): Spell::cast(false) completes -> clears UnitState::CASTING,
    // debits 150 mana, starts 8000ms cooldown, emits SMSG_SPELL_GO with the EXACT SAME cast_id!
    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(creature_guid, |c| c.advance_runtime_clock_like_cpp(1_000));
    let tick3 = run_spell_tick(&mut manager, &config);
    assert_eq!(tick3.spell_hits + tick3.spell_misses, 1);
    let opcodes = event_opcodes(&tick3);
    let expected = if tick3.spell_hits == 1 {
        vec![
            ServerOpcodes::SpellGo as u16,
            ServerOpcodes::SpellNonMeleeDamageLog as u16,
            ServerOpcodes::HealthUpdate as u16,
        ]
    } else {
        vec![ServerOpcodes::SpellGo as u16]
    };
    assert_eq!(
        opcodes, expected,
        "unexpected completed non-instant cast packets"
    );
    let go_cast_id = extract_cast_id_from_spell_packet(&tick3.plan.events[0].packet_bytes);
    assert_eq!(
        go_cast_id, start_cast_id,
        "SMSG_SPELL_GO must carry the exact cast_id allocated in SMSG_SPELL_START"
    );
    {
        let map = manager.find_map(0, 0).unwrap().map();
        let c = map.get_typed_creature(creature_guid).unwrap();
        assert!(!c.unit().has_unit_state(UnitState::CASTING.bits()));
        assert!(c.unit().current_spell(CurrentSpellSlot::Generic).is_none());
        assert!(c.active_creature_noninstant_cast_like_cpp().is_none());
        assert_eq!(c.unit().get_power(PowerType::Mana), 850);
        assert!(
            c.unit()
                .subsystems()
                .spells
                .history
                .has_cooldown(SPELL_ID as u32, 0, 1_500)
        );
    }
}

#[tokio::test]
async fn creature_noninstant_cast_interrupt_evade_death_range_and_attrs_like_cpp() {
    const SPELL_CAST: i32 = 72_181;
    const SPELL_INSTANT: i32 = 72_182;
    const SPELL_CD_AT_START: i32 = 72_183;
    const SPELL_CHANNEL: i32 = 72_184;
    const SPELL_KICK: i32 = 1766;

    // 1. Live player Kick (SPELL_EFFECT_INTERRUPT_CAST) mid-cast -> clears UnitState::CASTING,
    // locks school, drains SMSG_SPELL_FAILURE + SMSG_SPELL_FAILED_OTHER, blocks re-cast during lockout!
    let mut aggro_attrs = [0_u32; 15];
    aggro_attrs[0] = SPELL_ATTR0_IS_ABILITY;
    let config = build_config(
        damage_spell(SPELL_CAST, 1_500, 200),
        Vec::new(),
        aggro_attrs,
        0,
        30.0,
    );
    let (manager_raw, creature_guid, victim_guid, handle) =
        spawn_combat_pair(10, 110, "TurretAI", &[SPELL_CAST as u32], 1_000);
    let manager = Arc::new(Mutex::new(manager_raw));

    {
        let mut mgr = manager.lock().unwrap();
        let start_out = run_spell_tick(&mut mgr, &config);
        assert_eq!(
            event_opcodes(&start_out),
            vec![ServerOpcodes::SpellStart as u16]
        );
        assert!(
            mgr.find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_creature(creature_guid)
                .unwrap()
                .unit()
                .has_unit_state(UnitState::CASTING.bits())
        );
    }

    // Wire a live WorldSession for the player victim to cast Kick (SPELL_EFFECT_INTERRUPT_CAST).
    let (_in_tx, packet_rx) = flume::bounded(16);
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        9180,
        "KickTester".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        packet_rx,
        send_tx.clone(),
        build_dispatch_table(),
    );
    let registry = Arc::new(PlayerRegistry::new());
    let visible = SharedClientVisibleGuidsLikeCpp::default();
    visible.insert(creature_guid);
    let _ = registry.register_or_replace(
        victim_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "Rogue110",
                9180,
                0,
                0,
                1,
                4,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                position: Position::new(12.0, 10.0, 0.0, 0.0),
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx.clone(),
            command_tx: cmd_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: visible,
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );
    let mut player_spells = SpellStore::new();
    player_spells.insert(
        SPELL_KICK,
        SpellInfo {
            spell_id: SPELL_KICK,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_INTERRUPT_CAST,
            effect_base_points: 5_000, // 5s school lockout
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: SPELL_EFFECT_INTERRUPT_CAST,
                effect_base_points: 5_000,
                implicit_target_1: 6,
                ..Default::default()
            }],
        },
    );
    player_spells.insert_spell_hit_metadata_for_difficulty_like_cpp(
        SPELL_CAST,
        0,
        SpellHitMetadataLikeCpp {
            category_id: 0,
            charge_category_id: 0,
            defense_type: 2,
            spell_mechanic: 0,
            school_mask: 0x01,
            effect_mechanics: [(0_u32, 0_i32)].into_iter().collect(),
        },
    );
    session.set_player_registry(Arc::clone(&registry));
    session.set_canonical_map_manager(Arc::clone(&manager));
    session.set_spell_store(Arc::new(player_spells));
    session.set_creature_spawn_catalogs_like_cpp(Arc::new(
        CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
    ));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(victim_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(realm_tx);
    }
    session.set_state(SessionState::LoggedIn);

    // Execute Kick (SPELL_EFFECT_INTERRUPT_CAST) through the real spell executor.
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1_000);
    let spawn_catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    let kick_cast_id =
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, SPELL_KICK as u32, 1);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        SPELL_KICK,
        creature_guid,
        kick_cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: creature_guid,
            ..Default::default()
        },
        SpellCastMetadata {
            from_client: true,
            ..Default::default()
        },
    )
    .await
    .expect("Kick spell execution must succeed");

    let mut saw_interrupt_log = false;
    while let Ok(raw) = send_rx.try_recv() {
        if raw.len() >= 2
            && u16::from_le_bytes([raw[0], raw[1]]) == ServerOpcodes::SpellInterruptLog as u16
        {
            saw_interrupt_log = true;
        }
    }
    assert!(saw_interrupt_log, "Kick must emit SMSG_SPELL_INTERRUPT_LOG");

    {
        let mut mgr = manager.lock().unwrap();
        assert!(
            !mgr.find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_creature(creature_guid)
                .unwrap()
                .unit()
                .has_unit_state(UnitState::CASTING.bits()),
            "Kick must clear UnitState::CASTING immediately"
        );
        // Advance swing timer so TurretAI immediately tries to re-cast on the next tick.
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .with_creature_mut_like_cpp(creature_guid, |c| {
                c.advance_runtime_clock_like_cpp(2_500);
            });
        let post_kick = run_spell_tick(&mut mgr, &config);
        assert_eq!(
            event_opcodes(&post_kick),
            vec![
                ServerOpcodes::SpellFailure as u16,
                ServerOpcodes::SpellFailedOther as u16
            ],
            "interrupted cast must drain SpellFailure + SpellFailedOther and NO SpellGo"
        );
        assert_eq!(
            post_kick.canonical_cast_cooldown_rejections, 1,
            "school lockout must reject immediate re-cast of the locked school"
        );
        assert_eq!(
            mgr.find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_creature(creature_guid)
                .unwrap()
                .unit()
                .get_power(PowerType::Mana),
            1_000,
            "interrupted cast must NOT deduct mana"
        );
    }

    // 2. Out-of-range at cast completion -> SpellFailure + SpellFailedOther, no SpellGo, no mana debit.
    {
        let (mut mgr, c_guid, v_guid, _) =
            spawn_combat_pair(11, 111, "CombatAI", &[SPELL_CAST as u32], 1_000);
        let start = run_spell_tick(&mut mgr, &config);
        assert_eq!(
            event_opcodes(&start),
            vec![ServerOpcodes::SpellStart as u16]
        );
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(v_guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(80.0, 10.0, 0.0, 0.0));
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .with_creature_mut_like_cpp(c_guid, |c| c.advance_runtime_clock_like_cpp(1_500));
        let done = run_spell_tick(&mut mgr, &config);
        assert_eq!(done.spell_range_rejections, 1);
        assert_eq!(
            event_opcodes(&done),
            vec![
                ServerOpcodes::SpellFailure as u16,
                ServerOpcodes::SpellFailedOther as u16
            ]
        );
        assert_eq!(
            mgr.find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_creature(c_guid)
                .unwrap()
                .unit()
                .get_power(PowerType::Mana),
            1_000
        );
    }

    // 3. Death and evade/schedule-reset mid-cast both clear UnitState::CASTING & emit cancel packets.
    for is_death in [true, false] {
        let (mut mgr, c_guid, _, _) = spawn_combat_pair(
            12 + i64::from(is_death),
            112 + i64::from(is_death),
            "CombatAI",
            &[SPELL_CAST as u32],
            1_000,
        );
        let start = run_spell_tick(&mut mgr, &config);
        assert_eq!(
            event_opcodes(&start),
            vec![ServerOpcodes::SpellStart as u16]
        );
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .with_creature_mut_like_cpp(c_guid, |c| {
                if is_death {
                    let _ = c.set_kill_death_state_runtime_like_cpp(0);
                } else {
                    let _ = c.reset_combat();
                }
            });
        assert!(
            !mgr.find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_creature(c_guid)
                .unwrap()
                .unit()
                .has_unit_state(UnitState::CASTING.bits())
        );
        let cancel = run_spell_tick(&mut mgr, &config);
        assert_eq!(
            event_opcodes(&cancel),
            vec![
                ServerOpcodes::SpellFailure as u16,
                ServerOpcodes::SpellFailedOther as u16
            ]
        );
    }

    // 4. SPELL_ATTR12_START_COOLDOWN_ON_CAST_START + overlapping second Aggro slot skipped + channeled fail-closed.
    {
        let mut cd_start_attrs = [0_u32; 15];
        cd_start_attrs[0] = SPELL_ATTR0_IS_ABILITY;
        cd_start_attrs[12] = SPELL_ATTR12_START_COOLDOWN_ON_CAST_START;
        let overlap_cfg = build_config(
            damage_spell(SPELL_CD_AT_START, 1_500, 50),
            vec![(damage_spell(SPELL_INSTANT, 0, 0), aggro_attrs, 88_182, 0)],
            cd_start_attrs,
            9_000,
            30.0,
        );
        let (mut mgr, c_guid, _, _) = spawn_combat_pair(
            15,
            115,
            "CombatAI",
            &[SPELL_CD_AT_START as u32, SPELL_INSTANT as u32],
            500,
        );
        let out = run_spell_tick(&mut mgr, &overlap_cfg);
        assert_eq!(
            event_opcodes(&out),
            vec![ServerOpcodes::SpellStart as u16],
            "second instant Aggro slot must be blocked once first non-instant slot sets UnitState::CASTING"
        );
        assert_eq!(out.unit_state_casting_skips, 1);
        assert!(
            mgr.find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_creature(c_guid)
                .unwrap()
                .unit()
                .subsystems()
                .spells
                .history
                .has_cooldown(SPELL_CD_AT_START as u32, 0, 0),
            "SPELL_ATTR12_START_COOLDOWN_ON_CAST_START must start cooldown at Spell::prepare"
        );
    }
    {
        let mut chan_attrs = [0_u32; 15];
        chan_attrs[0] = SPELL_ATTR0_IS_ABILITY;
        chan_attrs[1] = SPELL_ATTR1_IS_CHANNELLED;
        let chan_cfg = build_config(
            damage_spell(SPELL_CHANNEL, 2_000, 0),
            Vec::new(),
            chan_attrs,
            0,
            30.0,
        );
        let (mut mgr, _, _, _) =
            spawn_combat_pair(16, 116, "CombatAI", &[SPELL_CHANNEL as u32], 500);
        let out = run_spell_tick(&mut mgr, &chan_cfg);
        assert_eq!(
            out.noninstant_casts_unrepresented, 1,
            "channeled non-instant spells must remain fail-closed"
        );
        assert!(out.plan.events.is_empty());
    }
}

#[test]
fn creature_spell_target_restrictions_full_flags_disjunction_and_passenger_parity_like_cpp() {
    const SPELL_ID: i32 = 72_190;
    let mut attrs = [0_u32; 15];
    attrs[0] = SPELL_ATTR0_IS_ABILITY;

    let make_cfg = |targets: i32| {
        let mut cfg = build_config(damage_spell(SPELL_ID, 0, 0), Vec::new(), attrs, 0, 30.0);
        cfg.spell_target_restrictions_store =
            Some(Arc::new(SpellTargetRestrictionsStore::from_entries([
                SpellTargetRestrictionsEntry {
                    id: 1,
                    difficulty_id: 0,
                    cone_degrees: 0.0,
                    max_targets: 0,
                    max_target_level: 0,
                    target_creature_type: 0,
                    targets,
                    width: 0.0,
                    spell_id: SPELL_ID as u32,
                },
            ])));
        cfg
    };

    // Direct evaluator + live tick checks for every newly represented target flag:
    let rejected_flags = [
        ("UNIT_ALLY", TARGET_FLAG_UNIT_ALLY),
        ("UNIT_PARTY", TARGET_FLAG_UNIT_PARTY),
        ("UNIT_RAID", TARGET_FLAG_UNIT_RAID),
        ("UNIT_MINIPET", TARGET_FLAG_UNIT_MINIPET),
        ("UNIT_PASSENGER (not riding)", TARGET_FLAG_UNIT_PASSENGER),
        ("GAMEOBJECT", TARGET_FLAG_GAMEOBJECT),
        ("ITEM", TARGET_FLAG_ITEM),
        ("TRADE_ITEM", TARGET_FLAG_TRADE_ITEM),
        ("GAMEOBJECT_ITEM", TARGET_FLAG_GAMEOBJECT_ITEM),
        ("CORPSE_ENEMY", TARGET_FLAG_CORPSE_ENEMY),
        ("CORPSE_ALLY", TARGET_FLAG_CORPSE_ALLY),
    ];
    for (idx, (label, flag)) in rejected_flags.iter().enumerate() {
        let cfg = make_cfg(*flag);
        assert_eq!(
            cfg.evaluate_creature_target_restrictions_like_cpp(SPELL_ID as u32, 0, 1, 0, false),
            CreatureSpellTargetRestrictionDecisionLikeCpp::Rejected,
            "{label} must evaluate live as Rejected (not Unrepresented)"
        );
        let (mut mgr, _, _, _) = spawn_combat_pair(
            30 + idx as i64,
            130 + idx as i64,
            "CombatAI",
            &[SPELL_ID as u32],
            500,
        );
        let out = run_spell_tick(&mut mgr, &cfg);
        assert_eq!(
            out.spell_effects_unrepresented, 0,
            "{label} must not be unrepresented"
        );
        assert_eq!(
            out.canonical_cast_target_rejections, 1,
            "{label} must reject target live"
        );
        assert_eq!(out.casts_ready, 0);
    }

    // Allowed flags & C++ OR-disjunctions (SpellInfo.cpp:2343-2361):
    let allowed_flags = [
        ("UNIT", TARGET_FLAG_UNIT),
        ("UNIT_ENEMY", TARGET_FLAG_UNIT_ENEMY),
        ("UNIT_DEAD (part of UNIT_MASK)", TARGET_FLAG_UNIT_DEAD),
        (
            "UNIT_ENEMY | UNIT_ALLY",
            TARGET_FLAG_UNIT_ENEMY | TARGET_FLAG_UNIT_ALLY,
        ),
        (
            "UNIT_ENEMY | UNIT_PARTY | UNIT_RAID",
            TARGET_FLAG_UNIT_ENEMY | TARGET_FLAG_UNIT_PARTY | TARGET_FLAG_UNIT_RAID,
        ),
        (
            "UNIT_ENEMY | UNIT_MINIPET",
            TARGET_FLAG_UNIT_ENEMY | TARGET_FLAG_UNIT_MINIPET,
        ),
    ];
    for (idx, (label, flag)) in allowed_flags.iter().enumerate() {
        let cfg = make_cfg(*flag);
        assert_eq!(
            cfg.evaluate_creature_target_restrictions_like_cpp(SPELL_ID as u32, 0, 1, 0, false),
            CreatureSpellTargetRestrictionDecisionLikeCpp::Allowed,
            "{label} must evaluate live as Allowed"
        );
        let (mut mgr, _, _, _) = spawn_combat_pair(
            50 + idx as i64,
            150 + idx as i64,
            "CombatAI",
            &[SPELL_ID as u32],
            500,
        );
        let out = run_spell_tick(&mut mgr, &cfg);
        assert_eq!(
            out.spell_effects_unrepresented, 0,
            "{label} must not be unrepresented"
        );
        assert_eq!(
            out.canonical_cast_target_rejections, 0,
            "{label} must NOT reject target"
        );
        assert_eq!(out.casts_ready, 1, "{label} must execute live cast");
    }

    // TARGET_FLAG_UNIT_PASSENGER succeeds when victim is riding the caster vehicle!
    {
        let cfg = make_cfg(TARGET_FLAG_UNIT_PASSENGER);
        assert_eq!(
            cfg.evaluate_creature_target_restrictions_with_context_like_cpp(
                SPELL_ID as u32,
                0,
                1,
                0,
                false,
                true,
            ),
            CreatureSpellTargetRestrictionDecisionLikeCpp::Allowed
        );
        let (mut mgr, c_guid, v_guid, _) =
            spawn_combat_pair(70, 170, "CombatAI", &[SPELL_ID as u32], 500);
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(v_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .vehicle
            .vehicle_guid = Some(c_guid);
        let out = run_spell_tick(&mut mgr, &cfg);
        assert_eq!(out.spell_effects_unrepresented, 0);
        assert_eq!(out.canonical_cast_target_rejections, 0);
        assert_eq!(out.casts_ready, 1);
    }

    // Location wire flags remain fail-closed (Unrepresented).
    for (idx, flag) in [TARGET_FLAG_SOURCE_LOCATION, TARGET_FLAG_DEST_LOCATION]
        .iter()
        .enumerate()
    {
        let cfg = make_cfg(*flag);
        assert_eq!(
            cfg.evaluate_creature_target_restrictions_like_cpp(SPELL_ID as u32, 0, 1, 0, false),
            CreatureSpellTargetRestrictionDecisionLikeCpp::Unrepresented
        );
        let (mut mgr, _, _, _) = spawn_combat_pair(
            80 + idx as i64,
            180 + idx as i64,
            "CombatAI",
            &[SPELL_ID as u32],
            500,
        );
        let out = run_spell_tick(&mut mgr, &cfg);
        assert_eq!(out.spell_effects_unrepresented, 1);
        assert_eq!(out.casts_ready, 0);
    }
}
