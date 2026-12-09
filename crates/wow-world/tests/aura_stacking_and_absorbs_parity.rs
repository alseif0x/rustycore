// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production-linked integration tests for `#32` compiled WITHOUT `cfg(test)`
//! or `test-fixtures`:
//! - Stackable aura refresh & `SpellAuraOptions.CumulativeAura` stacking on
//!   both players and creatures (`SpellAuras.cpp:890-980`), including
//!   `stack_count` scaling in modifier projections and creature periodic DoT ticks.
//! - `SpellGroupStackRule::ExclusiveSameEffect` deduplication
//!   (`Unit::GetHighestExclusiveSameEffectSpellGroupValue`, `Unit.cpp:13332-13354`)
//!   in attack-speed and cast-speed multipliers, plus `Exclusive` and
//!   `ExclusiveHighest` conflict resolution on aura apply.
//! - Creature `SPELL_AURA_SCHOOL_HEAL_ABSORB` (`Unit::CalcHealAbsorb`,
//!   `Unit.cpp:2020-2084`) with `SMSG_SPELL_HEAL_ABSORB_LOG` and shield depletion.
//! - Periodic DoT damage absorb (`SPELL_AURA_SCHOOL_ABSORB`) and periodic HoT
//!   heal absorb (`SPELL_AURA_SCHOOL_HEAL_ABSORB`) on players and creatures,
//!   populating `SMSG_SPELL_PERIODIC_AURA_LOG.absorbed_or_amplitude` and removing
//!   depleted shields.

use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::aura_types::{
    SPELL_AURA_DUMMY, SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK, SPELL_AURA_MOD_MELEE_HASTE,
    SPELL_AURA_PERIODIC_DAMAGE, SPELL_AURA_PERIODIC_HEAL, SPELL_AURA_SCHOOL_ABSORB,
    SPELL_AURA_SCHOOL_HEAL_ABSORB,
};
use wow_data::spell::spell_effect_types::{SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_HEAL};
use wow_data::spell::{SpellEffectInfo, SpellInfo};
use wow_data::spell_db2::{
    SpellAuraOptionsEntry, SpellAuraOptionsStore, SpellCastTimesStore,
    SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore, SpellCooldownsStore,
    SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, MapEntry, MapStore, SpellDurationEntry,
    SpellDurationStore, SpellGroupRowLikeCpp, SpellGroupStackRuleLikeCpp,
    SpellGroupStackRuleRowLikeCpp, SpellGroupStackRuleStoreLikeCpp, SpellGroupStoreLikeCpp,
};
use wow_entities::{Creature, MapObjectRecord, Player, SpellCastMetadata};
use wow_map::{MapManager, PlayerHandle};
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::SpellbookHostLikeCpp;

const MAP_ID: u32 = 0;

// Stackable auras
const SPELL_STACK_HASTE: i32 = 81001; // CumulativeAura=3, +10% melee haste per stack
const SPELL_STACK_DOT: i32 = 81002; // CumulativeAura=3, 50 periodic damage every 1000ms

// Group stacking auras
const SPELL_GRP_SAME_A: i32 = 81011; // ExclusiveSameEffect group 1001: +15% melee haste
const SPELL_GRP_SAME_B: i32 = 81012; // ExclusiveSameEffect group 1001: +30% melee haste
const SPELL_UNGROUPED_HASTE: i32 = 81013; // Ungrouped: +20% melee haste
const SPELL_GRP_CAST_A: i32 = 81014; // ExclusiveSameEffect group 1004: +15% cast speed
const SPELL_GRP_CAST_B: i32 = 81015; // ExclusiveSameEffect group 1004: +30% cast speed
const SPELL_UNGROUPED_CAST: i32 = 81016; // Ungrouped: +20% cast speed
const SPELL_GRP_HIGH_WEAK: i32 = 81021; // ExclusiveHighest group 1002: +20 dummy
const SPELL_GRP_HIGH_MID: i32 = 81022; // ExclusiveHighest group 1002: +40 dummy
const SPELL_GRP_HIGH_STRONG: i32 = 81023; // ExclusiveHighest group 1002: +60 dummy
const SPELL_GRP_EXCL_A: i32 = 81031; // Exclusive group 1003
const SPELL_GRP_EXCL_B: i32 = 81032; // Exclusive group 1003

// Absorbs & periodic ticks
const SPELL_DMG_SHIELD: i32 = 81041; // SPELL_AURA_SCHOOL_ABSORB (all schools 0x7F), pool 100
const SPELL_HEAL_SHIELD: i32 = 81042; // SPELL_AURA_SCHOOL_HEAL_ABSORB (all schools 0x7F), pool 120
const SPELL_DIRECT_HEAL_80: i32 = 81043; // SPELL_EFFECT_HEAL 80
const SPELL_DIRECT_HEAL_100: i32 = 81044; // SPELL_EFFECT_HEAL 100
const SPELL_DOT_70: i32 = 81045; // SPELL_AURA_PERIODIC_DAMAGE 70 every 1000ms
const SPELL_HOT_60: i32 = 81046; // SPELL_AURA_PERIODIC_HEAL 60 every 1000ms
const SPELL_PLAYER_HEAL_SHIELD: i32 = 81047; // SPELL_AURA_SCHOOL_HEAL_ABSORB pool 100

fn build_spell_store() -> Arc<wow_data::SpellStore> {
    // (spell_id, effect_type, aura_type, base_points, misc1, period_ms, target_a)
    let specs: &[(i32, u32, i32, i32, i32, i32, u32)] = &[
        (
            SPELL_STACK_HASTE,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_MELEE_HASTE,
            10,
            0,
            0,
            1,
        ),
        (
            SPELL_STACK_DOT,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_PERIODIC_DAMAGE,
            50,
            0,
            1000,
            6,
        ),
        (
            SPELL_GRP_SAME_A,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_MELEE_HASTE,
            15,
            0,
            0,
            1,
        ),
        (
            SPELL_GRP_SAME_B,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_MELEE_HASTE,
            30,
            0,
            0,
            1,
        ),
        (
            SPELL_UNGROUPED_HASTE,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_MELEE_HASTE,
            20,
            0,
            0,
            1,
        ),
        (
            SPELL_GRP_CAST_A,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK,
            15,
            0,
            0,
            1,
        ),
        (
            SPELL_GRP_CAST_B,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK,
            30,
            0,
            0,
            1,
        ),
        (
            SPELL_UNGROUPED_CAST,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK,
            20,
            0,
            0,
            1,
        ),
        (
            SPELL_GRP_HIGH_WEAK,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_DUMMY,
            20,
            0,
            0,
            1,
        ),
        (
            SPELL_GRP_HIGH_MID,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_DUMMY,
            40,
            0,
            0,
            1,
        ),
        (
            SPELL_GRP_HIGH_STRONG,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_DUMMY,
            60,
            0,
            0,
            1,
        ),
        (
            SPELL_GRP_EXCL_A,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_DUMMY,
            10,
            0,
            0,
            1,
        ),
        (
            SPELL_GRP_EXCL_B,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_DUMMY,
            10,
            0,
            0,
            1,
        ),
        (
            SPELL_DMG_SHIELD,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_SCHOOL_ABSORB,
            100,
            0x7F,
            0,
            6,
        ),
        (
            SPELL_HEAL_SHIELD,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_SCHOOL_HEAL_ABSORB,
            120,
            0x7F,
            0,
            6,
        ),
        (SPELL_DIRECT_HEAL_80, SPELL_EFFECT_HEAL, 0, 80, 0, 0, 6),
        (SPELL_DIRECT_HEAL_100, SPELL_EFFECT_HEAL, 0, 100, 0, 0, 6),
        (
            SPELL_DOT_70,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_PERIODIC_DAMAGE,
            70,
            0,
            1000,
            6,
        ),
        (
            SPELL_HOT_60,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_PERIODIC_HEAL,
            60,
            0,
            1000,
            1,
        ),
        (
            SPELL_PLAYER_HEAL_SHIELD,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_SCHOOL_HEAL_ABSORB,
            100,
            0x7F,
            0,
            1,
        ),
    ];

    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|&(id, _, _, _, _, _, _)| (id as u32, 0u8)),
    );
    let mut categories = Vec::new();
    let mut misc = Vec::new();
    let mut effects = Vec::new();
    let mut next_eff_id = 1u32;

    for (idx, &(spell_id, effect_type, aura_type, bp, misc1, period_ms, target_a)) in
        specs.iter().enumerate()
    {
        let row_id = (idx + 1) as u32;
        let spell_effects = vec![SpellEffectInfo {
            effect_index: 0,
            effect: effect_type,
            effect_aura: aura_type,
            effect_base_points: bp,
            effect_misc_value_1: misc1,
            ..Default::default()
        }];
        let db2_effs = vec![SpellEffectDb2Entry {
            id: next_eff_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            effect_index: 0,
            effect: effect_type,
            effect_aura: aura_type as i16,
            effect_amplitude: 0.0,
            effect_attributes: 0,
            effect_aura_period: period_ms,
            effect_bonus_coefficient: 0.0,
            effect_chain_amplitude: 0.0,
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
            effect_misc_value: [misc1, 0],
            effect_radius_index: [0; 2],
            effect_spell_class_mask: [0; 4],
            implicit_target: [target_a as i16, 0],
        }];
        next_eff_id += 1;

        store.insert(
            spell_id,
            SpellInfo {
                spell_id,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type,
                effect_base_points: bp,
                effect_bonus_coefficient: 0.0,
                aura_type: (aura_type != 0).then_some(aura_type),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: spell_effects,
            },
        );
        categories.push(SpellCategoriesEntry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
        });
        misc.push(SpellMiscEntry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            attributes: [0; 15],
            casting_time_index: 0,
            duration_index: 21,
            range_index: 1,
            school_mask: 1,
            ..Default::default()
        });
        effects.extend(db2_effs);
    }

    Arc::new(
        store.hydrate_effective_core_db2_like_cpp(EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(misc),
            SpellEffectDb2Store::from_entries(effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        )),
    )
}

fn creature_guid(entry: u32, counter: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, MAP_ID as u16, 0, entry, counter)
}

struct AuraParityFixture {
    session: WorldSession,
    manager: Arc<Mutex<MapManager>>,
    handle: PlayerHandle,
    send_rx: flume::Receiver<Vec<u8>>,
    player_guid: ObjectGuid,
    creature_guid: ObjectGuid,
    generator: ObjectGuidGenerator,
    spawns: CreatureSpawnCatalogsLikeCpp,
}

impl AuraParityFixture {
    fn new(spell_store: Arc<wow_data::SpellStore>) -> Self {
        let (_packet_tx, packet_rx) = flume::bounded(16);
        let (send_tx, send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            88,
            "AuraParityTester".into(),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".into(),
            packet_rx,
            send_tx,
            build_dispatch_table(),
        );

        let player_guid = ObjectGuid::create_player(1, 9501);
        let target_creature = creature_guid(9502, 9502);
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let handle = {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(MAP_ID, 0);
            let mut player = Player::new(Some(1), false);
            player
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(player_guid);
            player.unit_mut().world_mut().set_map(MAP_ID, 0).unwrap();
            player
                .unit_mut()
                .world_mut()
                .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
            player.unit_mut().world_mut().object_mut().add_to_world();
            player.unit_mut().set_death_state(DeathState::Alive);
            player.unit_mut().set_max_health(1000);
            player.unit_mut().set_health(1000);
            player.unit_mut().set_level(80);
            player.unit_mut().set_race(1);
            player.unit_mut().set_class(1);
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
                .unwrap();

            let mut creature = Creature::new(false);
            creature
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(target_creature);
            creature.unit_mut().world_mut().set_map(MAP_ID, 0).unwrap();
            creature
                .unit_mut()
                .world_mut()
                .relocate(Position::new(12.0, 10.0, 0.0, 0.0));
            creature.unit_mut().world_mut().object_mut().add_to_world();
            creature.unit_mut().set_death_state(DeathState::Alive);
            creature.unit_mut().set_max_health(1000);
            creature.unit_mut().set_health(1000);
            creature.unit_mut().set_level(80);
            creature.set_ai_identity_runtime(9502, 14, 0, 0);
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
                .unwrap();

            mgr.adopt_active_player_like_cpp(player_guid).unwrap()
        };

        session.set_canonical_map_manager(Arc::clone(&manager));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
            core.current_map_id = MAP_ID as u16;
            core.client_visible_guids_like_cpp.insert(target_creature);
        }
        session.set_state(SessionState::LoggedIn);
        session.set_spell_store(Arc::clone(&spell_store));
        session.set_spell_duration_store(Arc::new(SpellDurationStore::from_entries([
            SpellDurationEntry {
                id: 21,
                duration: 30_000,
                duration_per_level: 0,
                max_duration: 30_000,
            },
        ])));
        session.set_spell_aura_options_store(Arc::new(SpellAuraOptionsStore::from_entries([
            SpellAuraOptionsEntry {
                id: 1,
                difficulty_id: 0,
                cumulative_aura: 3,
                proc_category_recovery: 0,
                proc_chance: 0,
                proc_charges: 0,
                spell_procs_per_minute_id: 0,
                proc_type_mask: [0; 2],
                spell_id: SPELL_STACK_HASTE as u32,
            },
            SpellAuraOptionsEntry {
                id: 2,
                difficulty_id: 0,
                cumulative_aura: 3,
                proc_category_recovery: 0,
                proc_chance: 0,
                proc_charges: 0,
                spell_procs_per_minute_id: 0,
                proc_type_mask: [0; 2],
                spell_id: SPELL_STACK_DOT as u32,
            },
        ])));
        session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
            id: MAP_ID,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }])));
        session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));
        session.set_creature_spawn_catalogs_like_cpp(Arc::new(
            CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
        ));

        let group_outcome = SpellGroupStoreLikeCpp::from_rows_like_cpp(
            [
                SpellGroupRowLikeCpp {
                    group_id: 1001,
                    spell_id: SPELL_GRP_SAME_A,
                },
                SpellGroupRowLikeCpp {
                    group_id: 1001,
                    spell_id: SPELL_GRP_SAME_B,
                },
                SpellGroupRowLikeCpp {
                    group_id: 1002,
                    spell_id: SPELL_GRP_HIGH_WEAK,
                },
                SpellGroupRowLikeCpp {
                    group_id: 1002,
                    spell_id: SPELL_GRP_HIGH_MID,
                },
                SpellGroupRowLikeCpp {
                    group_id: 1002,
                    spell_id: SPELL_GRP_HIGH_STRONG,
                },
                SpellGroupRowLikeCpp {
                    group_id: 1003,
                    spell_id: SPELL_GRP_EXCL_A,
                },
                SpellGroupRowLikeCpp {
                    group_id: 1003,
                    spell_id: SPELL_GRP_EXCL_B,
                },
                SpellGroupRowLikeCpp {
                    group_id: 1004,
                    spell_id: SPELL_GRP_CAST_A,
                },
                SpellGroupRowLikeCpp {
                    group_id: 1004,
                    spell_id: SPELL_GRP_CAST_B,
                },
            ],
            |_| true,
            |_| 1,
        );
        let rule_outcome = SpellGroupStackRuleStoreLikeCpp::from_rows_like_cpp(
            [
                SpellGroupStackRuleRowLikeCpp {
                    group_id: 1001,
                    stack_rule: SpellGroupStackRuleLikeCpp::ExclusiveSameEffect as u8,
                },
                SpellGroupStackRuleRowLikeCpp {
                    group_id: 1002,
                    stack_rule: SpellGroupStackRuleLikeCpp::ExclusiveHighest as u8,
                },
                SpellGroupStackRuleRowLikeCpp {
                    group_id: 1003,
                    stack_rule: SpellGroupStackRuleLikeCpp::Exclusive as u8,
                },
                SpellGroupStackRuleRowLikeCpp {
                    group_id: 1004,
                    stack_rule: SpellGroupStackRuleLikeCpp::ExclusiveSameEffect as u8,
                },
            ],
            &group_outcome.store,
            |id| spell_store.get(id as i32).cloned(),
            |_| None,
        );
        session.set_spell_group_store(Arc::new(group_outcome.store));
        session.set_spell_group_stack_rule_store(Arc::new(rule_outcome.store));

        Self {
            session,
            manager,
            handle,
            send_rx,
            player_guid,
            creature_guid: target_creature,
            generator: ObjectGuidGenerator::new(HighGuid::Item, 1),
            spawns: CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
        }
    }

    async fn cast(&mut self, spell_id: i32, target: ObjectGuid) {
        wow_world_spell::execute_server_triggered_spell_like_cpp(
            &mut self.session,
            &self.generator,
            &self.spawns,
            spell_id,
            target,
            SpellCastMetadata {
                cast_flags: 1,
                trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
                ..Default::default()
            },
        )
        .await
        .expect("triggered spell should succeed");
    }

    fn player_hp(&self) -> u64 {
        self.manager
            .lock()
            .unwrap()
            .with_player_like_cpp(self.handle, |p| p.unit().data().health)
            .unwrap()
    }

    fn set_player_hp(&self, hp: u64) {
        self.manager
            .lock()
            .unwrap()
            .with_player_mut_like_cpp(self.handle, |p| p.unit_mut().set_health(hp))
            .unwrap();
    }

    fn creature_hp(&self) -> u64 {
        self.session
            .core()
            .with_represented_creature_like_cpp(self.creature_guid, |c| c.unit().data().health)
            .unwrap()
    }

    fn set_creature_hp(&mut self, hp: u64) {
        self.session
            .core_mut()
            .mutate_canonical_creature_by_guid_like_cpp(self.creature_guid, |c| {
                c.unit_mut().set_health(hp);
            })
            .unwrap();
    }

    fn drain_opcodes(&self) -> Vec<(u16, Vec<u8>)> {
        let mut out = Vec::new();
        while let Ok(frame) = self.send_rx.try_recv() {
            if frame.len() >= 2 {
                let opcode = u16::from_le_bytes([frame[0], frame[1]]);
                out.push((opcode, frame[2..].to_vec()));
            }
        }
        out
    }
}

#[tokio::test]
async fn stackable_aura_refresh_and_cumulative_cap_scale_modifiers_and_periodic_ticks_like_cpp() {
    let mut fx = AuraParityFixture::new(build_spell_store());

    // 1. Player stackable haste aura (CumulativeAura = 3, +10% per stack).
    for expected_stack in [1u8, 2, 3, 3] {
        fx.cast(SPELL_STACK_HASTE, fx.player_guid).await;
        let auras = fx
            .session
            .hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .unwrap();
        let matching: Vec<_> = auras
            .values()
            .filter(|a| a.spell_id == SPELL_STACK_HASTE)
            .collect();
        assert_eq!(
            matching.len(),
            1,
            "refresh/stack must reuse the same player aura slot"
        );
        assert_eq!(matching[0].stack_count, expected_stack);

        let effects = fx
            .session
            .hub_ref()
            .resolved_aura_effect_amounts_by_spell_like_cpp(SPELL_AURA_MOD_MELEE_HASTE)
            .unwrap();
        assert_eq!(
            effects,
            vec![(SPELL_STACK_HASTE, 10 * i32::from(expected_stack))]
        );
    }

    // 3 stacks of +10% melee haste = +30% -> 100 / 130.
    let (spell_state, hub) = fx.session.split_spell_state_ref();
    let mult = spell_state.represented_attack_speed_multipliers_like_cpp(hub);
    assert!(
        (mult[0] - (100.0 / 130.0)).abs() < 1e-4,
        "expected 3-stack haste 100/130, got {}",
        mult[0]
    );

    // 2. Creature stackable periodic DoT (CumulativeAura = 3, 50 base damage per stack).
    for expected_stack in [1u8, 2, 3] {
        fx.cast(SPELL_STACK_DOT, fx.creature_guid).await;
        let stacks = fx
            .session
            .core()
            .with_represented_creature_like_cpp(fx.creature_guid, |c| {
                c.unit()
                    .subsystems()
                    .auras
                    .loaded_aura_state_like_cpp(wow_entities::AuraRef::new(
                        SPELL_STACK_DOT as u32,
                        fx.player_guid,
                    ))
                    .map(|s| s.stack_amount)
            })
            .flatten();
        assert_eq!(stacks, Some(expected_stack));
    }

    let pre_hp = fx.creature_hp();
    wow_world_spell::tick_periodic_auras_like_cpp(&mut fx.session, 1000, &fx.generator, &fx.spawns)
        .await;
    assert_eq!(
        fx.creature_hp(),
        pre_hp - 150,
        "3-stack creature DoT tick must deal 3 * 50 = 150 damage"
    );
}

#[tokio::test]
async fn spell_group_stack_rules_deduplicate_exclusive_same_effect_and_resolve_exclusive_highest_like_cpp()
 {
    let mut fx = AuraParityFixture::new(build_spell_store());

    // 1. ExclusiveSameEffect (groups 1001 & 1004): +15% and +30% melee/cast haste in same group,
    //    plus +20% ungrouped. Only +30% from each group applies, multiplied by +20% ungrouped.
    fx.cast(SPELL_GRP_SAME_A, fx.player_guid).await;
    fx.cast(SPELL_GRP_SAME_B, fx.player_guid).await;
    fx.cast(SPELL_UNGROUPED_HASTE, fx.player_guid).await;
    fx.cast(SPELL_GRP_CAST_A, fx.player_guid).await;
    fx.cast(SPELL_GRP_CAST_B, fx.player_guid).await;
    fx.cast(SPELL_UNGROUPED_CAST, fx.player_guid).await;

    let expected_mult = (100.0_f32 / 130.0) * (100.0_f32 / 120.0);
    let (spell_state, hub) = fx.session.split_spell_state_ref();
    let attack_mult = spell_state.represented_attack_speed_multipliers_like_cpp(hub);
    assert!(
        (attack_mult[0] - expected_mult).abs() < 1e-4,
        "ExclusiveSameEffect must pick +30% over +15% and stack with ungrouped +20%: got {}, expected {}",
        attack_mult[0],
        expected_mult
    );
    let cast_mult = spell_state.represented_cast_speed_multiplier_like_cpp(hub);
    assert!(
        (cast_mult - expected_mult).abs() < 1e-4,
        "cast speed ExclusiveSameEffect must pick +30% over +15% and stack with +20%: got {}, expected {}",
        cast_mult,
        expected_mult
    );

    // 2. ExclusiveHighest (group 1002): apply +40, try +20 (blocked), then apply +60 (replaces +40).
    fx.cast(SPELL_GRP_HIGH_MID, fx.player_guid).await;
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_GRP_HIGH_MID),
        Some(true)
    );
    fx.cast(SPELL_GRP_HIGH_WEAK, fx.player_guid).await;
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_GRP_HIGH_MID),
        Some(true),
        "weaker ExclusiveHighest aura must not displace stronger aura"
    );
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_GRP_HIGH_WEAK),
        Some(false)
    );
    fx.cast(SPELL_GRP_HIGH_STRONG, fx.player_guid).await;
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_GRP_HIGH_MID),
        Some(false),
        "stronger ExclusiveHighest aura must replace weaker aura"
    );
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_GRP_HIGH_STRONG),
        Some(true)
    );

    // 3. Exclusive (group 1003): applying B replaces A.
    fx.cast(SPELL_GRP_EXCL_A, fx.player_guid).await;
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_GRP_EXCL_A),
        Some(true)
    );
    fx.cast(SPELL_GRP_EXCL_B, fx.player_guid).await;
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_GRP_EXCL_A),
        Some(false)
    );
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_GRP_EXCL_B),
        Some(true)
    );
}

#[tokio::test]
async fn creature_heal_absorb_and_periodic_damage_and_heal_absorbs_deplete_and_log_like_cpp() {
    let mut fx = AuraParityFixture::new(build_spell_store());

    // 1. Creature direct heal absorb: pool = 120, creature HP = 500/1000.
    fx.set_creature_hp(500);
    fx.cast(SPELL_HEAL_SHIELD, fx.creature_guid).await;
    let _ = fx.drain_opcodes();

    // First heal (80): completely absorbed -> HP stays 500, shield pool drops to 40, SMSG_SPELL_HEAL_ABSORB_LOG emitted.
    fx.cast(SPELL_DIRECT_HEAL_80, fx.creature_guid).await;
    assert_eq!(fx.creature_hp(), 500);
    let pkts = fx.drain_opcodes();
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellHealAbsorbLog as u16),
        "creature heal absorb must emit SMSG_SPELL_HEAL_ABSORB_LOG"
    );

    // Second heal (100): absorbs remaining 40, removes shield aura, heals creature by 60 -> HP = 560.
    fx.cast(SPELL_DIRECT_HEAL_100, fx.creature_guid).await;
    assert_eq!(fx.creature_hp(), 560);
    let creature_still_has_heal_shield = fx
        .session
        .core()
        .with_represented_creature_like_cpp(fx.creature_guid, |c| {
            c.unit()
                .subsystems()
                .auras
                .applied_auras
                .iter()
                .any(|a| a.spell_id == SPELL_HEAL_SHIELD as u32)
        })
        .unwrap();
    assert!(
        !creature_still_has_heal_shield,
        "depleted creature heal-absorb shield must be removed"
    );

    // 2. Periodic DoT (70/tick) against creature with SPELL_AURA_SCHOOL_ABSORB (pool 100):
    fx.cast(SPELL_DMG_SHIELD, fx.creature_guid).await;
    fx.cast(SPELL_DOT_70, fx.creature_guid).await;
    let _ = fx.drain_opcodes();

    // Tick 1: 70 absorbed, 0 HP lost -> HP stays 560, shield drops to 30.
    wow_world_spell::tick_periodic_auras_like_cpp(&mut fx.session, 1000, &fx.generator, &fx.spawns)
        .await;
    assert_eq!(fx.creature_hp(), 560);

    // Tick 2: 30 absorbed, shield removed, 40 HP damage -> HP = 520.
    wow_world_spell::tick_periodic_auras_like_cpp(&mut fx.session, 1000, &fx.generator, &fx.spawns)
        .await;
    assert_eq!(fx.creature_hp(), 520);

    // 3. Periodic DoT (70/tick) against player with SPELL_AURA_SCHOOL_ABSORB (pool 100):
    fx.set_player_hp(800);
    fx.cast(SPELL_DMG_SHIELD, fx.player_guid).await;
    fx.cast(SPELL_DOT_70, fx.player_guid).await;

    // Tick 1: 70 absorbed -> HP stays 800, shield remains.
    wow_world_spell::tick_periodic_auras_like_cpp(&mut fx.session, 1000, &fx.generator, &fx.spawns)
        .await;
    assert_eq!(fx.player_hp(), 800);
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_DMG_SHIELD),
        Some(true)
    );

    // Tick 2: 30 absorbed, shield removed, 40 HP damage -> HP = 760.
    wow_world_spell::tick_periodic_auras_like_cpp(&mut fx.session, 1000, &fx.generator, &fx.spawns)
        .await;
    assert_eq!(fx.player_hp(), 760);
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_DMG_SHIELD),
        Some(false)
    );

    // 4. Periodic HoT (60/tick) against player with SPELL_AURA_SCHOOL_HEAL_ABSORB (pool 100):
    // Remove the DoT first so only HoT ticks.
    let _ = wow_world_spell::remove_represented_auras_due_to_spell_like_cpp(
        &mut fx.session,
        SPELL_DOT_70,
    );
    fx.cast(SPELL_PLAYER_HEAL_SHIELD, fx.player_guid).await;
    fx.cast(SPELL_HOT_60, fx.player_guid).await;

    // Tick 1: 60 absorbed -> HP stays 760, shield drops to 40.
    wow_world_spell::tick_periodic_auras_like_cpp(&mut fx.session, 1000, &fx.generator, &fx.spawns)
        .await;
    assert_eq!(fx.player_hp(), 760);
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_PLAYER_HEAL_SHIELD),
        Some(true)
    );

    // Tick 2: 40 absorbed, shield removed, 20 HP healed -> HP = 780.
    wow_world_spell::tick_periodic_auras_like_cpp(&mut fx.session, 1000, &fx.generator, &fx.spawns)
        .await;
    assert_eq!(fx.player_hp(), 780);
    assert_eq!(
        fx.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(SPELL_PLAYER_HEAL_SHIELD),
        Some(false)
    );
}
