// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.178 production-linked integration tests:
//! 1. Creature CombatAI cast with `SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL` +
//!    `gt/NPCManaCostScaler.txt` and `SPELL_AURA_MOD_ADDITIONAL_POWER_COST` (`63`)
//!    debiting exact mana and publishing post-`TakePower` `SMSG_SPELL_GO` power log rows.
//! 2. Player `WorldSession` live `check_spell_power_like_cpp`, `take_spell_power_like_cpp`,
//!    and `player_cast_publication_like_cpp` covering:
//!    - `OptionalCost` + aura `63` + `SpellModOp::PowerCost0` (`14`, flat+pct base vs pct-only
//!      optional) + `SPELL_ATTR3_IGNORE_CASTER_MODIFIERS` bypass;
//!    - `PowerType::Health` (`SpellCastResult::CasterAurastate` failure when `hp <= cost`,
//!      HP debit when `hp > cost`, and `CAST_FLAG_POWER_LEFT_SELF` omitted on Health-only cast);
//!    - `SPELL_ATTR4_WEAPON_SPEED_COST_SCALING` + `RequiredAuraSpellID` + `SPELL_ATTR1_USE_ALL_MANA`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{
    DeathState, PowerType, ServerOpcodes, SpellCastResult, SpellModOp, WeaponAttackType,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::character_progression::{PowerTypeEntry, PowerTypeStore};
use wow_data::spell::{attributes, aura_types};
use wow_data::{
    DifficultyStore, DisableMgrLikeCpp, MapEntry, MapStore, SpellClassOptionsEntry,
    SpellClassOptionsStore, SpellEffectInfo, SpellHitMetadataLikeCpp, SpellInfo, SpellLevelsEntry,
    SpellLevelsStore, SpellPowerCostInfoLikeCpp, SpellShapeshiftFormEntry,
    SpellShapeshiftFormStore, SpellStore,
};
use wow_entities::{AuraApplicationLikeCpp, Creature, MapObjectRecord, Player, SpellCastMetadata};
use wow_map::MapManager;
use wow_packet::ServerPacket;
use wow_packet::packets::spell::{CastFailed, SpellCastVisual};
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
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::canonical_creatures::all_canonical_creatures_selection_like_cpp;
use wow_world_creature::run_creature_spell_phase_on_manager_like_cpp;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_entities::creature_aggro_contracts::CreatureSpellTickOutcomeLikeCpp;
use wow_world_spell::{
    PlayerCastPublicationPhaseLikeCpp, SpellbookHostLikeCpp, player_cast_publication_like_cpp,
    take_spell_power_like_cpp,
};
use wow_world_test_support::creature_ai::creature_ai_spell_test_config_like_cpp;

const SPELL_ATTR0_IS_ABILITY: u32 = 0x0000_0010;
const SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL: u32 = 0x0008_0000;
const SPELL_ATTR1_USE_ALL_MANA: u32 = 0x0000_0002;
const SPELL_ATTR3_REQUIRES_OFF_HAND_WEAPON: u32 = 0x0100_0000;
const SPELL_ATTR4_WEAPON_SPEED_COST_SCALING: u32 = 0x0000_0400;
const CAST_FLAG_POWER_LEFT_SELF: u32 = 0x0000_0800;
const SPELLFAMILY_MAGE: u8 = 3;

fn power_row(order_index: u8, power_type: PowerType) -> SpellPowerCostInfoLikeCpp {
    SpellPowerCostInfoLikeCpp {
        order_index,
        power_type: power_type as i8,
        mana_cost: 0,
        mana_cost_per_level: 0,
        mana_per_second: 0,
        power_cost_pct: 0.0,
        power_cost_max_pct: 0.0,
        power_pct_per_second: 0.0,
        required_aura_spell_id: 0,
        optional_cost: 0,
    }
}

fn aura_spell(
    spell_id: i32,
    aura_type: i32,
    base_points: i32,
    misc_1: i32,
    misc_2: i32,
    class_mask: [u32; 4],
) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: 6,
        effect_base_points: base_points,
        effect_bonus_coefficient: 0.0,
        aura_type: Some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: 6,
            effect_aura: aura_type,
            effect_base_points: base_points,
            effect_misc_value_1: misc_1,
            effect_misc_value_2: misc_2,
            effect_spell_class_mask: class_mask,
            ..Default::default()
        }],
    }
}

fn rt_aura(slot: u8, spell_id: i32) -> AuraApplicationLikeCpp {
    AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid: ObjectGuid::EMPTY,
        slot,
        duration_total: 60_000,
        duration_remaining: 60_000,
        stack_count: 1,
        aura_flags: 0,
        effect_mask: 0b01,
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

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw));
        }
    }
    out
}

fn setup_player_session(
    account_id: u32,
    player_guid: ObjectGuid,
    spell_store: Arc<SpellStore>,
    class_options: Arc<SpellClassOptionsStore>,
    shapeshift_forms: Arc<SpellShapeshiftFormStore>,
    power_types: Arc<PowerTypeStore>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    Arc<Mutex<MapManager>>,
) {
    let (_in_tx, packet_rx) = flume::bounded(16);
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();

    let mut session = WorldSession::new(
        account_id,
        format!("P2178Tester{account_id}"),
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

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let pos = Position::new(10.0, 10.0, 0.0, 0.0);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(0, 0);
        let mut player = Player::new(Some(u64::from(account_id)), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player.unit_mut().world_mut().relocate(pos);
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_class(8); // Mage
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(1_000);
        player.unit_mut().set_power_index(PowerType::Mana, Some(0));
        player.unit_mut().set_max_power(PowerType::Mana, 1_000);
        player.unit_mut().set_power(PowerType::Mana, 1_000);
        player.unit_mut().set_create_mana_like_cpp(1_000);
        entry
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    let registry = Arc::new(PlayerRegistry::new());
    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        &format!("Hero{account_id}"),
        account_id,
        0,
        0,
        1,
        8,
        0,
        2,
        "enUS",
        Some(handle),
    );
    let _ = registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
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
            client_visible_guids_like_cpp: SharedClientVisibleGuidsLikeCpp::default(),
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );

    session.set_player_registry(Arc::clone(&registry));
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(realm_tx);
    }
    session.set_state(SessionState::LoggedIn);
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_spell_store(spell_store);
    session.set_spell_class_options_store(class_options);
    session.set_spell_shapeshift_form_store(shapeshift_forms);
    session.set_power_type_store(power_types);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_ids([])));
    session.set_creature_spawn_catalogs_like_cpp(Arc::new(
        CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
    ));

    (session, send_rx, manager)
}

#[test]
fn creature_combat_ai_live_cast_applies_npc_mana_scaler_and_aura_63() {
    const SPELL_ID: u32 = 88_300;
    const AURA_63_ID: i32 = 88_301;

    let mut mana_row = power_row(0, PowerType::Mana);
    mana_row.mana_cost = 100;
    mana_row.optional_cost = 10;
    let spell = SpellInfo {
        spell_id: SPELL_ID as i32,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: 2,
        effect_base_points: 10,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: vec![mana_row],
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: 2,
            implicit_target_1: 6,
            ..Default::default()
        }],
    };
    let mut config = creature_ai_spell_test_config_like_cpp(spell, true, 30.0);
    {
        let spell_store = Arc::get_mut(config.spell_store.as_mut().unwrap()).unwrap();
        spell_store.insert(
            AURA_63_ID,
            aura_spell(
                AURA_63_ID,
                aura_types::SPELL_AURA_MOD_ADDITIONAL_POWER_COST,
                20,
                PowerType::Mana as i32,
                0,
                [0x01, 0, 0, 0],
            ),
        );
        let mut attrs = [0_u32; 15];
        attrs[0] = SPELL_ATTR0_IS_ABILITY | SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL;
        spell_store.insert_spell_misc_attributes_for_difficulty_like_cpp(SPELL_ID as i32, 0, attrs);
        spell_store.insert_spell_hit_metadata_for_difficulty_like_cpp(
            SPELL_ID as i32,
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
        assert_eq!(
            spell_store.load_npc_mana_cost_scaler_str_like_cpp(
                "Level\tScalar\r\n20\t1.000000\r\n80\t2.000000\r\n"
            ),
            2
        );
    }

    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_ID as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: AURA_63_ID,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0; 4],
        },
    ]));

    let levels = Arc::new(SpellLevelsStore::from_entries([SpellLevelsEntry {
        id: 1,
        difficulty_id: 0,
        base_level: 20,
        max_level: 80,
        spell_level: 20,
        max_passive_aura_level: 0,
        spell_id: SPELL_ID,
    }]));

    config.spell_levels_store = Some(levels);
    config.spell_class_options_store = Some(class_options);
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

    let mut manager = MapManager::new(300_000, 10);
    let creature_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 88_300, 1);
    let victim_guid = ObjectGuid::create_player(1, 88_301);
    {
        let _ = manager.create_world_map(0, 0);
        let mut p = Player::new(Some(1), false);
        p.unit_mut().world_mut().object_mut().create(victim_guid);
        p.unit_mut().world_mut().set_map(0, 0).unwrap();
        p.unit_mut()
            .world_mut()
            .relocate(Position::new(12.0, 10.0, 0.0, 0.0));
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
        c.unit_mut().set_max_power(PowerType::Mana, 500);
        c.unit_mut().set_power(PowerType::Mana, 500);
        c.unit_mut().world_mut().object_mut().add_to_world();
        c.set_ai_identity_names_runtime_like_cpp("TurretAI", "");
        c.set_spell(0, SPELL_ID);
        c.enter_combat(victim_guid);
        c.unit_mut()
            .subsystems_mut()
            .combat
            .add_threat(victim_guid, 100.0);
        c.ai_ownership_mut().last_swing_ms = 0;
        c.ai_ownership_mut().swing_timer_ms = 0;
        c.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(rt_aura(0, AURA_63_ID));
        c.unit_mut()
            .subsystems_mut()
            .auras
            .set_spell_cast_log_aura_authority_inert_like_cpp(true);
        c.unit_mut()
            .subsystems_mut()
            .auras
            .set_spell_hit_aura_authority_inert_like_cpp(true);
        manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }

    // Base pass: 100 scaled by 2.0/1.0 = 200.
    // Optional pass: (10 optional + 20 aura 63) = 30 scaled by 2.0/1.0 = 60.
    // Total debited = 260 -> remaining mana 500 - 260 = 240.
    let (maps, objects) = all_canonical_creatures_selection_like_cpp(&manager);
    let mut outcome = CreatureSpellTickOutcomeLikeCpp::default();
    run_creature_spell_phase_on_manager_like_cpp(
        &mut manager,
        &maps,
        &objects,
        &config,
        &mut outcome,
    );
    assert_eq!(outcome.casts_ready, 1, "outcome={outcome:?}");
    let mana_after = manager
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(creature_guid, |c| c.unit().get_power(PowerType::Mana))
        .unwrap();
    assert_eq!(mana_after, 240);

    let full_bytes = outcome
        .plan
        .events
        .iter()
        .find_map(|event| match &event.recipients {
            RecipientRule::NearbyVisibleDurableSpellCast {
                full_go_packet_bytes,
                ..
            } => Some(full_go_packet_bytes.as_slice()),
            _ => None,
        })
        .expect("committed cast should publish NearbyVisibleDurableSpellCast");
    let mut expected_log_row = Vec::with_capacity(12);
    expected_log_row.extend_from_slice(&(PowerType::Mana as i32).to_le_bytes());
    expected_log_row.extend_from_slice(&240_i32.to_le_bytes());
    expected_log_row.extend_from_slice(&260_i32.to_le_bytes());
    assert!(
        full_bytes
            .windows(expected_log_row.len())
            .any(|w| w == expected_log_row.as_slice()),
        "SMSG_SPELL_GO log must record post-TakePower (Mana=0, amount=240, cost=260)"
    );
}

#[test]
fn player_session_calc_power_cost_health_aura_63_spell_mod_and_weapon_speed() {
    const SPELL_OPT_MOD: i32 = 88_400;
    const SPELL_OPT_IGNORE: i32 = 88_401;
    const SPELL_HEALTH_TAP: i32 = 88_402;
    const SPELL_USE_ALL: i32 = 88_403;
    const SPELL_SHIV: i32 = 88_404;
    const AURA_ADD_63: i32 = 88_410;
    const AURA_FLAT_107: i32 = 88_411;
    const AURA_PCT_108: i32 = 88_412;
    const AURA_REQ: i32 = 88_413;

    let mut store = SpellStore::new();
    let mut opt_row = power_row(0, PowerType::Mana);
    opt_row.mana_cost = 100;
    opt_row.optional_cost = 20;
    let spell_opt_mod = SpellInfo {
        spell_id: SPELL_OPT_MOD,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: 2,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: vec![opt_row.clone()],
        effects: Vec::new(),
    };
    let mut spell_opt_ignore = spell_opt_mod.clone();
    spell_opt_ignore.spell_id = SPELL_OPT_IGNORE;

    let mut hp_row = power_row(0, PowerType::Health);
    hp_row.mana_cost = 300;
    let spell_health = SpellInfo {
        spell_id: SPELL_HEALTH_TAP,
        power_costs: vec![hp_row],
        ..spell_opt_mod.clone()
    };

    let mut all_row = power_row(0, PowerType::Mana);
    all_row.required_aura_spell_id = AURA_REQ;
    let spell_use_all = SpellInfo {
        spell_id: SPELL_USE_ALL,
        power_costs: vec![all_row],
        ..spell_opt_mod.clone()
    };

    let mut shiv_row = power_row(0, PowerType::Mana);
    shiv_row.mana_cost = 20;
    let spell_shiv = SpellInfo {
        spell_id: SPELL_SHIV,
        power_costs: vec![shiv_row],
        ..spell_opt_mod.clone()
    };

    store.insert(SPELL_OPT_MOD, spell_opt_mod.clone());
    store.insert(SPELL_OPT_IGNORE, spell_opt_ignore.clone());
    store.insert(SPELL_HEALTH_TAP, spell_health.clone());
    store.insert(SPELL_USE_ALL, spell_use_all.clone());
    store.insert(SPELL_SHIV, spell_shiv.clone());
    store.insert(
        AURA_ADD_63,
        aura_spell(
            AURA_ADD_63,
            aura_types::SPELL_AURA_MOD_ADDITIONAL_POWER_COST,
            40,
            PowerType::Mana as i32,
            0,
            [0x01, 0, 0, 0],
        ),
    );
    store.insert(
        AURA_FLAT_107,
        aura_spell(
            AURA_FLAT_107,
            aura_types::SPELL_AURA_ADD_FLAT_MODIFIER,
            -20,
            SpellModOp::PowerCost0 as i32,
            0,
            [0x01, 0, 0, 0],
        ),
    );
    store.insert(
        AURA_PCT_108,
        aura_spell(
            AURA_PCT_108,
            aura_types::SPELL_AURA_ADD_PCT_MODIFIER,
            -50,
            SpellModOp::PowerCost0 as i32,
            0,
            [0x01, 0, 0, 0],
        ),
    );

    let mut ignore_attrs = [0_u32; 15];
    ignore_attrs[3] = attributes::SPELL_ATTR3_IGNORE_CASTER_MODIFIERS;
    store.insert_spell_misc_attributes_for_difficulty_like_cpp(SPELL_OPT_IGNORE, 0, ignore_attrs);

    let mut all_attrs = [0_u32; 15];
    all_attrs[1] = SPELL_ATTR1_USE_ALL_MANA;
    store.insert_spell_misc_attributes_for_difficulty_like_cpp(SPELL_USE_ALL, 0, all_attrs);

    let mut shiv_attrs = [0_u32; 15];
    shiv_attrs[3] = SPELL_ATTR3_REQUIRES_OFF_HAND_WEAPON;
    shiv_attrs[4] = SPELL_ATTR4_WEAPON_SPEED_COST_SCALING;
    store.insert_spell_misc_attributes_for_difficulty_like_cpp(SPELL_SHIV, 0, shiv_attrs);

    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_OPT_MOD,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_OPT_IGNORE,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: AURA_ADD_63,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 4,
            spell_id: AURA_FLAT_107,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 5,
            spell_id: AURA_PCT_108,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0; 4],
        },
    ]));
    let shapeshift_forms = Arc::new(SpellShapeshiftFormStore::from_entries([
        SpellShapeshiftFormEntry {
            id: 1,
            name: "Cat".into(),
            creature_type: 0,
            flags: 0,
            attack_icon_file_id: 0,
            bonus_action_bar: 0,
            combat_round_time: 1_000,
            damage_variance: 0.0,
            mount_type_id: 0,
            creature_display_id: [0; 4],
            preset_spell_id: [0; wow_data::MAX_SHAPESHIFT_SPELLS],
        },
    ]));
    let power_types = Arc::new(PowerTypeStore::from_entries([PowerTypeEntry {
        id: 1,
        name_global_string_tag: String::new(),
        cost_global_string_tag: String::new(),
        power_type_enum: PowerType::Mana as i8,
        min_power: 0,
        max_base_power: 1_000,
        center_power: 0,
        default_power: 0,
        display_modifier: 1,
        regen_interrupt_time_ms: 0,
        regen_peace: 0.0,
        regen_combat: 0.0,
        flags: 0,
    }]));

    let player_guid = ObjectGuid::create_player(1, 88_499);
    let (mut session, send_rx, manager) = setup_player_session(
        884,
        player_guid,
        Arc::new(store),
        class_options,
        shapeshift_forms,
        power_types,
    );
    let cast_id = ObjectGuid::new(0, 88_400);
    let visual = SpellCastVisual::default();

    let player_mana = |mgr: &Arc<Mutex<MapManager>>| {
        mgr.lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .get_power(PowerType::Mana)
    };
    let player_hp = |mgr: &Arc<Mutex<MapManager>>| {
        mgr.lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .unit()
            .data()
            .health
    };

    // Install aura 63 (+40 optional), flat SpellMod 107 (-20), pct SpellMod 108 (-50%).
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.unit_mut()
            .set_base_attack_time_like_cpp(WeaponAttackType::OffAttack, 1_400);
        let auras = &mut p.unit_mut().subsystems_mut().auras;
        auras.insert_runtime_application_like_cpp(rt_aura(0, AURA_ADD_63));
        auras.insert_runtime_application_like_cpp(rt_aura(1, AURA_FLAT_107));
        auras.insert_runtime_application_like_cpp(rt_aura(2, AURA_PCT_108));
    }

    // 1. SPELL_OPT_MOD: Base (100 - 20) * 0.5 = 40; Optional (20 + 40) * 0.5 = 30 -> total 70.
    // Mana: 1000 -> 930.
    assert!(take_spell_power_like_cpp(
        &mut session,
        &spell_opt_mod,
        cast_id,
        SPELL_OPT_MOD,
        &visual,
    ));
    assert_eq!(player_mana(&manager), 930);

    // 2. SPELL_OPT_IGNORE: SPELL_ATTR3_IGNORE_CASTER_MODIFIERS bypasses SpellMod 107/108:
    // Base 100 + Optional (20 + 40) = 160 -> Mana 930 -> 770.
    assert!(take_spell_power_like_cpp(
        &mut session,
        &spell_opt_ignore,
        cast_id,
        SPELL_OPT_IGNORE,
        &visual,
    ));
    assert_eq!(player_mana(&manager), 770);

    // 3. SPELL_SHIV (weapon speed scaling): OH 1400 ms -> base 20+14=34, opt 14 -> 48 -> 770 -> 722.
    assert!(take_spell_power_like_cpp(
        &mut session,
        &spell_shiv,
        cast_id,
        SPELL_SHIV,
        &visual,
    ));
    assert_eq!(player_mana(&manager), 722);

    // Shapeshift form 1 (CombatRoundTime 1000 ms) -> base 20+10=30, opt 10 -> 40 -> 722 -> 682.
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.unit_mut().set_shapeshift_form_id_like_cpp(1);
    }
    assert!(take_spell_power_like_cpp(
        &mut session,
        &spell_shiv,
        cast_id,
        SPELL_SHIV,
        &visual,
    ));
    assert_eq!(player_mana(&manager), 682);

    // 4. SPELL_HEALTH_TAP (300 HP):
    // Health-only spell omits CAST_FLAG_POWER_LEFT_SELF (`Spell.cpp:4784`).
    let (pub_data, pub_flags) = player_cast_publication_like_cpp(
        &session,
        &spell_health,
        &SpellCastMetadata::default(),
        PlayerCastPublicationPhaseLikeCpp::Go,
    );
    assert_eq!(pub_flags & CAST_FLAG_POWER_LEFT_SELF, 0);
    assert!(pub_data.remaining_power.is_empty());

    // With 300 HP (hp <= 300): CheckPower rejects with SpellCastResult::CasterAurastate!
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.unit_mut().set_health(300);
    }
    let _ = drain_packets(&send_rx);
    let check_ok = {
        let (state, mut hub) = session.split_spell_state_mut();
        state.check_spell_power_like_cpp(
            &mut hub,
            &spell_health,
            cast_id,
            SPELL_HEALTH_TAP,
            &visual,
        )
    };
    assert!(!check_ok);
    let cast_failed_bytes = drain_packets(&send_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::CastFailed as u16)
        .map(|(_, bytes)| bytes)
        .expect("SMSG_CAST_FAILED must be emitted for insufficient Health");
    let expected_failed_bytes = CastFailed {
        cast_id,
        spell_id: SPELL_HEALTH_TAP,
        visual: visual.clone(),
        reason: SpellCastResult::CasterAurastate as i32,
        fail_arg1: 0,
        fail_arg2: 0,
    }
    .to_bytes();
    assert_eq!(
        cast_failed_bytes, expected_failed_bytes,
        "SMSG_CAST_FAILED must encode SpellCastResult::CasterAurastate for insufficient Health"
    );

    // With 500 HP (hp > 300): TakePower succeeds and debits 300 -> 200 HP.
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.unit_mut().set_health(500);
    }
    assert!(take_spell_power_like_cpp(
        &mut session,
        &spell_health,
        cast_id,
        SPELL_HEALTH_TAP,
        &visual,
    ));
    assert_eq!(player_hp(&manager), 200);

    // 5. SPELL_USE_ALL with RequiredAuraSpellID:
    // Without AURA_REQ -> cost row skipped, mana stays 682, CAST_FLAG_POWER_LEFT_SELF absent.
    let (_, flags_no_req) = player_cast_publication_like_cpp(
        &session,
        &spell_use_all,
        &SpellCastMetadata::default(),
        PlayerCastPublicationPhaseLikeCpp::Go,
    );
    assert_eq!(flags_no_req & CAST_FLAG_POWER_LEFT_SELF, 0);
    assert!(take_spell_power_like_cpp(
        &mut session,
        &spell_use_all,
        cast_id,
        SPELL_USE_ALL,
        &visual,
    ));
    assert_eq!(player_mana(&manager), 682);

    // With AURA_REQ -> drains ALL 682 Mana -> 0, and CAST_FLAG_POWER_LEFT_SELF is set!
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(rt_aura(9, AURA_REQ));
    }
    let (pub_use_all, flags_with_req) = player_cast_publication_like_cpp(
        &session,
        &spell_use_all,
        &SpellCastMetadata::default(),
        PlayerCastPublicationPhaseLikeCpp::Go,
    );
    assert_ne!(flags_with_req & CAST_FLAG_POWER_LEFT_SELF, 0);
    assert_eq!(pub_use_all.remaining_power.len(), 1);
    assert_eq!(pub_use_all.remaining_power[0].amount, 682);
    assert!(take_spell_power_like_cpp(
        &mut session,
        &spell_use_all,
        cast_id,
        SPELL_USE_ALL,
        &visual,
    ));
    assert_eq!(player_mana(&manager), 0);
}
