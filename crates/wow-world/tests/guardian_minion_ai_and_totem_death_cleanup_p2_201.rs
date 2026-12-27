// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.201 integration tests:
//! 1. `Guardian::InitStatsForLevel` class scaling (Water Elemental `510`, Mirror Image
//!    `31216`, Shadowfiend `19668`, Feral Spirit `29264` + Spirit Hunt `58877`),
//!    `Minion::InitStats` (`m_Controlled` + `CharmSpellInitialize`), `Puppet::InitSummon`
//!    (`CharmType::Possess`) & `Puppet::Update` death release, live `guardian_ai_tick`
//!    ranged spell casts (`bonus_spell_damage`), melee chase/swings, Shadowfiend Mana
//!    Leech (`28305`), Feral Spirit Spirit Hunt 150% heal, and `Minion::setDeathState`
//!    alive-sibling promotion.
//! 2. Complete retirement of the final remaining `player_death.rs` guards (totems in
//!    `summon_slots`, non-pet controlled guardians in `controlled_guids`, and `[328, 396, 468]`
//!    threshold auras) backed by canonical `Unit::UnsummonAllTotems` + `Unit::RemoveAllControlled`
//!    on native player death, player logout (`cleanup_shared_runtime_state`), and creature death.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, PowerType, ServerOpcodes, UnitFlags};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{aura_types, spell_effect_types};
use wow_data::{
    CreatureTemplateLifecycleRecordLikeCpp, CreatureTemplateLifecycleStoreLikeCpp,
    EffectiveCoreSpellDb2StoresLikeCpp, ServersideSpellStoreLikeCpp, SpellCastTimesStore,
    SpellCastingRequirementsStore, SpellCategoriesStore, SpellCooldownsStore, SpellDurationEntry,
    SpellDurationStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore, SummonPropertiesEntry, SummonPropertiesStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, Creature, CreatureCombatLogStatsLikeCpp,
    MapObjectRecord, Player, PlayerDeathOperationContext, PlayerEffectiveCombatStatsLikeCpp,
    ReactState, SpellCastMetadata, UNIT_MASK_CONTROLABLE_GUARDIAN, UNIT_MASK_GUARDIAN,
    UNIT_MASK_PUPPET, UNIT_SUMMON_SLOT_TOTEM,
};
use wow_map::MapKey;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, WorldSession};
use wow_world_application::cleanup_shared_runtime_state;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::{CreatureTextCatalogsLikeCpp, tick_live_guardians_on_maps_like_cpp};
use wow_world_entities::{
    CreatureSpawnCatalogsLikeCpp, PlayerMovementHostLikeCpp,
    cleanup_creature_totems_and_controlled_from_core_like_cpp,
};
use wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp;
use wow_world_test_support::map_objects::shared_map_manager;

const NPC_WATER_ELEM: u32 = 510;
const NPC_SHADOWFIEND: u32 = 19_668;
const NPC_FERAL_SPIRIT: u32 = 29_264;
const NPC_MIRROR_IMAGE: u32 = 31_216;
const NPC_PUPPET_EYE: u32 = 90_310;
const NPC_TOTEM_STR: u32 = 5_874;
const NPC_ENEMY: u32 = 90_399;

const SPELL_SUMMON_WATER_ELEM: i32 = 98_601;
const SPELL_SUMMON_MIRROR_IMAGE: i32 = 98_602;
const SPELL_SUMMON_SHADOWFIEND: i32 = 98_603;
const SPELL_SUMMON_FERAL_SPIRIT: i32 = 98_604;
const SPELL_SUMMON_PUPPET: i32 = 98_605;
const SPELL_SUMMON_TOTEM: i32 = 98_606;
const SPELL_WATERBOLT: i32 = 31_707;
const SPELL_TOTEM_BUFF: i32 = 98_610;
const SPELL_THRESHOLD_HEALTH: i32 = 98_611;
const SPELL_THRESHOLD_POWER: i32 = 98_612;

// SummonProperties IDs (note: 64 is in `is_multi_summon_properties_id_like_cpp`)
const SUMMON_PROP_PET_GUARDIAN: u32 = 41;
const SUMMON_PROP_MULTI_GUARDIAN: u32 = 64;
const SUMMON_PROP_GUARDIAN: u32 = 42;
const SUMMON_PROP_PUPPET: u32 = 43;
const SUMMON_PROP_TOTEM_EARTH: u32 = 44;

fn db2_eff(
    id: u32,
    spell_id: i32,
    effect: u32,
    aura: i16,
    bp: i32,
    misc0: i32,
    misc1: i32,
    implicit0: i16,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura: aura,
        effect_aura_period: 0,
        effect_base_points: bp,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_die_sides: 0,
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
        effect_misc_value: [misc0, misc1],
        effect_radius_index: [0, 0],
        effect_spell_class_mask: [0; 4],
        implicit_target: [implicit0, 0],
        spell_id: spell_id as u32,
    }
}

fn db2_misc(id: u32, spell_id: i32, dur_idx: u16) -> SpellMiscEntry {
    SpellMiscEntry {
        id,
        attributes: [0; 15],
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index: dur_idx,
        range_index: 0,
        school_mask: 0x10,
        speed: 0.0,
        launch_delay: 0.0,
        min_duration: 0.0,
        spell_icon_file_data_id: 0,
        active_icon_file_data_id: 0,
        content_tuning_id: 0,
        show_future_spell_player_condition_id: 0,
        spell_id: spell_id as u32,
    }
}

struct P2201Harness {
    session: WorldSession,
    rx_inst: flume::Receiver<Vec<u8>>,
    rx_realm: flume::Receiver<Vec<u8>>,
    canonical: wow_world_core::session::SharedCanonicalMapManager,
    registry: Arc<PlayerRegistry>,
    player_guid: ObjectGuid,
    item_gen: ObjectGuidGenerator,
    spawns: CreatureSpawnCatalogsLikeCpp,
    text_catalogs: CreatureTextCatalogsLikeCpp,
}

impl P2201Harness {
    fn new(counter: i64) -> Self {
        use aura_types as at;
        use spell_effect_types as et;

        let all_ids = [
            SPELL_SUMMON_WATER_ELEM,
            SPELL_SUMMON_MIRROR_IMAGE,
            SPELL_SUMMON_SHADOWFIEND,
            SPELL_SUMMON_FERAL_SPIRIT,
            SPELL_SUMMON_PUPPET,
            SPELL_SUMMON_TOTEM,
            SPELL_WATERBOLT,
            SPELL_TOTEM_BUFF,
            SPELL_THRESHOLD_HEALTH,
            SPELL_THRESHOLD_POWER,
        ];
        let misc_entries = vec![
            db2_misc(1, SPELL_SUMMON_WATER_ELEM, 1),
            db2_misc(2, SPELL_SUMMON_MIRROR_IMAGE, 1),
            db2_misc(3, SPELL_SUMMON_SHADOWFIEND, 1),
            db2_misc(4, SPELL_SUMMON_FERAL_SPIRIT, 1),
            db2_misc(5, SPELL_SUMMON_PUPPET, 1),
            db2_misc(6, SPELL_SUMMON_TOTEM, 1),
            db2_misc(7, SPELL_WATERBOLT, 0),
            db2_misc(8, SPELL_TOTEM_BUFF, 1),
            db2_misc(9, SPELL_THRESHOLD_HEALTH, 1),
            db2_misc(10, SPELL_THRESHOLD_POWER, 1),
        ];
        let db2_effects = vec![
            db2_eff(
                1,
                SPELL_SUMMON_WATER_ELEM,
                et::SPELL_EFFECT_SUMMON,
                0,
                1,
                NPC_WATER_ELEM as i32,
                SUMMON_PROP_PET_GUARDIAN as i32,
                1,
            ),
            db2_eff(
                2,
                SPELL_SUMMON_MIRROR_IMAGE,
                et::SPELL_EFFECT_SUMMON,
                0,
                3,
                NPC_MIRROR_IMAGE as i32,
                SUMMON_PROP_MULTI_GUARDIAN as i32,
                1,
            ),
            db2_eff(
                3,
                SPELL_SUMMON_SHADOWFIEND,
                et::SPELL_EFFECT_SUMMON,
                0,
                1,
                NPC_SHADOWFIEND as i32,
                SUMMON_PROP_GUARDIAN as i32,
                1,
            ),
            db2_eff(
                4,
                SPELL_SUMMON_FERAL_SPIRIT,
                et::SPELL_EFFECT_SUMMON,
                0,
                1,
                NPC_FERAL_SPIRIT as i32,
                SUMMON_PROP_PET_GUARDIAN as i32,
                1,
            ),
            db2_eff(
                5,
                SPELL_SUMMON_PUPPET,
                et::SPELL_EFFECT_SUMMON,
                0,
                1,
                NPC_PUPPET_EYE as i32,
                SUMMON_PROP_PUPPET as i32,
                1,
            ),
            db2_eff(
                6,
                SPELL_SUMMON_TOTEM,
                et::SPELL_EFFECT_SUMMON,
                0,
                1,
                NPC_TOTEM_STR as i32,
                SUMMON_PROP_TOTEM_EARTH as i32,
                1,
            ),
            db2_eff(
                7,
                SPELL_WATERBOLT,
                et::SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                500,
                0,
                0,
                6,
            ),
            db2_eff(
                8,
                SPELL_TOTEM_BUFF,
                et::SPELL_EFFECT_APPLY_AREA_AURA_PARTY,
                at::SPELL_AURA_DUMMY as i16,
                155,
                0,
                0,
                1,
            ),
            db2_eff(
                9,
                SPELL_THRESHOLD_HEALTH,
                et::SPELL_EFFECT_APPLY_AURA,
                at::SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT as i16,
                35,
                0,
                0,
                1,
            ),
            db2_eff(
                10,
                SPELL_THRESHOLD_POWER,
                et::SPELL_EFFECT_APPLY_AURA,
                at::SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT as i16,
                50,
                0,
                0,
                1,
            ),
        ];

        let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
            all_ids.iter().map(|&sid| (sid as u32, 0u8)),
        );
        for sid in all_ids {
            base.insert(
                sid,
                wow_data::SpellInfo {
                    spell_id: sid,
                    cast_time_ms: 0,
                    cooldown_ms: 0,
                    recovery_time_ms: 0,
                    effect_type: 0,
                    effect_base_points: 0,
                    effect_bonus_coefficient: 0.0,
                    aura_type: None,
                    display_flags: 0,
                    requires_spell_focus: 0,
                    power_costs: Vec::new(),
                    effects: Vec::new(),
                },
            );
        }
        let spell = Arc::new(base.hydrate_effective_core_db2_like_cpp(
            EffectiveCoreSpellDb2StoresLikeCpp::new(
                SpellCategoriesStore::from_entries([]),
                SpellMiscStore::from_entries(misc_entries.clone()),
                SpellEffectDb2Store::from_entries(db2_effects),
                SpellShapeshiftStore::from_entries([]),
                SpellInterruptsStore::from_entries([]),
                SpellCastTimesStore::from_entries([]),
                SpellCooldownsStore::from_entries([]),
                SpellCastingRequirementsStore::from_entries([]),
                SpellPowerStore::from_entries([]),
                SpellPowerDifficultyStore::from_entries([]),
            ),
        ));
        let duration = Arc::new(SpellDurationStore::from_entries([SpellDurationEntry {
            id: 1,
            duration: 45_000,
            duration_per_level: 0,
            max_duration: 45_000,
        }]));
        let summon_props = Arc::new(SummonPropertiesStore::from_entries([
            SummonPropertiesEntry {
                id: SUMMON_PROP_PET_GUARDIAN,
                control: 2,
                faction: 0,
                title: 1,
                slot: 0,
                flags: [0, 0],
            },
            SummonPropertiesEntry {
                id: SUMMON_PROP_MULTI_GUARDIAN,
                control: 1,
                faction: 0,
                title: 2,
                slot: 0,
                flags: [0, 0],
            },
            SummonPropertiesEntry {
                id: SUMMON_PROP_GUARDIAN,
                control: 1,
                faction: 0,
                title: 2,
                slot: 0,
                flags: [0, 0],
            },
            SummonPropertiesEntry {
                id: SUMMON_PROP_PUPPET,
                control: 3,
                faction: 0,
                title: 0,
                slot: 0,
                flags: [0, 0],
            },
            SummonPropertiesEntry {
                id: SUMMON_PROP_TOTEM_EARTH,
                control: 1,
                faction: 0,
                title: 4,
                slot: 1,
                flags: [0, 0],
            },
        ]));

        let make_tpl = |entry: u32, spell0: u32| {
            let mut tpl = CreatureTemplateLifecycleRecordLikeCpp::default();
            tpl.entry = entry;
            tpl.spells[0] = spell0;
            tpl
        };
        let template_store = Arc::new(CreatureTemplateLifecycleStoreLikeCpp::from_templates([
            make_tpl(NPC_WATER_ELEM, SPELL_WATERBOLT as u32),
            make_tpl(NPC_MIRROR_IMAGE, SPELL_WATERBOLT as u32),
            make_tpl(NPC_SHADOWFIEND, 0),
            make_tpl(NPC_FERAL_SPIRIT, 0),
            make_tpl(NPC_PUPPET_EYE, 0),
            make_tpl(NPC_TOTEM_STR, SPELL_TOTEM_BUFF as u32),
        ]));

        let (send_tx, send_rx) = flume::bounded(512);
        let (realm_tx, realm_rx) = flume::bounded(512);
        let (cmd_tx, _cmd_rx) = flume::bounded(64);
        let (_pkt_tx, pkt_rx) = flume::bounded(8);
        let player_guid = ObjectGuid::create_player(1, counter);
        let pos = Position::new(10.0, 10.0, 0.0, 0.0);

        let canonical = shared_map_manager();
        canonical.lock().unwrap().create_world_map(0, 0);

        let mut player = Player::new(Some(1), false);
        let u = player.unit_mut();
        u.world_mut().object_mut().create(player_guid);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_level(80);
        u.set_display_id(4_900, true);
        u.set_max_health(10_000);
        u.set_health(10_000);
        u.set_power_index(PowerType::Mana, Some(0));
        u.set_display_power(PowerType::Mana);
        u.set_max_power(PowerType::Mana, 10_000);
        u.set_power(PowerType::Mana, 10_000);
        u.set_death_state(DeathState::Alive);
        u.set_faction(1);
        u.world_mut().object_mut().add_to_world();
        player.replace_effective_combat_stats_like_cpp(PlayerEffectiveCombatStatsLikeCpp {
            stats: [100, 100, 1_000, 100, 100],
            armor: 10_000,
            attack_power: 4_000,
            spell_power: 0,
            mod_damage_done_pos: [0, 0, 2_000, 2_000, 3_000, 2_500, 0],
            ..PlayerEffectiveCombatStatsLikeCpp::default()
        });

        let handle = {
            let mut guard = canonical.lock().unwrap();
            let handle = guard
                .install_detached_player_like_cpp(Box::new(player))
                .unwrap();
            guard
                .attach_player_like_cpp(handle, MapKey::new(0, 0), pos)
                .unwrap();
            handle
        };

        let mut session = WorldSession::new(
            counter as u32,
            "GUARDIAN_TEST".into(),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".into(),
            pkt_rx,
            send_tx.clone(),
            build_dispatch_table(),
        );
        let registry = Arc::new(PlayerRegistry::new());
        session.set_canonical_map_manager(Arc::clone(&canonical));
        session.set_player_registry(Arc::clone(&registry));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
            core.current_map_id = 0;
            core.install_realm_send_channel_for_test(realm_tx.clone());
        }
        session.set_state(SessionState::LoggedIn);
        wow_world::install_summon_properties_store_like_cpp(&mut session, summon_props);
        session.set_creature_template_lifecycle_store_like_cpp(template_store);
        {
            let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
            cat.spell_catalogs.spell_store = Some(Arc::clone(&spell));
            cat.spell_catalogs.spell_misc_store =
                Some(Arc::new(SpellMiscStore::from_entries(misc_entries)));
            cat.spell_catalogs.spell_duration_store = Some(duration);
            cat.spell_catalogs.serverside_spell_store =
                Some(Arc::new(ServersideSpellStoreLikeCpp::default()));
            cat.spell_catalogs.spell_area_store =
                Some(Arc::new(wow_data::SpellAreaStoreLikeCpp::default()));
            cat.quests.store = Some(Arc::new(wow_data::quest::QuestStore::default()));
        }
        let _ = SessionHubHostLikeCpp::core(&session).with_owned_player_mut_like_cpp(|player| {
            let mut spells = player.spell_runtime_like_cpp().clone();
            spells.set_row_authority_like_cpp(true, true);
            player.replace_spell_runtime_like_cpp(spells);
            player
                .gameplay_state_mut()
                .quests
                .set_status_authority_complete_like_cpp(true);
            player
                .unit_mut()
                .subsystems_mut()
                .auras
                .set_persisted_player_aura_authority_complete_like_cpp(true);
            player
                .inventory_runtime_mut_like_cpp()
                .set_equipment_inventory_authority_complete_like_cpp(true);
        });

        registry.register_or_replace(
            player_guid,
            PlayerSessionRegistrationLikeCpp {
                identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                    "Summoner",
                    counter as u32,
                    0,
                    0,
                    1,
                    8,
                    0,
                    0,
                    "enUS",
                    Some(handle),
                ),
                placement: PlayerDirectoryPlacementLikeCpp {
                    map_id: 0,
                    instance_id: 0,
                    position: pos,
                    is_in_world: true,
                    level: 80,
                    is_alive: true,
                },
                active_loot_rolls: Vec::new(),
                send_tx,
                realm_send_tx: realm_tx,
                command_tx: cmd_tx,
                session_phase_tx: detached_session_phase_rail_like_cpp(),
                durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                    DurableCreatureRuntimeCommandsLikeCpp::default(),
                )),
                client_visible_guids_like_cpp: Default::default(),
                client_visible_transports_like_cpp: Default::default(),
                advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
                visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
            },
            Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
        );

        let mut text_catalogs = CreatureTextCatalogsLikeCpp::default();
        text_catalogs.spell_store = Some(spell);

        Self {
            session,
            rx_inst: send_rx,
            rx_realm: realm_rx,
            canonical,
            registry,
            player_guid,
            item_gen: ObjectGuidGenerator::new(HighGuid::Item, 1),
            spawns: CreatureSpawnCatalogsLikeCpp::default(),
            text_catalogs,
        }
    }

    fn spawn_hostile_enemy(&self, counter: i64, pos: Position, hp: u64) -> ObjectGuid {
        let guid = ObjectGuid::create_creature_like_cpp(1, 0, NPC_ENEMY, counter);
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(guid);
        c.unit_mut().world_mut().object_mut().set_entry(NPC_ENEMY);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut().world_mut().relocate(pos);
        c.unit_mut().set_level(80);
        c.unit_mut().set_max_health(hp);
        c.unit_mut().set_health(hp);
        c.unit_mut().set_death_state(DeathState::Alive);
        c.unit_mut().set_faction(14);
        c.set_combat_log_stats_like_cpp(CreatureCombatLogStatsLikeCpp {
            armor: 0,
            ..Default::default()
        });
        c.unit_mut().world_mut().object_mut().add_to_world();
        let mut g = self.canonical.lock().unwrap();
        g.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
        guid
    }

    async fn cast_summon(&mut self, spell_id: i32) {
        let cast_id = ObjectGuid::create_world_object(
            HighGuid::Cast,
            0,
            1,
            0,
            0,
            spell_id as u32,
            rand::random::<i64>().abs().max(1),
        );
        execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            &mut self.session,
            &self.item_gen,
            &self.spawns,
            spell_id,
            self.player_guid,
            cast_id,
            SpellCastVisual {
                spell_visual_id: 0,
                script_visual_id: 0,
            },
            SpellTargetData::default(),
            SpellCastMetadata::default(),
        )
        .await
        .expect("cast summon spell");
    }

    fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<u16> {
        let mut out = Vec::new();
        while let Ok(raw) = rx.try_recv() {
            if raw.len() >= 2 {
                out.push(u16::from_le_bytes([raw[0], raw[1]]));
            }
        }
        out
    }

    fn tick_guardians(&self, diff_ms: u32) -> usize {
        let mut dirty = Vec::new();
        tick_live_guardians_on_maps_like_cpp(
            &self.text_catalogs,
            &self.canonical,
            &self.registry,
            &|_| None,
            diff_ms,
            &mut dirty,
        )
    }

    fn creatures_by_entry(&self, entry: u32) -> Vec<ObjectGuid> {
        let g = self.canonical.lock().unwrap();
        let map = g.find_map(0, 0).unwrap().map();
        map.typed_combat_unit_guids_like_cpp()
            .into_iter()
            .filter(|guid| {
                guid.is_creature()
                    && map
                        .get_typed_creature(*guid)
                        .is_some_and(|c| c.entry() == entry)
            })
            .collect()
    }
}

#[tokio::test]
async fn guardian_scaling_combat_ai_class_hooks_sibling_promotion_and_puppet_possess() {
    let mut h = P2201Harness::new(20_101);
    let enemy_ranged = h.spawn_hostile_enemy(30_001, Position::new(22.0, 10.0, 0.0, 0.0), 10_000);

    // 1. Water Elemental (510, controllable guardian): 33% Frost SP (990) + CharmSpellInitialize + ranged Waterbolt cast!
    h.cast_summon(SPELL_SUMMON_WATER_ELEM).await;
    let inst_ops = P2201Harness::drain_opcodes(&h.rx_inst);
    assert!(
        inst_ops.contains(&(ServerOpcodes::PetSpellsMessage as u16)),
        "controllable guardian must send CharmSpellInitialize PetSpellsMessage"
    );
    let we_guid = h.creatures_by_entry(NPC_WATER_ELEM)[0];
    {
        let g = h.canonical.lock().unwrap();
        let map = g.find_map(0, 0).unwrap().map();
        let we = map.get_typed_creature(we_guid).unwrap();
        assert!(
            we.has_unit_type_mask_like_cpp(UNIT_MASK_GUARDIAN | UNIT_MASK_CONTROLABLE_GUARDIAN)
        );
        assert_eq!(we.react_state(), ReactState::Aggressive);
        assert_eq!(
            we.runtime_like_cpp()
                .guardian_runtime_like_cpp
                .unwrap()
                .bonus_spell_damage,
            990
        );
        let p = map.get_typed_player(h.player_guid).unwrap();
        assert!(
            p.unit()
                .subsystems()
                .control
                .controlled_guids
                .contains(&we_guid)
        );
        assert_eq!(p.unit().minion_guid_like_cpp(), Some(we_guid));
    }
    let delivered = h.tick_guardians(500);
    assert!(delivered > 0);
    let enemy_hp_after_bolt = {
        let g = h.canonical.lock().unwrap();
        g.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(enemy_ranged)
            .unwrap()
            .current_health()
    };
    assert_eq!(
        10_000 - enemy_hp_after_bolt,
        500 + 990,
        "Water Elemental Waterbolt must add 33% Frost SP (990) to 500 base damage"
    );
    let bolt_ops = P2201Harness::drain_opcodes(&h.rx_inst);
    assert!(bolt_ops.contains(&(ServerOpcodes::SpellGo as u16)));
    assert!(bolt_ops.contains(&(ServerOpcodes::SpellNonMeleeDamageLog as u16)));

    // Remove Water Elemental so next tests isolate cleanly.
    let _ = wow_world_entities::cleanup_player_totems_and_controlled_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&h.session),
        None,
    );
    let _ = P2201Harness::drain_opcodes(&h.rx_inst);

    // 2. Mirror Image (31216 x3): copies caster display_id (4900), HP 828, Mana 2428; killing active promotes alive sibling!
    h.cast_summon(SPELL_SUMMON_MIRROR_IMAGE).await;
    let images = h.creatures_by_entry(NPC_MIRROR_IMAGE);
    assert_eq!(images.len(), 3, "Mirror Image must spawn 3 clones");
    let active_img = {
        let mut g = h.canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        for &ig in &images {
            let img = map.get_typed_creature(ig).unwrap();
            assert_eq!(img.unit().data().display_id, 4_900);
            assert_eq!(img.max_health(), 828);
            assert_eq!(img.unit().get_max_power(PowerType::Mana), 2428);
        }
        let active = map
            .get_typed_player(h.player_guid)
            .unwrap()
            .unit()
            .minion_guid_like_cpp()
            .unwrap();
        map.get_typed_creature_mut(active)
            .unwrap()
            .unit_mut()
            .set_death_state(DeathState::JustDied);
        active
    };
    let _ = h.tick_guardians(200);
    {
        let g = h.canonical.lock().unwrap();
        let p = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(h.player_guid)
            .unwrap();
        assert!(
            !p.unit()
                .subsystems()
                .control
                .controlled_guids
                .contains(&active_img)
        );
        let promoted = p
            .unit()
            .minion_guid_like_cpp()
            .expect("alive sibling promoted");
        assert_ne!(promoted, active_img);
        assert!(images.contains(&promoted));
    }
    let _ = wow_world_entities::cleanup_player_totems_and_controlled_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&h.session),
        None,
    );

    // 3. Shadowfiend (19668) Mana Leech (5% max mana) & Feral Spirit (29264) Spirit Hunt (150% wolf+owner heal)!
    let _enemy_melee = h.spawn_hostile_enemy(30_002, Position::new(12.5, 10.0, 0.0, 0.0), 20_000);
    {
        let mut g = h.canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        let _ = map.remove_from_map_like_cpp(enemy_ranged, true);
        let p = map.get_typed_player_mut(h.player_guid).unwrap();
        p.unit_mut().set_power(PowerType::Mana, 5_000);
        p.unit_mut().set_health(5_000);
    }
    h.cast_summon(SPELL_SUMMON_SHADOWFIEND).await;
    h.cast_summon(SPELL_SUMMON_FERAL_SPIRIT).await;
    let wolf_guid = h.creatures_by_entry(NPC_FERAL_SPIRIT)[0];
    {
        let mut g = h.canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        let wolf = map.get_typed_creature_mut(wolf_guid).unwrap();
        assert_eq!(wolf.max_health(), 5_400);
        assert_eq!(wolf.combat_log_stats_like_cpp().armor, 3_500);
        assert_eq!(wolf.unit().base_attack_speed()[0], 1_500);
        wolf.unit_mut().set_health(4_000);
    }
    let _ = P2201Harness::drain_opcodes(&h.rx_inst);
    let _ = P2201Harness::drain_opcodes(&h.rx_realm);
    let _ = h.tick_guardians(500);
    {
        let g = h.canonical.lock().unwrap();
        let map = g.find_map(0, 0).unwrap().map();
        let p = map.get_typed_player(h.player_guid).unwrap();
        assert_eq!(
            p.unit().get_power(PowerType::Mana),
            5_500,
            "Shadowfiend melee hit must restore 5% max mana (+500)"
        );
        // Wolf avg melee dmg = (240 + 400)/2 = 320 -> 150% Spirit Hunt heal = +480 to BOTH wolf and owner!
        assert_eq!(
            p.unit().data().health,
            5_480,
            "Feral Spirit Spirit Hunt (58877) must heal owner for 150% of wolf damage"
        );
        assert_eq!(
            map.get_typed_creature(wolf_guid).unwrap().current_health(),
            4_480,
            "Feral Spirit Spirit Hunt (58877) must heal wolf for 150% of wolf damage"
        );
    }
    let inst_ops = P2201Harness::drain_opcodes(&h.rx_inst);
    let realm_ops = P2201Harness::drain_opcodes(&h.rx_realm);
    assert!(inst_ops.contains(&(ServerOpcodes::AttackerStateUpdate as u16)));
    assert!(inst_ops.contains(&(ServerOpcodes::SpellEnergizeLog as u16)));
    assert!(realm_ops.contains(&(ServerOpcodes::PowerUpdate as u16)));

    // 4. Puppet (`SUMMON_CATEGORY_PUPPET`): possesses on summon (`ControlUpdate` REALM + `PetSpellsMessage`), releases & unsummons on death!
    h.cast_summon(SPELL_SUMMON_PUPPET).await;
    let puppet_guid = h.creatures_by_entry(NPC_PUPPET_EYE)[0];
    {
        let mut g = h.canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        let pup = map.get_typed_creature(puppet_guid).unwrap();
        assert!(pup.has_unit_type_mask_like_cpp(UNIT_MASK_PUPPET));
        assert_eq!(pup.react_state(), ReactState::Passive);
        assert_eq!(
            map.get_typed_player(h.player_guid)
                .unwrap()
                .unit()
                .subsystems()
                .control
                .charmed_guid,
            Some(puppet_guid)
        );
        // Kill the puppet; Puppet::Update must release possess and unsummon it.
        map.get_typed_creature_mut(puppet_guid)
            .unwrap()
            .unit_mut()
            .set_death_state(DeathState::JustDied);
    }
    let _ = P2201Harness::drain_opcodes(&h.rx_realm);
    let _ = h.tick_guardians(200);
    assert!(
        h.creatures_by_entry(NPC_PUPPET_EYE).is_empty(),
        "dead puppet must be unsummoned"
    );
    {
        let g = h.canonical.lock().unwrap();
        let p = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(h.player_guid)
            .unwrap();
        assert_eq!(p.unit().subsystems().control.charmed_guid, None);
    }
    let pup_realm_ops = P2201Harness::drain_opcodes(&h.rx_realm);
    assert!(pup_realm_ops.contains(&(ServerOpcodes::ControlUpdate as u16)));
}

#[tokio::test]
async fn native_player_death_logout_and_creature_death_retire_guards_and_clean_totems_and_controlled()
 {
    let mut h = P2201Harness::new(20_102);

    // 1. Native player death with active Shaman totem + controlled Shadowfiend + [328, 468] threshold auras!
    h.cast_summon(SPELL_SUMMON_TOTEM).await;
    h.cast_summon(SPELL_SUMMON_SHADOWFIEND).await;
    let totem_guid = h.creatures_by_entry(NPC_TOTEM_STR)[0];
    let fiend_guid = h.creatures_by_entry(NPC_SHADOWFIEND)[0];

    // Seed active [328, 468] threshold auras + PET_IN_COMBAT flag on player.
    SessionHubHostLikeCpp::core(&h.session)
        .with_owned_player_mut_like_cpp(|p| {
            let flags = p.unit().unit_flags_like_cpp();
            p.unit_mut()
                .set_unit_flags_like_cpp(flags | UnitFlags::PET_IN_COMBAT);
            let auras = &mut p.unit_mut().subsystems_mut().auras;
            for (slot, (sid, aura_kind)) in [
                (40u8, (SPELL_THRESHOLD_HEALTH, 468i32)),
                (41u8, (SPELL_THRESHOLD_POWER, 328i32)),
            ] {
                auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                    spell_id: sid,
                    difficulty_id: 0,
                    caster_guid: h.player_guid,
                    slot,
                    duration_total: 45_000,
                    duration_remaining: 45_000,
                    stack_count: 1,
                    aura_flags: 0x09,
                    effect_mask: 1,
                    aura_interrupt_flags: 0,
                    aura_interrupt_flags2: 0,
                    represented_effect: None,
                    represented_amount: 35,
                    represented_effect_amounts: Vec::new(),
                    represented_misc_value: None,
                    represented_multiplier: 1.0,
                    applied_at: Instant::now(),
                });
                auras
                    .applied_aura_types
                    .entry(aura_kind)
                    .or_default()
                    .push(AppliedAuraRef::new(sid as u32, h.player_guid, slot, 1));
            }
        })
        .unwrap();

    // Lethal native damage MUST succeed (both final remaining guards retired!) and clean up totem + guardian!
    let result = PlayerMovementHostLikeCpp::apply_native_player_damage_like_cpp(
        &mut h.session,
        10_000,
        PlayerDeathOperationContext::new(h.player_guid, false),
        &Default::default(),
        &h.item_gen,
    )
    .await
    .expect("native death must succeed with live totems, controlled guardians, and 328/468 auras");
    assert!(result.killed);
    assert!(
        h.creatures_by_entry(NPC_TOTEM_STR).is_empty(),
        "totem must be unsummoned on native death"
    );
    assert!(
        h.creatures_by_entry(NPC_SHADOWFIEND).is_empty(),
        "guardian must be unsummoned on native death"
    );
    {
        let g = h.canonical.lock().unwrap();
        let map = g.find_map(0, 0).unwrap().map();
        let p = map.get_typed_player(h.player_guid).unwrap();
        assert_eq!(p.unit().death_state(), DeathState::JustDied);
        assert_eq!(
            p.unit().subsystems().control.summon_slots[UNIT_SUMMON_SLOT_TOTEM],
            ObjectGuid::EMPTY
        );
        assert!(p.unit().subsystems().control.controlled_guids.is_empty());
        assert_eq!(p.unit().minion_guid_like_cpp(), None);
        assert!(
            !p.unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::PET_IN_COMBAT)
        );
        assert!(
            !p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_TOTEM_BUFF && a.caster_guid == totem_guid),
            "totem area aura must be stripped on owner native death"
        );
        let _ = fiend_guid;
    }

    // 2. Player logout cleanup (`cleanup_shared_runtime_state`) also unsummons totems & controlled guardians!
    let mut h2 = P2201Harness::new(20_103);
    h2.cast_summon(SPELL_SUMMON_TOTEM).await;
    h2.cast_summon(SPELL_SUMMON_SHADOWFIEND).await;
    assert_eq!(h2.creatures_by_entry(NPC_TOTEM_STR).len(), 1);
    assert_eq!(h2.creatures_by_entry(NPC_SHADOWFIEND).len(), 1);
    let _ = cleanup_shared_runtime_state(&mut h2.session);
    assert!(
        h2.creatures_by_entry(NPC_TOTEM_STR).is_empty(),
        "totem must be unsummoned on logout"
    );
    assert!(
        h2.creatures_by_entry(NPC_SHADOWFIEND).is_empty(),
        "guardian must be unsummoned on logout"
    );

    // 3. Creature death cleanup (`cleanup_creature_totems_and_controlled_from_core_like_cpp`) removes creature's totems & minions!
    let h3 = P2201Harness::new(20_104);
    let boss_guid = h3.spawn_hostile_enemy(30_010, Position::new(15.0, 10.0, 0.0, 0.0), 5_000);
    let boss_totem = ObjectGuid::create_creature_like_cpp(1, 0, NPC_TOTEM_STR, 30_011);
    let boss_add = ObjectGuid::create_creature_like_cpp(1, 0, NPC_SHADOWFIEND, 30_012);
    {
        let mut g = h3.canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        for (guid, entry) in [(boss_totem, NPC_TOTEM_STR), (boss_add, NPC_SHADOWFIEND)] {
            let mut c = Creature::new(false);
            c.unit_mut().world_mut().object_mut().create(guid);
            c.unit_mut().world_mut().object_mut().set_entry(entry);
            c.unit_mut().world_mut().set_map(0, 0).unwrap();
            c.unit_mut().set_max_health(500);
            c.unit_mut().set_health(500);
            c.unit_mut()
                .subsystems_mut()
                .control
                .set_owner_guid(Some(boss_guid));
            c.set_summon_like_cpp(true);
            c.unit_mut().world_mut().object_mut().add_to_world();
            map.insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
                .unwrap();
        }
        let boss = map.get_typed_creature_mut(boss_guid).unwrap();
        boss.unit_mut()
            .subsystems_mut()
            .control
            .set_summon_slot(UNIT_SUMMON_SLOT_TOTEM, boss_totem);
        boss.unit_mut()
            .subsystems_mut()
            .control
            .controlled_guids
            .insert(boss_add);
    }
    let removed = cleanup_creature_totems_and_controlled_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&h3.session),
        boss_guid,
    );
    assert_eq!(removed, 2);
    assert!(h3.creatures_by_entry(NPC_TOTEM_STR).is_empty());
    assert!(h3.creatures_by_entry(NPC_SHADOWFIEND).is_empty());
    let _ = HashMap::<u32, u32>::new();
}
