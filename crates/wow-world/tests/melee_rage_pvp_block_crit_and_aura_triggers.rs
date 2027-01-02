// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.148 end-to-end integration tests (`L4` / `#48`):
//! 1. Live `Unit::RewardRage` (`Unit.cpp:858-866, 12324-12334`) in `run_player_melee_phase_on_manager_like_cpp`:
//!    main-hand + off-hand Rage generation scaled by `SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT` (`213`),
//!    `SPELL_AURA_MOD_POWER_GAIN_PCT` (`329`), and `Rate.Rage.Gain` (`rate_power_rage_income`),
//!    with negative control for non-Rage (`PowerType::Mana`) attackers.
//! 2. PvP player-victim melee block & `SPELL_AURA_MOD_BLOCK_CRIT_CHANCE` (`253`, `Unit::isBlockCritical`,
//!    `Unit.cpp:2454-2459`) in `run_player_melee_phase_on_manager_like_cpp`.
//! 3. Live runtime trigger consumers:
//!    - `SPELL_AURA_TRIGGER_SPELL_ON_EXPIRE` (`495`, `AURA_REMOVE_BY_EXPIRE` only; manual cancel does NOT trigger)
//!    - `SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT` (`468`, initial apply + downward threshold crossing, no re-trigger)
//!    - `SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT` (`328`) & `SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT` (`396`)
//!      (power crossing upward via `set_power`, no re-trigger).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use wow_constants::{DeathState, InventoryType, PowerType, UnitState, WeaponAttackType};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::character_progression::{ChrRacesEntry, ChrRacesStore};
use wow_data::map::{MAP_COMMON, MapEntry, MapStore};
use wow_data::spell::aura_types::{
    SPELL_AURA_DUMMY, SPELL_AURA_MOD_BLOCK_CRIT_CHANCE, SPELL_AURA_MOD_POWER_GAIN_PCT,
    SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT, SPELL_AURA_TRIGGER_SPELL_ON_EXPIRE,
    SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT, SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT,
    SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT,
};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellCategoryStore,
    SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, Creature, EQUIPMENT_SLOT_OFFHAND, Item, MapObjectRecord, Player,
    PlayerEffectiveCombatStatsLikeCpp, PlayerInventoryItem, RepresentedAuraEffectAmountLikeCpp,
    SpellCastMetadata,
};
use wow_map::{MapKey, MapManager};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureAggroConfigLikeCpp, WorldSession};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistration,
    PlayerRegistry, PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::{
    PlayerMeleeAttackerSnapshotLikeCpp, PlayerMeleePhaseStateLikeCpp,
    PlayerMeleeTickOutcomeLikeCpp, run_player_melee_phase_on_manager_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    AURA_TRIGGER_HEALTH_BELOW_LIKE_CPP, AURA_TRIGGER_POWER_GAIN_LIKE_CPP, AuraHostLikeCpp,
    drain_and_execute_aura_trigger_spells_like_cpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    tick_auras_expiry_only,
};

#[allow(clippy::too_many_arguments)]
fn db2_aura_effect(
    id: u32,
    spell_id: i32,
    aura: i32,
    bp: i32,
    m1: i32,
    m2: i32,
    trigger_spell: i32,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect: SPELL_EFFECT_APPLY_AURA,
        effect_aura: aura as i16,
        effect_aura_period: 0,
        effect_attributes: 0,
        effect_amplitude: 0.0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_item_type: 0,
        effect_mechanic: 0,
        effect_points_per_resource: 0.0,
        effect_pos_facing: 0.0,
        effect_real_points_per_level: 0.0,
        effect_trigger_spell: trigger_spell,
        bonus_coefficient_from_ap: 0.0,
        pvp_multiplier: 1.0,
        coefficient: 0.0,
        variance: 0.0,
        resource_coefficient: 0.0,
        group_size_base_points_coefficient: 0.0,
        effect_base_points: bp,
        effect_die_sides: 0,
        effect_misc_value: [m1, m2],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
    }
}

fn build_store(
    specs: Vec<(i32, SpellEffectDb2Entry)>,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|(id, _)| (*id as u32, 0u8)),
    );
    let (mut cats, mut miscs, mut effs) = (Vec::new(), Vec::new(), Vec::new());
    for (idx, (sid, eff)) in specs.into_iter().enumerate() {
        store.insert(
            sid,
            SpellInfo {
                spell_id: sid,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: eff.effect,
                effect_base_points: eff.effect_base_points,
                effect_bonus_coefficient: 0.0,
                aura_type: (eff.effect_aura != 0).then_some(i32::from(eff.effect_aura)),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: eff.effect,
                    effect_aura: i32::from(eff.effect_aura),
                    effect_base_points: eff.effect_base_points,
                    effect_misc_value_1: eff.effect_misc_value[0],
                    effect_misc_value_2: eff.effect_misc_value[1],
                    effect_trigger_spell: eff.effect_trigger_spell,
                    ..Default::default()
                }],
            },
        );
        effs.push(eff);
        cats.push(SpellCategoriesEntry {
            id: (idx + 1) as u32,
            spell_id: sid as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 1,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
        });
        miscs.push(SpellMiscEntry {
            id: (idx + 1) as u32,
            attributes: [0; 15],
            difficulty_id: 0,
            casting_time_index: 0,
            duration_index: 0,
            range_index: 0,
            school_mask: 1,
            speed: 0.0,
            launch_delay: 0.0,
            min_duration: 0.0,
            spell_icon_file_data_id: 0,
            active_icon_file_data_id: 0,
            content_tuning_id: 0,
            show_future_spell_player_condition_id: 0,
            spell_id: sid as u32,
        });
    }
    let misc_store = Arc::new(SpellMiscStore::from_entries(miscs.clone()));
    let hydrated = Arc::new(store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(cats),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries(effs),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    (hydrated, misc_store)
}

fn aura_app(slot: u8, spell_id: i32, caster: ObjectGuid, amount: i32) -> AuraApplicationLikeCpp {
    AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid: caster,
        slot,
        duration_total: 60_000,
        duration_remaining: 60_000,
        stack_count: 1,
        aura_flags: 0,
        effect_mask: 0x01,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: amount,
        represented_effect_amounts: vec![RepresentedAuraEffectAmountLikeCpp {
            effect_index: 0,
            amount,
        }],
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    }
}

fn register_attacker(registry: &PlayerRegistry, guid: ObjectGuid) -> PlayerRegistration {
    let (send_tx, _rx) = flume::unbounded();
    let (command_tx, _crx) = flume::unbounded();
    let (phase_tx, _prx) = flume::unbounded();
    let reg = PlayerSessionRegistrationLikeCpp {
        identity: PlayerDirectoryIdentityLikeCpp::new("P2148", 1, 0, 1, 1, 0, 2),
        placement: PlayerDirectoryPlacementLikeCpp {
            map_id: 0,
            instance_id: 0,
            position: Position::new(10.0, 10.0, 0.0, 0.0),
            is_in_world: true,
            level: 80,
            is_alive: true,
        },
        active_loot_rolls: Vec::new(),
        realm_send_tx: send_tx.clone(),
        send_tx,
        command_tx,
        session_phase_tx: phase_tx,
        durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
            DurableCreatureRuntimeCommandsLikeCpp::default(),
        )),
        client_visible_guids_like_cpp: SharedClientVisibleGuidsLikeCpp::default(),
        client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
        advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
        visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
    };
    registry.register_or_replace(guid, reg, Default::default())
}

fn make_melee_player(
    guid: ObjectGuid,
    display_power: PowerType,
    pos: Position,
    dual_wield: bool,
    stats: PlayerEffectiveCombatStatsLikeCpp,
) -> Box<Player> {
    let mut player = Box::new(Player::new(Some(1), false));
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().set_race(1);
    player.unit_mut().set_class(1);
    player.unit_mut().set_level(80);
    player.unit_mut().set_max_health(10_000);
    player.unit_mut().set_health(10_000);
    player.unit_mut().set_death_state(DeathState::Alive);
    player.unit_mut().set_display_power(display_power);
    player.unit_mut().set_power_index(display_power, Some(0));
    player.unit_mut().set_max_power(display_power, 1_000);
    player.unit_mut().set_power(display_power, 0);
    player
        .unit_mut()
        .set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 2_000);
    player
        .unit_mut()
        .set_base_attack_time_like_cpp(WeaponAttackType::OffAttack, 2_000);
    player
        .unit_mut()
        .set_weapon_damage(WeaponAttackType::BaseAttack, 100.0, 100.0);
    player
        .unit_mut()
        .set_weapon_damage(WeaponAttackType::OffAttack, 100.0, 100.0);
    if dual_wield {
        let oh_guid = ObjectGuid::create_item(1, 900_148);
        let mut item = Item::new(0);
        item.object_mut().create(oh_guid);
        item.object_mut().set_entry(19019);
        player
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .insert(oh_guid, item);
        player
            .inventory_runtime_mut_like_cpp()
            .inventory_items_mut()
            .insert(
                EQUIPMENT_SLOT_OFFHAND,
                PlayerInventoryItem {
                    guid: oh_guid,
                    entry_id: 19019,
                    db_guid: 900_148,
                    inventory_type: Some(InventoryType::WeaponOffhand as u8),
                },
            );
    }
    player.replace_effective_combat_stats_like_cpp(stats);
    player.unit_mut().world_mut().relocate(pos);
    player
}

#[test]
fn p2_148_live_melee_reward_rage_scales_with_aura_213_329_and_rate_and_skips_mana() {
    const SPELL_RAGE_BONUS_213: i32 = 148_001;
    const SPELL_POWER_GAIN_329: i32 = 148_002;

    let (spell_store, _misc) = build_store(vec![
        (
            SPELL_RAGE_BONUS_213,
            db2_aura_effect(
                1,
                SPELL_RAGE_BONUS_213,
                SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT,
                50,
                0,
                0,
                0,
            ),
        ),
        (
            SPELL_POWER_GAIN_329,
            db2_aura_effect(
                2,
                SPELL_POWER_GAIN_329,
                SPELL_AURA_MOD_POWER_GAIN_PCT,
                20,
                i32::from(PowerType::Rage as i8),
                0,
                0,
            ),
        ),
    ]);

    let warrior_guid = ObjectGuid::create_player(1, 148_01);
    let mage_guid = ObjectGuid::create_player(1, 148_02);
    let creature_guid = ObjectGuid::create_creature_like_cpp(1, 0, 100, 148_10);

    let mut manager = MapManager::new(300_000, 10);
    manager.create_world_map(0, 0);
    let registry = PlayerRegistry::new();

    let mut warrior = make_melee_player(
        warrior_guid,
        PowerType::Rage,
        Position::new(10.0, 10.0, 0.0, 0.0),
        true,
        PlayerEffectiveCombatStatsLikeCpp {
            melee_hit_chance_pct: 100.0,
            ..Default::default()
        },
    );
    warrior
        .unit_mut()
        .subsystems_mut()
        .auras
        .insert_runtime_application_like_cpp(aura_app(0, SPELL_RAGE_BONUS_213, warrior_guid, 50));
    warrior
        .unit_mut()
        .subsystems_mut()
        .auras
        .insert_runtime_application_like_cpp(aura_app(1, SPELL_POWER_GAIN_329, warrior_guid, 20));
    let _ = warrior
        .unit_mut()
        .attack_like_cpp(creature_guid, true, true, true);
    warrior
        .unit_mut()
        .add_unit_state(UnitState::MELEE_ATTACKING.bits());
    warrior
        .unit_mut()
        .set_attack_timer(WeaponAttackType::BaseAttack, 0);
    warrior
        .unit_mut()
        .set_attack_timer(WeaponAttackType::OffAttack, 0);

    let mut mage = make_melee_player(
        mage_guid,
        PowerType::Mana,
        Position::new(10.0, 10.0, 0.0, 0.0),
        false,
        PlayerEffectiveCombatStatsLikeCpp {
            melee_hit_chance_pct: 100.0,
            ..Default::default()
        },
    );
    let _ = mage
        .unit_mut()
        .attack_like_cpp(creature_guid, true, true, true);
    mage.unit_mut()
        .add_unit_state(UnitState::MELEE_ATTACKING.bits());
    mage.unit_mut()
        .set_attack_timer(WeaponAttackType::BaseAttack, 0);

    let h_war = manager.install_detached_player_like_cpp(warrior).unwrap();
    let h_mage = manager.install_detached_player_like_cpp(mage).unwrap();
    manager
        .attach_player_like_cpp(
            h_war,
            MapKey::new(0, 0),
            Position::new(10.0, 10.0, 0.0, 0.0),
        )
        .unwrap();
    manager
        .attach_player_like_cpp(
            h_mage,
            MapKey::new(0, 0),
            Position::new(10.0, 10.0, 0.0, 0.0),
        )
        .unwrap();

    let mut creature = Creature::new(false);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(creature_guid);
    creature.unit_mut().world_mut().object_mut().set_entry(100);
    creature.unit_mut().set_level(80);
    creature.unit_mut().set_max_health(100_000);
    creature.unit_mut().set_health(100_000);
    creature.unit_mut().set_death_state(DeathState::Alive);
    creature.unit_mut().world_mut().set_map(0, 0).unwrap();
    creature
        .unit_mut()
        .world_mut()
        .relocate(Position::new(11.0, 10.0, 0.0, std::f32::consts::PI));
    creature.add_unit_type_mask_like_cpp(wow_entities::UNIT_MASK_TOTEM);
    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();

    let config = CreatureAggroConfigLikeCpp {
        spell_store: Some(spell_store),
        rate_power_rage_income: 2.0,
        ..Default::default()
    };
    let attackers = vec![
        PlayerMeleeAttackerSnapshotLikeCpp {
            registration: register_attacker(&registry, warrior_guid),
            player_guid: warrior_guid,
            map_id: 0,
            instance_id: 0,
            in_combat_mirror: true,
            tap_group_guids: Vec::new(),
        },
        PlayerMeleeAttackerSnapshotLikeCpp {
            registration: register_attacker(&registry, mage_guid),
            player_guid: mage_guid,
            map_id: 0,
            instance_id: 0,
            in_combat_mirror: true,
            tap_group_guids: Vec::new(),
        },
    ];
    let mut phase_state = PlayerMeleePhaseStateLikeCpp::default();
    let mut outcome = PlayerMeleeTickOutcomeLikeCpp::default();
    // Tick 1: MH swings (+108 Rage) and arms the 200ms C++ off-hand display delay (`ATTACK_DISPLAY_DELAY_LIKE_CPP_MS`).
    run_player_melee_phase_on_manager_like_cpp(
        &mut manager,
        &attackers,
        50,
        &mut phase_state,
        &config,
        &mut outcome,
    );
    let war_rage_after_mh = manager
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(warrior_guid)
        .unwrap()
        .unit()
        .get_power(PowerType::Rage);
    assert_eq!(
        war_rage_after_mh, 108,
        "Warrior MH RewardRage should be 108 (base 3 * 1.5 * 2.0 * 10 * 1.2)"
    );

    // Tick 2 (250ms later): OH display delay elapses and OH swings (+36 Rage -> total 144).
    run_player_melee_phase_on_manager_like_cpp(
        &mut manager,
        &attackers,
        250,
        &mut phase_state,
        &config,
        &mut outcome,
    );

    // MH: base_rage = (2000/1000 * 1.75) as u32 = 3; reward_rage(3, +50%, 2.0) = 90; *1.20 (329) = 108.
    // OH: base_rage = 3 / 2 = 1; reward_rage(1, +50%, 2.0) = 30; *1.20 (329) = 36.
    // Total Rage = 144.
    let map = manager.find_map(0, 0).unwrap().map();
    let war_rage = map
        .get_typed_player(warrior_guid)
        .unwrap()
        .unit()
        .get_power(PowerType::Rage);
    assert_eq!(
        war_rage, 144,
        "Warrior MH+OH RewardRage should be 108 + 36 = 144"
    );

    let mage_mana = map
        .get_typed_player(mage_guid)
        .unwrap()
        .unit()
        .get_power(PowerType::Mana);
    assert_eq!(
        mage_mana, 0,
        "Mana attacker must not receive Rage from melee hits"
    );
}

#[test]
fn p2_148_pvp_player_victim_block_and_block_crit_253_double_block_reduction() {
    const SPELL_BLOCK_CRIT_253: i32 = 148_010;
    let (spell_store, _misc) = build_store(vec![(
        SPELL_BLOCK_CRIT_253,
        db2_aura_effect(
            1,
            SPELL_BLOCK_CRIT_253,
            SPELL_AURA_MOD_BLOCK_CRIT_CHANCE,
            100,
            0,
            0,
            0,
        ),
    )]);

    let run_single_pvp_swing = |with_block_crit_aura: bool| -> (u32, i32) {
        let attacker_guid = ObjectGuid::create_player(1, 148_21);
        let victim_guid = ObjectGuid::create_player(1, 148_22);
        let mut manager = MapManager::new(300_000, 10);
        manager.create_world_map(0, 0);
        let registry = PlayerRegistry::new();

        let mut attacker = make_melee_player(
            attacker_guid,
            PowerType::Rage,
            Position::new(10.0, 10.0, 0.0, 0.0),
            false,
            PlayerEffectiveCombatStatsLikeCpp {
                melee_hit_chance_pct: 100.0,
                ..Default::default()
            },
        );
        // C++ `Player::GetBlockPercent` (`Player.cpp:25288-25298`) returns a 0.0..=0.85 fraction
        // that `CalculatePct(damage, pct)` divides by 100 (`0.5%` with `shield_block=1, K=1.0`).
        attacker
            .unit_mut()
            .set_weapon_damage(WeaponAttackType::BaseAttack, 10_000.0, 10_000.0);
        let _ = attacker
            .unit_mut()
            .attack_like_cpp(victim_guid, true, true, true);
        attacker
            .unit_mut()
            .add_unit_state(UnitState::MELEE_ATTACKING.bits());
        attacker
            .unit_mut()
            .set_attack_timer(WeaponAttackType::BaseAttack, 0);

        let mut victim = make_melee_player(
            victim_guid,
            PowerType::Rage,
            Position::new(11.0, 10.0, 0.0, std::f32::consts::PI),
            false,
            PlayerEffectiveCombatStatsLikeCpp {
                block_pct: 100.0,
                shield_block: 1,
                armor: 0,
                ..Default::default()
            },
        );
        if with_block_crit_aura {
            victim
                .unit_mut()
                .subsystems_mut()
                .auras
                .insert_runtime_application_like_cpp(aura_app(
                    0,
                    SPELL_BLOCK_CRIT_253,
                    victim_guid,
                    100,
                ));
        }

        let ha = manager.install_detached_player_like_cpp(attacker).unwrap();
        let hv = manager.install_detached_player_like_cpp(victim).unwrap();
        manager
            .attach_player_like_cpp(ha, MapKey::new(0, 0), Position::new(10.0, 10.0, 0.0, 0.0))
            .unwrap();
        manager
            .attach_player_like_cpp(
                hv,
                MapKey::new(0, 0),
                Position::new(11.0, 10.0, 0.0, std::f32::consts::PI),
            )
            .unwrap();

        let config = CreatureAggroConfigLikeCpp {
            spell_store: Some(Arc::clone(&spell_store)),
            ..Default::default()
        };
        let attackers = vec![PlayerMeleeAttackerSnapshotLikeCpp {
            registration: register_attacker(&registry, attacker_guid),
            player_guid: attacker_guid,
            map_id: 0,
            instance_id: 0,
            in_combat_mirror: true,
            tap_group_guids: Vec::new(),
        }];
        let mut phase_state = PlayerMeleePhaseStateLikeCpp::default();
        let mut outcome = PlayerMeleeTickOutcomeLikeCpp::default();
        run_player_melee_phase_on_manager_like_cpp(
            &mut manager,
            &attackers,
            50,
            &mut phase_state,
            &config,
            &mut outcome,
        );
        let swing = outcome
            .commands
            .iter()
            .find(|cmd| cmd.victim_guid == Some(victim_guid))
            .and_then(|cmd| cmd.swings.first())
            .expect("expected PvP melee swing command");
        (swing.damage, swing.blocked)
    };

    let (normal_dmg, normal_blocked) = run_single_pvp_swing(false);
    let (crit_block_dmg, crit_block_blocked) = run_single_pvp_swing(true);

    assert_eq!(
        (normal_dmg, normal_blocked),
        (5_000, 5_000),
        "Normal PvP player block should block 50% (5_000 out of 10_000)"
    );
    assert_eq!(
        (crit_block_dmg, crit_block_blocked),
        (0, 10_000),
        "SPELL_AURA_MOD_BLOCK_CRIT_CHANCE (253) must double PvP blocked amount (10_000 out of 10_000)"
    );
}

fn race_entry_human() -> ChrRacesEntry {
    ChrRacesEntry {
        id: 1,
        client_prefix: "Hu".into(),
        client_file_string: "Human".into(),
        name: "Human".into(),
        flags: 0,
        male_display_id: 49,
        female_display_id: 50,
        high_res_male_display_id: 49,
        high_res_female_display_id: 50,
        res_sickness_spell_id: 15007,
        splash_sound_id: 0,
        create_screen_file_data_id: 0,
        select_screen_file_data_id: 0,
        low_res_screen_file_data_id: 0,
        altered_form_start_visual_kit_id: [0; 3],
        altered_form_finish_visual_kit_id: [0; 3],
        heritage_armor_achievement_id: 0,
        starting_level: 1,
        ui_display_order: 0,
        playable_race_bit: 0,
        female_skeleton_file_data_id: 0,
        male_skeleton_file_data_id: 0,
        helmet_anim_scaling_race_id: 0,
        transmogrify_disabled_slot_mask: 0,
        faction_id: 1,
        cinematic_sequence_id: 0,
        base_language: 7,
        creature_type: 7,
        alliance: 0,
        race_related: 0,
        unaltered_visual_race_id: 0,
        default_class_id: 1,
        neutral_race_id: 0,
    }
}

#[tokio::test]
async fn p2_148_aura_triggers_495_expire_468_health_and_328_396_power() {
    const SPELL_ON_EXPIRE: i32 = 148_100;
    const SPELL_EXPIRE_RESULT: i32 = 148_101;
    const SPELL_ON_HP_BELOW: i32 = 148_110;
    const SPELL_HP_RESULT: i32 = 148_111;
    const SPELL_ON_POWER_PCT: i32 = 148_120;
    const SPELL_POWER_PCT_RESULT: i32 = 148_121;
    const SPELL_ON_POWER_AMT: i32 = 148_130;
    const SPELL_POWER_AMT_RESULT: i32 = 148_131;

    let (spell_store, spell_misc_store) = build_store(vec![
        (
            SPELL_ON_EXPIRE,
            db2_aura_effect(
                1,
                SPELL_ON_EXPIRE,
                SPELL_AURA_TRIGGER_SPELL_ON_EXPIRE,
                0,
                0,
                0,
                SPELL_EXPIRE_RESULT,
            ),
        ),
        (
            SPELL_EXPIRE_RESULT,
            db2_aura_effect(2, SPELL_EXPIRE_RESULT, SPELL_AURA_DUMMY, 1, 0, 0, 0),
        ),
        (
            SPELL_ON_HP_BELOW,
            db2_aura_effect(
                3,
                SPELL_ON_HP_BELOW,
                SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT,
                35,
                AURA_TRIGGER_HEALTH_BELOW_LIKE_CPP,
                0,
                SPELL_HP_RESULT,
            ),
        ),
        (
            SPELL_HP_RESULT,
            db2_aura_effect(4, SPELL_HP_RESULT, SPELL_AURA_DUMMY, 1, 0, 0, 0),
        ),
        (
            SPELL_ON_POWER_PCT,
            db2_aura_effect(
                5,
                SPELL_ON_POWER_PCT,
                SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT,
                50,
                i32::from(PowerType::Rage as i8),
                AURA_TRIGGER_POWER_GAIN_LIKE_CPP,
                SPELL_POWER_PCT_RESULT,
            ),
        ),
        (
            SPELL_POWER_PCT_RESULT,
            db2_aura_effect(6, SPELL_POWER_PCT_RESULT, SPELL_AURA_DUMMY, 1, 0, 0, 0),
        ),
        (
            SPELL_ON_POWER_AMT,
            db2_aura_effect(
                7,
                SPELL_ON_POWER_AMT,
                SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT,
                200,
                i32::from(PowerType::Rage as i8),
                AURA_TRIGGER_POWER_GAIN_LIKE_CPP,
                SPELL_POWER_AMT_RESULT,
            ),
        ),
        (
            SPELL_POWER_AMT_RESULT,
            db2_aura_effect(8, SPELL_POWER_AMT_RESULT, SPELL_AURA_DUMMY, 1, 0, 0, 0),
        ),
    ]);

    let player_guid = ObjectGuid::create_player(1, 148_50);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut player = Box::new(Player::new(Some(1), false));
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(1_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_display_power(PowerType::Rage);
        player.unit_mut().set_power_index(PowerType::Rage, Some(0));
        player.unit_mut().set_max_power(PowerType::Rage, 1_000);
        player.unit_mut().set_power(PowerType::Rage, 0);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), Position::new(10.0, 10.0, 0.0, 0.0))
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, _srx) = flume::unbounded();
    let (rtx, _rrx) = flume::unbounded();
    let mut session = WorldSession::new(
        148,
        "P2148_TRIG".into(),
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
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(rtx);
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.spell_catalogs.spell_misc_store = Some(spell_misc_store);
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
        cat.chr.races_store = Some(Arc::new(ChrRacesStore::from_entries([race_entry_human()])));
        cat.maps.store = Some(Arc::new(MapStore::from_entries([MapEntry {
            id: 0,
            instance_type: MAP_COMMON,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }])));
    }
    session.set_spell_category_store(Arc::new(SpellCategoryStore::from_entries([])));
    session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
    wow_world::session::install_serverside_spell_catalog(
        &mut session,
        Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
    );
    session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
        spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
        ..Default::default()
    });
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_state(SessionState::LoggedIn);

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let creature_spawns = CreatureSpawnCatalogsLikeCpp::default();

    let has_aura = |sess: &WorldSession, sid: i32| -> bool {
        sess.hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .is_some_and(|a| a.values().any(|app| app.spell_id == sid))
    };
    let slot_of = |sess: &WorldSession, sid: i32| -> Option<u8> {
        sess.hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .and_then(|a| {
                a.values()
                    .find(|app| app.spell_id == sid)
                    .map(|app| app.slot)
            })
    };

    // Cast helper executing the real spell pipeline (Spell::EffectApplyAura -> AuraRemovalCxLikeCpp).
    async fn cast_self(
        sess: &mut WorldSession,
        id_gen: &ObjectGuidGenerator,
        spawns: &CreatureSpawnCatalogsLikeCpp,
        player_guid: ObjectGuid,
        sid: i32,
    ) {
        execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            sess,
            id_gen,
            spawns,
            sid,
            player_guid,
            ObjectGuid::EMPTY,
            SpellCastVisual::default(),
            SpellTargetData::default(),
            SpellCastMetadata::default(),
        )
        .await
        .expect("self aura spell cast succeeds");
    }

    // --- 1. Negative test for 495: manual cancel via remove_aura does NOT trigger ---
    cast_self(
        &mut session,
        &item_gen,
        &creature_spawns,
        player_guid,
        SPELL_ON_EXPIRE,
    )
    .await;
    let slot_cancel = slot_of(&session, SPELL_ON_EXPIRE).expect("495 aura applied");
    assert!(session.remove_aura(slot_cancel).is_ok());
    let fired =
        drain_and_execute_aura_trigger_spells_like_cpp(&mut session, &item_gen, &creature_spawns)
            .await;
    assert!(
        fired.is_empty(),
        "Manual aura removal must NOT fire SPELL_AURA_TRIGGER_SPELL_ON_EXPIRE (495)"
    );
    assert!(!has_aura(&session, SPELL_EXPIRE_RESULT));

    // --- 2. Positive test for 495: natural expiry via tick_auras_expiry_only triggers ---
    cast_self(
        &mut session,
        &item_gen,
        &creature_spawns,
        player_guid,
        SPELL_ON_EXPIRE,
    )
    .await;
    let slot_exp = slot_of(&session, SPELL_ON_EXPIRE).expect("495 aura re-applied");
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        let app = p
            .unit_mut()
            .subsystems_mut()
            .auras
            .runtime_application_mut_like_cpp(slot_exp)
            .unwrap();
        app.duration_total = 50;
        app.duration_remaining = 50;
        app.applied_at = Instant::now() - Duration::from_millis(200);
    }
    tick_auras_expiry_only(&mut session);
    let fired =
        drain_and_execute_aura_trigger_spells_like_cpp(&mut session, &item_gen, &creature_spawns)
            .await;
    assert_eq!(
        fired,
        vec![SPELL_EXPIRE_RESULT],
        "Natural expiry must fire 495 trigger spell"
    );
    assert!(has_aura(&session, SPELL_EXPIRE_RESULT));

    // --- 3. Positive + negative tests for 468 (HealthBelowPct 35%) ---
    cast_self(
        &mut session,
        &item_gen,
        &creature_spawns,
        player_guid,
        SPELL_ON_HP_BELOW,
    )
    .await;
    let fired =
        drain_and_execute_aura_trigger_spells_like_cpp(&mut session, &item_gen, &creature_spawns)
            .await;
    assert!(
        fired.is_empty(),
        "468 Below 35% must not fire on apply at full HP"
    );

    // Cross downward 1000 -> 300 (30% <= 35%) -> triggers!
    {
        let mut mgr = manager.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap()
            .unit_mut()
            .set_health(300);
    }
    let fired =
        drain_and_execute_aura_trigger_spells_like_cpp(&mut session, &item_gen, &creature_spawns)
            .await;
    assert_eq!(
        fired,
        vec![SPELL_HP_RESULT],
        "Downward HP crossing 1000->300 must trigger 468"
    );
    assert!(has_aura(&session, SPELL_HP_RESULT));

    // Further drop 300 -> 200 stays below threshold -> must NOT re-trigger!
    {
        let mut mgr = manager.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap()
            .unit_mut()
            .set_health(200);
    }
    let fired =
        drain_and_execute_aura_trigger_spells_like_cpp(&mut session, &item_gen, &creature_spawns)
            .await;
    assert!(
        fired.is_empty(),
        "Staying below 35% (300->200) must not re-trigger 468"
    );

    // --- 4. Positive + negative tests for 328 (PowerPct >= 50%) & 396 (PowerAmount >= 200) ---
    cast_self(
        &mut session,
        &item_gen,
        &creature_spawns,
        player_guid,
        SPELL_ON_POWER_PCT,
    )
    .await;
    cast_self(
        &mut session,
        &item_gen,
        &creature_spawns,
        player_guid,
        SPELL_ON_POWER_AMT,
    )
    .await;
    let fired =
        drain_and_execute_aura_trigger_spells_like_cpp(&mut session, &item_gen, &creature_spawns)
            .await;
    assert!(fired.is_empty(), "328/396 Gain must not fire at 0 Rage");

    // Cross upward 0 -> 250 Rage: triggers 396 (>= 200) ONLY, NOT 328 (25% < 50%).
    {
        let mut mgr = manager.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap()
            .unit_mut()
            .set_power(PowerType::Rage, 250);
    }
    let fired =
        drain_and_execute_aura_trigger_spells_like_cpp(&mut session, &item_gen, &creature_spawns)
            .await;
    assert_eq!(
        fired,
        vec![SPELL_POWER_AMT_RESULT],
        "0->250 Rage must trigger 396 (>= 200) only"
    );
    assert!(has_aura(&session, SPELL_POWER_AMT_RESULT));
    assert!(!has_aura(&session, SPELL_POWER_PCT_RESULT));

    // Cross upward 250 -> 600 Rage: triggers 328 (>= 50%) ONLY, NOT 396 again (old 250 >= 200).
    {
        let mut mgr = manager.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap()
            .unit_mut()
            .set_power(PowerType::Rage, 600);
    }
    let fired =
        drain_and_execute_aura_trigger_spells_like_cpp(&mut session, &item_gen, &creature_spawns)
            .await;
    assert_eq!(
        fired,
        vec![SPELL_POWER_PCT_RESULT],
        "250->600 Rage must trigger 328 (>= 50%) only"
    );
    assert!(has_aura(&session, SPELL_POWER_PCT_RESULT));
}
