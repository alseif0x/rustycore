// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! End-to-end integration tests for `#34` (`[M3.5]` class-critical spell effect
//! chains and consumers):
//! 1. Weapon damage (`WEAPON_PERCENT_DAMAGE` + `NORMALIZED_WEAPON_DMG` combined single swing)
//! 2. Interrupt cast + school lockout (`INTERRUPT_CAST`, `SMSG_SPELL_INTERRUPT_LOG`,
//!    `SpellHistory::lock_spell_school`, client cast rejection of locked school,
//!    uninterruptible cast guard)
//! 3. Trigger spell / trigger spell with value + recursion depth guard
//! 4. Movement effects (`CHARGE` + triggered Charge Stun, `KNOCK_BACK` + boss/rooted
//!    immunity, `LEAP` Blink, `LEAP_BACK` Disengage)
//! 5. Summon creature / totem (`SPELL_EFFECT_SUMMON` + `Unit::minion_guid_like_cpp` + visibility)

use std::sync::{Arc, Mutex};

use wow_constants::movement::MovementFlag;
use wow_constants::unit::UnitFlags;
use wow_constants::{DeathState, ServerOpcodes, SpellCastResult, SpellState, WeaponAttackType};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::aura_types::SPELL_AURA_MOD_STUN;
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_CHARGE, SPELL_EFFECT_INTERRUPT_CAST,
    SPELL_EFFECT_KNOCK_BACK, SPELL_EFFECT_LEAP, SPELL_EFFECT_LEAP_BACK,
    SPELL_EFFECT_NORMALIZED_WEAPON_DMG, SPELL_EFFECT_SCHOOL_DAMAGE, SPELL_EFFECT_SUMMON,
    SPELL_EFFECT_TRIGGER_SPELL, SPELL_EFFECT_TRIGGER_SPELL_WITH_VALUE,
    SPELL_EFFECT_WEAPON_PERCENT_DAMAGE,
};
use wow_data::spell::{SpellEffectInfo, SpellInfo};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    CurrencyTypesStore, DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, MapEntry, MapStore,
    SpellCastCostStoreLikeCpp, SpellCategoryStore, SpellChainStoreLikeCpp, SpellClassOptionsStore,
    SpellDurationEntry, SpellDurationStore, SpellGroupStackRuleStoreLikeCpp,
    SpellGroupStoreLikeCpp, SpellXSpellVisualStore,
};
use wow_entities::{
    Creature, CurrentSpellRef, CurrentSpellSlot, MapObjectRecord, Player, SpellCastMetadata,
};
use wow_map::MapManager;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureAggroConfigLikeCpp, WorldSession};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    check_client_cast_prerequisites_like_cpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
};

const SPELL_MORTAL_STRIKE: i32 = 12294;
const SPELL_KICK: i32 = 1766;
const SPELL_FROSTBOLT: i32 = 116;
const SPELL_FIREBALL: i32 = 133;
const SPELL_TRIGGER_PARENT: i32 = 70001;
const SPELL_TRIGGER_CHILD_DMG: i32 = 70002;
const SPELL_TRIGGER_LOOP: i32 = 70003;
const SPELL_CHARGE: i32 = 100;
const SPELL_CHARGE_STUN: i32 = 7922;
const SPELL_THUNDERSTORM: i32 = 51490;
const SPELL_BLINK: i32 = 1953;
const SPELL_DISENGAGE: i32 = 781;
const SPELL_SEARING_TOTEM: i32 = 3599;
const TOTEM_CREATURE_ENTRY: u32 = 2523;

struct SpellChainFixture {
    session: WorldSession,
    manager: Arc<Mutex<MapManager>>,
    send_rx: flume::Receiver<Vec<u8>>,
    player_guid: ObjectGuid,
    item_guid_generator: ObjectGuidGenerator,
    spawn_catalogs: CreatureSpawnCatalogsLikeCpp,
}

fn make_effect(
    index: u32,
    effect: u32,
    base_points: i32,
    misc1: i32,
    trigger_spell: i32,
    aura: i32,
) -> SpellEffectInfo {
    SpellEffectInfo {
        effect_index: index,
        effect,
        effect_aura: aura,
        effect_base_points: base_points,
        effect_misc_value_1: misc1,
        effect_trigger_spell: trigger_spell,
        ..Default::default()
    }
}

fn make_spell(spell_id: i32, effects: Vec<SpellEffectInfo>) -> SpellInfo {
    let first_eff = effects.first().map(|e| e.effect).unwrap_or(0);
    let first_bp = effects.first().map(|e| e.effect_base_points).unwrap_or(0);
    let first_aura = effects
        .first()
        .and_then(|e| (e.effect_aura != 0).then_some(e.effect_aura));
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: first_eff,
        effect_base_points: first_bp,
        effect_bonus_coefficient: 0.0,
        aura_type: first_aura,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects,
    }
}

impl SpellChainFixture {
    fn new() -> Self {
        let (_, packet_rx) = flume::bounded(16);
        let (send_tx, send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            1,
            "ClassEffectsTester".into(),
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

        let player_guid = ObjectGuid::create_player(1, 7001);
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let handle = {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(0, 0);
            let mut player = Player::new(Some(1), false);
            player
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(player_guid);
            player.unit_mut().world_mut().set_map(0, 0).unwrap();
            player
                .unit_mut()
                .world_mut()
                .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
            player.unit_mut().world_mut().set_active(true);
            player.unit_mut().set_death_state(DeathState::Alive);
            player.unit_mut().set_max_health(500);
            player.unit_mut().set_health(500);
            player.unit_mut().set_level(80);
            player.unit_mut().set_race(1);
            player.unit_mut().set_class(1);
            player.unit_mut().set_faction(1);
            player
                .unit_mut()
                .set_weapon_damage(WeaponAttackType::BaseAttack, 40.0, 60.0);
            player
                .unit_mut()
                .subsystems_mut()
                .spells
                .history
                .cooldowns_loaded = true;
            player
                .unit_mut()
                .subsystems_mut()
                .spells
                .history
                .charges_loaded = true;
            map.map_mut()
                .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
                .unwrap();
            mgr.adopt_active_player_like_cpp(player_guid).unwrap()
        };

        session.set_canonical_map_manager(Arc::clone(&manager));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
        }
        session.set_state(SessionState::LoggedIn);

        session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
            id: 0,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }])));
        session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));
        session.set_currency_types_store(Arc::new(CurrencyTypesStore::from_entries([])));
        session.set_spell_category_store(Arc::new(SpellCategoryStore::from_entries([])));
        session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
        session.set_spell_duration_store(Arc::new(SpellDurationStore::from_entries([
            SpellDurationEntry {
                id: 31,
                duration: 5000,
                duration_per_level: 0,
                max_duration: 5000,
            },
            SpellDurationEntry {
                id: 32,
                duration: 1500,
                duration_per_level: 0,
                max_duration: 1500,
            },
        ])));
        wow_world::session::install_serverside_spell_catalog(
            &mut session,
            Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
        );
        session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
            spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
            ..Default::default()
        });

        let spell_defs: Vec<(SpellInfo, u8, i8, u16)> = vec![
            (
                make_spell(
                    SPELL_MORTAL_STRIKE,
                    vec![
                        make_effect(0, SPELL_EFFECT_WEAPON_PERCENT_DAMAGE, 100, 0, 0, 0),
                        make_effect(1, SPELL_EFFECT_NORMALIZED_WEAPON_DMG, 50, 0, 0, 0),
                    ],
                ),
                0x01, // Physical
                0,
                0,
            ),
            (
                make_spell(
                    SPELL_KICK,
                    vec![make_effect(0, SPELL_EFFECT_INTERRUPT_CAST, 0, 0, 0, 0)],
                ),
                0x01,
                0,
                31, // 5000ms school lockout
            ),
            (
                make_spell(
                    SPELL_FROSTBOLT,
                    vec![make_effect(0, SPELL_EFFECT_SCHOOL_DAMAGE, 30, 0, 0, 0)],
                ),
                0x10, // Frost
                1,    // SPELL_PREVENTION_TYPE_SILENCE
                0,
            ),
            (
                make_spell(
                    SPELL_FIREBALL,
                    vec![make_effect(0, SPELL_EFFECT_SCHOOL_DAMAGE, 35, 0, 0, 0)],
                ),
                0x04, // Fire
                1,    // SPELL_PREVENTION_TYPE_SILENCE
                0,
            ),
            (
                make_spell(
                    SPELL_TRIGGER_PARENT,
                    vec![make_effect(
                        0,
                        SPELL_EFFECT_TRIGGER_SPELL_WITH_VALUE,
                        77,
                        0,
                        SPELL_TRIGGER_CHILD_DMG,
                        0,
                    )],
                ),
                0x04,
                0,
                0,
            ),
            (
                make_spell(
                    SPELL_TRIGGER_CHILD_DMG,
                    vec![make_effect(0, SPELL_EFFECT_SCHOOL_DAMAGE, 10, 0, 0, 0)],
                ),
                0x04,
                0,
                0,
            ),
            (
                make_spell(
                    SPELL_TRIGGER_LOOP,
                    vec![make_effect(
                        0,
                        SPELL_EFFECT_TRIGGER_SPELL,
                        0,
                        0,
                        SPELL_TRIGGER_LOOP,
                        0,
                    )],
                ),
                0x01,
                0,
                0,
            ),
            (
                make_spell(
                    SPELL_CHARGE,
                    vec![make_effect(
                        0,
                        SPELL_EFFECT_CHARGE,
                        0,
                        0,
                        SPELL_CHARGE_STUN,
                        0,
                    )],
                ),
                0x01,
                0,
                0,
            ),
            (
                make_spell(
                    SPELL_CHARGE_STUN,
                    vec![make_effect(
                        0,
                        SPELL_EFFECT_APPLY_AURA,
                        0,
                        0,
                        0,
                        SPELL_AURA_MOD_STUN,
                    )],
                ),
                0x01,
                0,
                32,
            ),
            (
                make_spell(
                    SPELL_THUNDERSTORM,
                    vec![make_effect(0, SPELL_EFFECT_KNOCK_BACK, 80, 150, 0, 0)],
                ),
                0x08,
                0,
                0,
            ),
            (
                make_spell(
                    SPELL_BLINK,
                    vec![make_effect(0, SPELL_EFFECT_LEAP, 20, 0, 0, 0)],
                ),
                0x40,
                0,
                0,
            ),
            (
                make_spell(
                    SPELL_DISENGAGE,
                    vec![make_effect(0, SPELL_EFFECT_LEAP_BACK, 80, 200, 0, 0)],
                ),
                0x01,
                0,
                0,
            ),
            (
                make_spell(
                    SPELL_SEARING_TOTEM,
                    vec![make_effect(
                        0,
                        SPELL_EFFECT_SUMMON,
                        0,
                        TOTEM_CREATURE_ENTRY as i32,
                        0,
                        0,
                    )],
                ),
                0x04,
                0,
                0,
            ),
        ];

        let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store(
            spell_defs.iter().map(|(s, ..)| (s.spell_id as u32, 0)),
        );
        let mut categories = Vec::new();
        let mut miscs = Vec::new();
        let mut db2_effects = Vec::new();
        let mut eff_id = 1u32;
        for (idx, (info, school_mask, prevention_type, duration_index)) in
            spell_defs.into_iter().enumerate()
        {
            let sid = info.spell_id as u32;
            let row_id = (idx + 1) as u32;
            for eff in info.effects() {
                db2_effects.push(SpellEffectDb2Entry {
                    id: eff_id,
                    difficulty_id: 0,
                    effect_index: eff.effect_index as i32,
                    effect: eff.effect,
                    effect_amplitude: 0.0,
                    effect_attributes: 0,
                    effect_aura: eff.effect_aura as i16,
                    effect_aura_period: 0,
                    effect_base_points: eff.effect_base_points,
                    effect_bonus_coefficient: 0.0,
                    effect_chain_amplitude: 0.0,
                    effect_chain_targets: 0,
                    effect_die_sides: 0,
                    effect_item_type: 0,
                    effect_mechanic: 0,
                    effect_points_per_resource: 0.0,
                    effect_pos_facing: 0.0,
                    effect_real_points_per_level: 0.0,
                    effect_trigger_spell: eff.effect_trigger_spell,
                    bonus_coefficient_from_ap: 0.0,
                    pvp_multiplier: 0.0,
                    coefficient: 0.0,
                    variance: 0.0,
                    resource_coefficient: 0.0,
                    group_size_base_points_coefficient: 0.0,
                    effect_misc_value: [eff.effect_misc_value_1, 0],
                    effect_radius_index: [0; 2],
                    effect_spell_class_mask: [0; 4],
                    implicit_target: [6, 0],
                    spell_id: sid,
                });
                eff_id += 1;
            }
            categories.push(SpellCategoriesEntry {
                id: row_id,
                spell_id: sid,
                difficulty_id: 0,
                category: 0,
                defense_type: 0,
                dispel_type: 0,
                mechanic: 0,
                prevention_type,
                start_recovery_category: 0,
                charge_category: 0,
            });
            miscs.push(SpellMiscEntry {
                id: row_id,
                spell_id: sid,
                difficulty_id: 0,
                attributes: [0; 15],
                casting_time_index: 0,
                duration_index,
                range_index: 0,
                school_mask,
                ..Default::default()
            });
            spell_store.insert(info.spell_id, info);
        }

        let effective = EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries(db2_effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        );
        spell_store = spell_store.hydrate_effective_core_db2_like_cpp(effective);
        spell_store.install_effective_cast_costs_like_cpp(
            SpellCastCostStoreLikeCpp::from_effective_rows_like_cpp([], []),
        );
        session.set_spell_store(Arc::new(spell_store));
        session.set_spell_chain_store(Arc::new(SpellChainStoreLikeCpp::default()));
        session.set_spell_group_store(Arc::new(SpellGroupStoreLikeCpp::default()));
        session
            .set_spell_group_stack_rule_store(Arc::new(SpellGroupStackRuleStoreLikeCpp::default()));

        Self {
            session,
            manager,
            send_rx,
            player_guid,
            item_guid_generator: ObjectGuidGenerator::new(HighGuid::Item, 1000),
            spawn_catalogs: CreatureSpawnCatalogsLikeCpp::default(),
        }
    }

    fn spawn_creature(
        &mut self,
        counter: i64,
        pos: Position,
        hp: u64,
        is_boss: bool,
        rooted: bool,
    ) -> ObjectGuid {
        let guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 9999, counter);
        let mut mgr = self.manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mut creature = Creature::new(false);
        creature.unit_mut().world_mut().object_mut().create(guid);
        creature.unit_mut().world_mut().object_mut().set_entry(9999);
        let _ = creature.unit_mut().world_mut().set_map(0, 0);
        creature.unit_mut().world_mut().relocate(pos);
        creature.unit_mut().set_level(80);
        creature.unit_mut().set_max_health(hp);
        creature.unit_mut().set_health(hp);
        creature.set_ai_identity_runtime(9999, 14, 0, 0);
        if is_boss {
            creature
                .set_type_flags_runtime_like_cpp(wow_constants::CreatureTypeFlags::BOSS_MOB.bits());
        }
        if rooted {
            creature
                .unit_mut()
                .set_movement_flags_like_cpp(MovementFlag::ROOT);
        }
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
            .unwrap();
        guid
    }

    fn drain_packets(&self) -> Vec<(u16, Vec<u8>)> {
        let mut out = Vec::new();
        while let Ok(bytes) = self.send_rx.try_recv() {
            if bytes.len() >= 2 {
                let op = u16::from_le_bytes([bytes[0], bytes[1]]);
                out.push((op, bytes));
            }
        }
        out
    }

    async fn cast(&mut self, spell_id: i32, target_guid: ObjectGuid) {
        let cast_id =
            ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, spell_id as u32, 1);
        execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            &mut self.session,
            &self.item_guid_generator,
            &self.spawn_catalogs,
            spell_id,
            target_guid,
            cast_id,
            SpellCastVisual::default(),
            SpellTargetData {
                unit: target_guid,
                ..Default::default()
            },
            SpellCastMetadata {
                from_client: true,
                ..Default::default()
            },
        )
        .await
        .expect("spell execution should succeed");
    }
}

#[tokio::test]
async fn weapon_damage_combines_percent_and_normalized_bonus_into_single_hit() {
    let mut fix = SpellChainFixture::new();
    let target = fix.spawn_creature(101, Position::new(12.0, 10.0, 0.0, 0.0), 1000, false, false);
    fix.drain_packets();

    fix.cast(SPELL_MORTAL_STRIKE, target).await;

    let hp_after = {
        let mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        map.get_typed_creature(target).unwrap().unit().data().health
    };
    // Weapon damage [40, 60] avg = 50.0, 100% weapon + 50 normalized flat = 100 (or + AP bonus).
    let dealt = 1000 - hp_after;
    assert!(
        dealt >= 100,
        "expected combined weapon_pct(100%) + normalized(+50) >= 100, got {dealt}"
    );
    let pkts = fix.drain_packets();
    let dmg_logs = pkts
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellNonMeleeDamageLog as u16)
        .count();
    assert_eq!(
        dmg_logs, 1,
        "multi-effect weapon spell must deliver ONE combined swing like C++ EffectWeaponDmg"
    );
}

#[tokio::test]
async fn interrupt_cast_cancels_spell_locks_school_and_enforces_school_lockout() {
    let mut fix = SpellChainFixture::new();
    let caster_mob =
        fix.spawn_creature(102, Position::new(13.0, 10.0, 0.0, 0.0), 1000, false, false);

    // 1. Creature casting interruptible Frostbolt -> Kick interrupts and locks Frost (0x10).
    {
        let mut mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mob = map.get_typed_creature_mut(caster_mob).unwrap();
        mob.unit_mut().subsystems_mut().spells.set_current_spell(
            CurrentSpellSlot::Generic,
            CurrentSpellRef::new(SPELL_FROSTBOLT as u32, Some(caster_mob), None)
                .with_state(SpellState::Preparing)
                .with_interruptible(true),
        );
    }
    fix.drain_packets();
    fix.cast(SPELL_KICK, caster_mob).await;

    {
        let mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        let spells = &map
            .get_typed_creature(caster_mob)
            .unwrap()
            .unit()
            .subsystems()
            .spells;
        assert!(
            spells.current_spell(CurrentSpellSlot::Generic).is_none(),
            "Kick must clear creature's active cast"
        );
        let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
        assert!(
            spells.history.is_school_locked(0x10, now_ms),
            "Frost school must be locked after interrupting Frostbolt"
        );
        assert!(
            !spells.history.is_school_locked(0x04, now_ms),
            "Fire school must NOT be locked after interrupting Frostbolt"
        );
    }
    let pkts = fix.drain_packets();
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellInterruptLog as u16),
        "SMSG_SPELL_INTERRUPT_LOG must be sent on interrupt"
    );

    // 2. Uninterruptible cast must NOT be cancelled or emit SpellInterruptLog.
    {
        let mut mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mob = map.get_typed_creature_mut(caster_mob).unwrap();
        mob.unit_mut().subsystems_mut().spells.set_current_spell(
            CurrentSpellSlot::Generic,
            CurrentSpellRef::new(SPELL_FIREBALL as u32, Some(caster_mob), None)
                .with_state(SpellState::Preparing)
                .with_interruptible(false),
        );
    }
    fix.cast(SPELL_KICK, caster_mob).await;
    {
        let mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        assert!(
            map.get_typed_creature(caster_mob)
                .unwrap()
                .unit()
                .subsystems()
                .spells
                .current_spell(CurrentSpellSlot::Generic)
                .is_some(),
            "uninterruptible cast must survive Kick"
        );
    }
    let pkts = fix.drain_packets();
    assert!(
        !pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellInterruptLog as u16),
        "uninterruptible cast must not emit SMSG_SPELL_INTERRUPT_LOG"
    );

    // 3. Player interrupted while casting Frostbolt -> Frostbolt client cast rejected, Fireball allowed.
    let player_guid = fix.player_guid;
    {
        let mut mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let player = map.get_typed_player_mut(player_guid).unwrap();
        player.unit_mut().subsystems_mut().spells.set_current_spell(
            CurrentSpellSlot::Generic,
            CurrentSpellRef::new(SPELL_FROSTBOLT as u32, Some(player_guid), None)
                .with_state(SpellState::Preparing)
                .with_interruptible(true),
        );
    }
    fix.cast(SPELL_KICK, player_guid).await;
    fix.drain_packets();

    let frost_info = fix
        .session
        .hub_ref()
        .catalogs
        .spell_store()
        .unwrap()
        .get(SPELL_FROSTBOLT)
        .unwrap()
        .clone();
    let fire_info = fix
        .session
        .hub_ref()
        .catalogs
        .spell_store()
        .unwrap()
        .get(SPELL_FIREBALL)
        .unwrap()
        .clone();
    let frost_ok = check_client_cast_prerequisites_like_cpp(
        &mut fix.session,
        &frost_info,
        ObjectGuid::EMPTY,
        &SpellCastVisual::default(),
        caster_mob,
        None,
        0,
        true,
        SpellCastMetadata {
            from_client: true,
            ..Default::default()
        },
    );
    assert!(
        !frost_ok,
        "locked Frost school must block Frostbolt client cast"
    );
    let fail_pkts = fix.drain_packets();
    assert!(
        fail_pkts
            .iter()
            .any(|(op, bytes)| *op == ServerOpcodes::CastFailed as u16
                && bytes.contains(&(SpellCastResult::NotReady as u8))),
        "school-locked cast must send SMSG_CAST_FAILED(NotReady)"
    );

    let fire_ok = check_client_cast_prerequisites_like_cpp(
        &mut fix.session,
        &fire_info,
        ObjectGuid::EMPTY,
        &SpellCastVisual::default(),
        caster_mob,
        None,
        0,
        true,
        SpellCastMetadata {
            from_client: true,
            ..Default::default()
        },
    );
    assert!(
        fire_ok,
        "unlocked Fire school must remain castable during Frost lockout"
    );
}

#[tokio::test]
async fn trigger_spell_with_value_overrides_base_points_and_caps_recursion() {
    let mut fix = SpellChainFixture::new();
    let target = fix.spawn_creature(103, Position::new(15.0, 10.0, 0.0, 0.0), 1000, false, false);
    fix.drain_packets();

    fix.cast(SPELL_TRIGGER_PARENT, target).await;
    let hp_after = {
        let mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        map.get_typed_creature(target).unwrap().unit().data().health
    };
    assert_eq!(
        1000 - hp_after,
        77,
        "TRIGGER_SPELL_WITH_VALUE must override child base_points 10 -> 77"
    );

    // Self-triggering loop must terminate cleanly at MAX_TRIGGER_SPELL_DEPTH_LIKE_CPP.
    fix.drain_packets();
    fix.cast(SPELL_TRIGGER_LOOP, target).await;
    let go_count = fix
        .drain_packets()
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .count();
    assert_eq!(
        go_count, 9,
        "root cast + 8 nested triggered casts = 9 SpellGo packets before recursion guard stops"
    );
}

#[tokio::test]
async fn movement_effects_charge_knockback_immunities_blink_and_disengage() {
    let mut fix = SpellChainFixture::new();
    let player_guid = fix.player_guid;
    let normal_mob =
        fix.spawn_creature(104, Position::new(30.0, 10.0, 0.0, 0.0), 1000, false, false);
    let boss_mob = fix.spawn_creature(105, Position::new(15.0, 10.0, 0.0, 0.0), 1000, true, false);
    let rooted_mob =
        fix.spawn_creature(106, Position::new(15.0, 12.0, 0.0, 0.0), 1000, false, true);

    // 1. Charge to normal_mob at x=30 + triggers Charge Stun (7922).
    fix.drain_packets();
    fix.cast(SPELL_CHARGE, normal_mob).await;
    let (player_pos, mob_stunned) = {
        let mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        let p_pos = map
            .get_typed_player(player_guid)
            .unwrap()
            .unit()
            .world()
            .position();
        let mob_flags = map
            .get_typed_creature(normal_mob)
            .unwrap()
            .unit()
            .unit_flags_like_cpp();
        (p_pos, mob_flags.contains(UnitFlags::STUNNED))
    };
    assert!(
        player_pos.x > 25.0,
        "Charge must relocate player to contact point near x=30, got x={}",
        player_pos.x
    );
    assert!(
        mob_stunned,
        "Charge must trigger Charge Stun (7922) applying STUNNED flag on target"
    );
    assert!(
        fix.drain_packets()
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::OnMonsterMove as u16),
        "Charge must emit SMSG_ON_MONSTER_MOVE"
    );

    // 2. Knockback: moves non-stunned normal creature, skips boss and rooted creatures.
    let knock_mob = fix.spawn_creature(
        107,
        Position::new(player_pos.x + 4.0, 10.0, 0.0, 0.0),
        1000,
        false,
        false,
    );
    fix.drain_packets();
    fix.cast(SPELL_THUNDERSTORM, knock_mob).await;
    let knock_pos = {
        let mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        map.get_typed_creature(knock_mob)
            .unwrap()
            .unit()
            .world()
            .position()
    };
    assert!(
        knock_pos.x > player_pos.x + 8.0,
        "Knockback must push normal creature away from caster, got x={}",
        knock_pos.x
    );
    assert!(
        fix.drain_packets()
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::OnMonsterMove as u16),
        "Creature knockback must emit parabolic SMSG_ON_MONSTER_MOVE"
    );

    fix.cast(SPELL_THUNDERSTORM, boss_mob).await;
    fix.cast(SPELL_THUNDERSTORM, rooted_mob).await;
    let (boss_pos, rooted_pos) = {
        let mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        (
            map.get_typed_creature(boss_mob)
                .unwrap()
                .unit()
                .world()
                .position(),
            map.get_typed_creature(rooted_mob)
                .unwrap()
                .unit()
                .world()
                .position(),
        )
    };
    assert_eq!(
        boss_pos.x, 15.0,
        "World boss must be immune to player knockback"
    );
    assert_eq!(
        rooted_pos.x, 15.0,
        "Rooted target must be immune to knockback"
    );

    // 3. Blink (LEAP) teleports player 20yd forward and sends SMSG_MOVE_TELEPORT.
    let before_blink = {
        let mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        map.get_typed_player(player_guid)
            .unwrap()
            .unit()
            .world()
            .position()
    };
    fix.drain_packets();
    fix.cast(SPELL_BLINK, ObjectGuid::EMPTY).await;
    let after_blink = {
        let mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        map.get_typed_player(player_guid)
            .unwrap()
            .unit()
            .world()
            .position()
    };
    assert!(
        (after_blink.x - before_blink.x - 20.0).abs() < 0.1,
        "Blink must advance player 20yd along facing=0, got {} -> {}",
        before_blink.x,
        after_blink.x
    );
    assert!(
        fix.drain_packets()
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::MoveTeleport as u16),
        "Blink must emit SMSG_MOVE_TELEPORT"
    );

    // 4. Disengage (LEAP_BACK) moves player backward (-x) and sends SMSG_MOVE_KNOCK_BACK.
    fix.drain_packets();
    fix.cast(SPELL_DISENGAGE, ObjectGuid::EMPTY).await;
    let after_disengage = {
        let mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        map.get_typed_player(player_guid)
            .unwrap()
            .unit()
            .world()
            .position()
    };
    assert!(
        after_disengage.x < after_blink.x - 5.0,
        "Disengage must propel player backward, got {} -> {}",
        after_blink.x,
        after_disengage.x
    );
    assert!(
        fix.drain_packets()
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::MoveKnockBack as u16),
        "Disengage must emit SMSG_MOVE_KNOCK_BACK"
    );
}

#[tokio::test]
async fn summon_creature_effect_spawns_canonical_totem_and_updates_visibility() {
    let mut fix = SpellChainFixture::new();
    let player_guid = fix.player_guid;
    fix.drain_packets();

    fix.cast(SPELL_SEARING_TOTEM, ObjectGuid::EMPTY).await;

    let summon_guid = {
        let mgr = fix.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        let guid = map
            .get_typed_player(player_guid)
            .unwrap()
            .unit()
            .minion_guid_like_cpp()
            .expect("SPELL_EFFECT_SUMMON must record UnitData::Summon on caster");
        let totem = map
            .get_typed_creature(guid)
            .expect("summoned totem must exist as canonical Creature on map");
        assert_eq!(totem.unit().world().object().entry(), TOTEM_CREATURE_ENTRY);
        guid
    };
    assert!(summon_guid.is_creature());
    assert!(
        fix.drain_packets()
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16),
        "summon must publish SMSG_UPDATE_OBJECT visibility to caster"
    );
}
