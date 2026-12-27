// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.199 integration tests:
//! 1. `.map` `AREA` + `MLIQ` liquid sampling via `LiveTerrainHeights::liquid_status_like_cpp`,
//!    `AreaTableEntry::LiquidTypeID[4]` overrides + `ParentAreaID` fallback, Outland map `530`
//!    `2 -> 15` remap, and `UNDER_WATER` / `IN_WATER` / `WATER_WALK` / `ABOVE_WATER` / `OCEAN_FLOOR`.
//! 2. Submerging, `SMSG_START_MIRROR_TIMER` (`0x270F`, `REALM`), `SMSG_STOP_MIRROR_TIMER`
//!    (`0x2711`, `REALM`), surfacing `+10` regen, `82`/`155`/`164` breathing auras, drowning
//!    `20%` environmental damage + `SMSG_ENVIRONMENTAL_DAMAGE_LOG` (`0x2C1E`, `REALM`),
//!    lethal death + `CriteriaTypeLikeCpp::DieFromEnvironmentalDamage` (`26`).
//! 3. DarkWater fatigue (`FATIGUE_TIMER`, `60_000 ms`, flight/transport skip, ghost
//!    `RepopAtGraveyard`), Lava `FIRE` (`0x04`) absorb shield mitigation, and
//!    `LiquidTypeEntry::SpellID` apply/remove + lava-tick suppression.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::area::{AreaTableEntry, AreaTableStore};
use wow_data::maps_world::{LiquidTypeEntry, LiquidTypeStore};
use wow_data::spell::{aura_types, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, GraveyardStore, ServersideSpellStoreLikeCpp,
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesStore, SpellCooldownsStore,
    SpellDurationEntry, SpellDurationStore, SpellEffectDb2Entry, SpellEffectDb2Store,
    SpellInterruptsEntry, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP, LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP,
    LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP, LIQUID_HEADER_TYPE_OCEAN_LIKE_CPP,
    LIQUID_HEADER_TYPE_WATER_LIKE_CPP, MIRROR_TIMER_BREATH_LIKE_CPP, MIRROR_TIMER_FATIGUE_LIKE_CPP,
    Player, PlayerTransportState, Z_LIQUID_STATUS_ABOVE_WATER_LIKE_CPP,
    Z_LIQUID_STATUS_IN_WATER_LIKE_CPP, Z_LIQUID_STATUS_OCEAN_FLOOR_LIKE_CPP,
    Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP, Z_LIQUID_STATUS_WATER_WALK_LIKE_CPP,
};
use wow_map::MapKey;
use wow_packet::world_packet::WorldPacket;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, WorldSession};
use wow_world::terrain::LiveTerrainHeights;
use wow_world_application::player_aura_application_cx_like_cpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{
    CriteriaTypeLikeCpp, DAMAGE_DROWNING_LIKE_CPP, DAMAGE_LAVA_LIKE_CPP,
    PLAYER_FLAGS_GHOST_LIKE_CPP,
};
use wow_world_entities::{
    CorpseLifecycleCatalogsLikeCpp, CreatureSpawnCatalogsLikeCpp,
    SPELL_AURA_INTERRUPT_FLAG_UNDER_WATER_LIKE_CPP, process_player_terrain_status_update_like_cpp,
    tick_player_drowning_and_hazards_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const SPELL_WATER_BREATHING: i32 = 98_401;
const SPELL_MOD_WATER_BREATHING: i32 = 98_402;
const SPELL_FORCE_BREATH_BAR: i32 = 98_403;
const SPELL_UNDERWATER_CANCELLED_BUFF: i32 = 98_404;
const SPELL_LIQUID_AURA: i32 = 98_405;
const SPELL_FIRE_WARD_SHIELD: i32 = 98_406;

fn build_synthetic_map(
    area_id: u16,
    ground_z: f32,
    liquid_flags: u8,
    liquid_entry: u16,
    liquid_level: f32,
) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"MAPS");
    b.extend_from_slice(&10u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    let area_off = 44u32;
    let height_off = area_off + 8;
    let liq_off = height_off + 16;
    b.extend_from_slice(&area_off.to_le_bytes());
    b.extend_from_slice(&8u32.to_le_bytes());
    b.extend_from_slice(&height_off.to_le_bytes());
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&liq_off.to_le_bytes());
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(b"AREA");
    b.extend_from_slice(&0x0001u16.to_le_bytes());
    b.extend_from_slice(&area_id.to_le_bytes());
    b.extend_from_slice(b"MHGT");
    b.extend_from_slice(&0x0001u32.to_le_bytes());
    b.extend_from_slice(&ground_z.to_le_bytes());
    b.extend_from_slice(&ground_z.to_le_bytes());
    b.extend_from_slice(b"MLIQ");
    b.push(0x03);
    b.push(liquid_flags);
    b.extend_from_slice(&liquid_entry.to_le_bytes());
    b.extend_from_slice(&[0u8; 4]);
    b.extend_from_slice(&liquid_level.to_le_bytes());
    b
}

fn liquid_entry(id: u32, sound_bank: u8, spell_id: u32) -> LiquidTypeEntry {
    LiquidTypeEntry {
        id,
        name: format!("Liquid_{id}"),
        texture: std::array::from_fn(|_| String::new()),
        flags: 0,
        sound_bank,
        sound_id: 0,
        spell_id,
        max_darken_depth: 0.0,
        fog_darken_intensity: 0.0,
        amb_darken_intensity: 0.0,
        dir_darken_intensity: 0.0,
        light_id: 0,
        particle_scale: 0.0,
        particle_movement: 0,
        particle_tex_slots: 0,
        material_id: 0,
        minimap_static_col: 0,
        frame_count_texture: [0; 6],
        color: [0; 2],
        float_values: [0.0; 18],
        int_values: [0; 4],
        coefficient: [0.0; 4],
    }
}

fn db2_eff(
    id: u32,
    spell_id: i32,
    effect: u32,
    aura: i16,
    bp: i32,
    misc0: i32,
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
        effect_misc_value: [misc0, 0],
        effect_radius_index: [0, 0],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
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
        school_mask: 0x01,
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

fn build_spell_stores() -> (
    Arc<SpellStore>,
    Arc<SpellMiscStore>,
    Arc<SpellDurationStore>,
) {
    use aura_types as at;
    use spell_effect_types as et;

    let all_ids = [
        SPELL_WATER_BREATHING,
        SPELL_MOD_WATER_BREATHING,
        SPELL_FORCE_BREATH_BAR,
        SPELL_UNDERWATER_CANCELLED_BUFF,
        SPELL_LIQUID_AURA,
        SPELL_FIRE_WARD_SHIELD,
    ];
    let misc_entries = vec![
        db2_misc(1, SPELL_WATER_BREATHING, 1),
        db2_misc(2, SPELL_MOD_WATER_BREATHING, 1),
        db2_misc(3, SPELL_FORCE_BREATH_BAR, 1),
        db2_misc(4, SPELL_UNDERWATER_CANCELLED_BUFF, 1),
        db2_misc(5, SPELL_LIQUID_AURA, 1),
        db2_misc(6, SPELL_FIRE_WARD_SHIELD, 1),
    ];
    let db2_effects = vec![
        db2_eff(
            1,
            SPELL_WATER_BREATHING,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_WATER_BREATHING as i16,
            0,
            0,
        ),
        db2_eff(
            2,
            SPELL_MOD_WATER_BREATHING,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_MOD_WATER_BREATHING as i16,
            50,
            0,
        ),
        db2_eff(
            3,
            SPELL_FORCE_BREATH_BAR,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_FORCE_BREATH_BAR as i16,
            0,
            0,
        ),
        db2_eff(
            4,
            SPELL_UNDERWATER_CANCELLED_BUFF,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_DUMMY as i16,
            0,
            0,
        ),
        db2_eff(
            5,
            SPELL_LIQUID_AURA,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_DUMMY as i16,
            0,
            0,
        ),
        db2_eff(
            6,
            SPELL_FIRE_WARD_SHIELD,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_SCHOOL_ABSORB as i16,
            5_000,
            0x04,
        ),
    ];
    let interrupts = vec![SpellInterruptsEntry {
        id: 1,
        difficulty_id: 0,
        interrupt_flags: 0,
        aura_interrupt_flags: [SPELL_AURA_INTERRUPT_FLAG_UNDER_WATER_LIKE_CPP as i32, 0],
        channel_interrupt_flags: [0, 0],
        spell_id: SPELL_UNDERWATER_CANCELLED_BUFF as u32,
    }];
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
            SpellInterruptsStore::from_entries(interrupts),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    let duration = Arc::new(SpellDurationStore::from_entries([SpellDurationEntry {
        id: 1,
        duration: 60_000,
        duration_per_level: 0,
        max_duration: 60_000,
    }]));
    (
        spell,
        Arc::new(SpellMiscStore::from_entries(misc_entries)),
        duration,
    )
}

struct TempDataDir(PathBuf);

impl TempDataDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "rustycore_p2_199_{tag}_{}_{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        fs::create_dir_all(dir.join("maps")).expect("create temp maps dir");
        Self(dir)
    }

    fn write_map(&self, map_id: u32, gx: i32, gy: i32, bytes: &[u8]) {
        let path = self
            .0
            .join("maps")
            .join(format!("{map_id:04}_{gx:02}_{gy:02}.map"));
        fs::write(path, bytes).expect("write synthetic map tile");
    }
}

impl Drop for TempDataDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct EnvHarness {
    session: WorldSession,
    rx_realm: flume::Receiver<Vec<u8>>,
    item_gen: ObjectGuidGenerator,
    spawns: CreatureSpawnCatalogsLikeCpp,
    graveyards: GraveyardStore,
    _data_dir: TempDataDir,
}

impl EnvHarness {
    fn new(
        tag: &str,
        map_id: u16,
        map_bytes: &[u8],
        area_store: AreaTableStore,
        liquid_store: Arc<LiquidTypeStore>,
        max_hp: u64,
    ) -> Self {
        let data_dir = TempDataDir::new(tag);
        data_dir.write_map(u32::from(map_id), 32, 32, map_bytes);

        let (send_tx, _send_rx) = flume::bounded(512);
        let (realm_tx, realm_rx) = flume::bounded(512);
        let (cmd_tx, _cmd_rx) = flume::bounded(64);
        let (_pkt_tx, pkt_rx) = flume::bounded(8);
        let player_guid = ObjectGuid::create_player(1, 19_901);
        let player_pos = Position::new(0.0, 0.0, 40.0, 0.0);
        let canonical = shared_map_manager();
        canonical
            .lock()
            .unwrap()
            .create_world_map(u32::from(map_id), 0);

        let mut player = Player::new(Some(1), false);
        let u = player.unit_mut();
        u.world_mut().object_mut().create(player_guid);
        u.world_mut().set_map(u32::from(map_id), 0).unwrap();
        u.world_mut().relocate(player_pos);
        u.set_level(80);
        u.set_max_health(max_hp);
        u.set_health(max_hp);
        u.set_death_state(DeathState::Alive);
        u.set_faction(1);
        u.world_mut().object_mut().add_to_world();
        let handle = {
            let mut guard = canonical.lock().unwrap();
            let handle = guard
                .install_detached_player_like_cpp(Box::new(player))
                .unwrap();
            guard
                .attach_player_like_cpp(handle, MapKey::new(u32::from(map_id), 0), player_pos)
                .unwrap();
            handle
        };

        let mut session = WorldSession::new(
            199,
            "HAZARD_TEST".into(),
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
            core.current_map_id = map_id;
            core.install_realm_send_channel_for_test(realm_tx.clone());
        }
        session.set_state(SessionState::LoggedIn);

        let (spell, misc, duration) = build_spell_stores();
        {
            let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
            cat.spell_catalogs.spell_store = Some(spell);
            cat.spell_catalogs.spell_misc_store = Some(misc);
            cat.spell_catalogs.spell_duration_store = Some(duration);
            cat.spell_catalogs.serverside_spell_store =
                Some(Arc::new(ServersideSpellStoreLikeCpp::default()));
            cat.spell_catalogs.spell_area_store =
                Some(Arc::new(wow_data::SpellAreaStoreLikeCpp::default()));
            cat.quests.store = Some(Arc::new(wow_data::quest::QuestStore::default()));
            cat.area_table_store = Some(Arc::new(area_store));
        }
        wow_world::install_liquid_type_store_like_cpp(&mut session, Some(liquid_store));
        session.set_live_terrain_like_cpp(Arc::new(LiveTerrainHeights::new(&data_dir.0)));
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
                    "Diver",
                    199,
                    0,
                    0,
                    1,
                    1,
                    0,
                    0,
                    "enUS",
                    Some(handle),
                ),
                placement: PlayerDirectoryPlacementLikeCpp {
                    map_id,
                    instance_id: 0,
                    position: player_pos,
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

        Self {
            session,
            rx_realm: realm_rx,
            item_gen: ObjectGuidGenerator::new(HighGuid::Item, 1),
            spawns: CreatureSpawnCatalogsLikeCpp::default(),
            graveyards: GraveyardStore::default(),
            _data_dir: data_dir,
        }
    }

    fn apply_aura(&mut self, spell_id: i32, caster_guid: ObjectGuid) {
        let mut spell_state = wow_world_spell::SessionSpellState::new_like_cpp();
        let mut inv = wow_world_inventory::InventoryState::new_like_cpp();
        let loot = wow_world_loot::LootState::new_like_cpp();
        let quests = wow_world_quest::SessionQuestState::new();
        let hub = SessionHubHostLikeCpp::hub_mut(&mut self.session);
        let mut cx = player_aura_application_cx_like_cpp(
            hub,
            &mut spell_state,
            &mut inv,
            &loot,
            &quests,
            false,
        );
        cx.apply_aura_with_effect_mask_like_cpp(spell_id, caster_guid, 60_000, 0x01, 1)
            .expect("apply aura");
    }

    fn remove_aura(&mut self, slot: u8) {
        let mut spell_state = wow_world_spell::SessionSpellState::new_like_cpp();
        let mut inv = wow_world_inventory::InventoryState::new_like_cpp();
        let loot = wow_world_loot::LootState::new_like_cpp();
        let quests = wow_world_quest::SessionQuestState::new();
        let hub = SessionHubHostLikeCpp::hub_mut(&mut self.session);
        let mut cx = player_aura_application_cx_like_cpp(
            hub,
            &mut spell_state,
            &mut inv,
            &loot,
            &quests,
            false,
        );
        cx.remove_aura_like_cpp(slot).expect("remove aura");
    }

    fn drain_realm(&self) -> Vec<(u16, Vec<u8>)> {
        let mut out = Vec::new();
        while let Ok(raw) = self.rx_realm.try_recv() {
            if raw.len() >= 2 {
                out.push((u16::from_le_bytes([raw[0], raw[1]]), raw));
            }
        }
        out
    }

    async fn tick(&mut self, diff_ms: u32) {
        let catalogs = CorpseLifecycleCatalogsLikeCpp {
            item_guid_generator: &self.item_gen,
            creature_spawns: &self.spawns,
            graveyards: &self.graveyards,
        };
        tick_player_drowning_and_hazards_like_cpp(&mut self.session, diff_ms, catalogs).await;
    }

    async fn move_z(&mut self, z: f32) {
        process_player_terrain_status_update_like_cpp(
            &mut self.session,
            0,
            Position::new(0.0, 0.0, z, 0.0),
            &self.spawns,
            &self.item_gen,
        )
        .await;
    }
}

fn decode_start_mirror(raw: &[u8]) -> (i32, i32, i32, i32, i32, bool) {
    let mut pkt = WorldPacket::from_bytes(raw);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::StartMirrorTimer as u16
    );
    let timer = pkt.read_int32().unwrap();
    let value = pkt.read_int32().unwrap();
    let max_value = pkt.read_int32().unwrap();
    let scale = pkt.read_int32().unwrap();
    let spell_id = pkt.read_int32().unwrap();
    let paused = pkt.read_bit().unwrap();
    (timer, value, max_value, scale, spell_id, paused)
}

fn decode_stop_mirror(raw: &[u8]) -> i32 {
    let mut pkt = WorldPacket::from_bytes(raw);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::StopMirrorTimer as u16
    );
    pkt.read_int32().unwrap()
}

fn decode_env_log(raw: &[u8]) -> (ObjectGuid, u8, i32, i32, i32) {
    let mut pkt = WorldPacket::from_bytes(raw);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::EnvironmentalDamageLog as u16
    );
    let victim = pkt.read_packed_guid().unwrap();
    let dmg_type = pkt.read_uint8().unwrap();
    let amount = pkt.read_int32().unwrap();
    let resisted = pkt.read_int32().unwrap();
    let absorbed = pkt.read_int32().unwrap();
    (victim, dmg_type, amount, resisted, absorbed)
}

#[test]
fn liquid_status_resolves_area_overrides_parent_fallback_outland_remap_and_depths() {
    let dir = TempDataDir::new("liquid_status");
    dir.write_map(
        0,
        32,
        32,
        &build_synthetic_map(
            200,
            10.0,
            LIQUID_HEADER_TYPE_WATER_LIKE_CPP | LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP,
            1,
            20.0,
        ),
    );
    dir.write_map(
        530,
        32,
        32,
        &build_synthetic_map(300, 5.0, LIQUID_HEADER_TYPE_OCEAN_LIKE_CPP, 2, 15.0),
    );

    let areas = AreaTableStore::from_entries([
        AreaTableEntry {
            id: 100,
            continent_id: 0,
            parent_area_id: 0,
            area_bit: 0,
            exploration_level: 1,
            mount_flags: 0,
            flags: 0,
        },
        AreaTableEntry {
            id: 200,
            continent_id: 0,
            parent_area_id: 100,
            area_bit: 0,
            exploration_level: 1,
            mount_flags: 0,
            flags: 0,
        },
    ])
    .with_liquid_type_ids_like_cpp([(100, [42, 0, 0, 0])]);

    let liquids = LiquidTypeStore::from_entries([
        liquid_entry(1, 0, 0),
        liquid_entry(2, 1, 0),
        liquid_entry(15, 2, 0),
        liquid_entry(42, 2, 0),
    ]);

    let terrain = LiveTerrainHeights::new(&dir.0);
    let req = LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP | LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP;

    let (status_floor, data_floor) =
        terrain.liquid_status_like_cpp(0, 0.0, 0.0, 10.0, req, 2.03, Some(&areas), Some(&liquids));
    assert_eq!(
        status_floor,
        Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP | Z_LIQUID_STATUS_OCEAN_FLOOR_LIKE_CPP
    );
    let data = data_floor.expect("liquid data");
    assert_eq!(data.entry, 42, "parent AreaTable override must apply");
    assert_eq!(
        data.type_flags,
        LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP | LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP,
        "DarkWater bit must be preserved alongside overridden SoundBank flag"
    );

    let (status_in, _) =
        terrain.liquid_status_like_cpp(0, 0.0, 0.0, 19.0, req, 2.03, Some(&areas), Some(&liquids));
    assert_eq!(status_in, Z_LIQUID_STATUS_IN_WATER_LIKE_CPP);

    let (status_walk, _) =
        terrain.liquid_status_like_cpp(0, 0.0, 0.0, 20.05, req, 2.03, Some(&areas), Some(&liquids));
    assert_eq!(status_walk, Z_LIQUID_STATUS_WATER_WALK_LIKE_CPP);

    let (status_above, _) =
        terrain.liquid_status_like_cpp(0, 0.0, 0.0, 25.0, req, 2.03, Some(&areas), Some(&liquids));
    assert_eq!(status_above, Z_LIQUID_STATUS_ABOVE_WATER_LIKE_CPP);

    let (outland_status, outland_data) = terrain.liquid_status_like_cpp(
        530,
        0.0,
        0.0,
        10.0,
        req,
        2.03,
        Some(&areas),
        Some(&liquids),
    );
    assert_eq!(outland_status, Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP);
    assert_eq!(outland_data.expect("outland data").entry, 15);
}

#[tokio::test]
async fn breath_mirror_timer_auras_surfacing_and_lethal_drowning_criteria() {
    let map_bytes = build_synthetic_map(12, 0.0, LIQUID_HEADER_TYPE_WATER_LIKE_CPP, 1, 30.0);
    let liquids = Arc::new(LiquidTypeStore::from_entries([liquid_entry(1, 0, 0)]));
    let mut h = EnvHarness::new(
        "breath",
        0,
        &map_bytes,
        AreaTableStore::default(),
        liquids,
        1_000,
    );
    let player_guid = h.session.player_guid().expect("guid");

    h.apply_aura(SPELL_UNDERWATER_CANCELLED_BUFF, player_guid);
    h.apply_aura(SPELL_MOD_WATER_BREATHING, player_guid);
    let _ = h.drain_realm();

    h.move_z(10.0).await;
    let buff_still_present = h
        .session
        .core()
        .with_owned_player_like_cpp(|p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_UNDERWATER_CANCELLED_BUFF)
        })
        .unwrap();
    assert!(
        !buff_still_present,
        "UnderWater interrupt flag must strip buff on submerge"
    );

    h.tick(1_000).await;
    let pkts = h.drain_realm();
    let starts: Vec<_> = pkts
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::StartMirrorTimer as u16)
        .map(|(_, raw)| decode_start_mirror(raw))
        .collect();
    assert_eq!(starts, vec![(1, 270_000, 270_000, -1, 0, false)]);

    h.tick(20_000).await;
    let _ = h.drain_realm();
    h.move_z(40.0).await;
    h.tick(500).await;
    let regen_start = h
        .drain_realm()
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::StartMirrorTimer as u16)
        .map(|(_, raw)| decode_start_mirror(&raw))
        .expect("regen StartMirrorTimer");
    assert_eq!(regen_start.0, 1);
    assert_eq!(regen_start.3, 10, "surfacing regen scale must be +10");

    h.tick(5_000).await;
    assert!(
        h.drain_realm()
            .iter()
            .any(|(op, raw)| *op == ServerOpcodes::StopMirrorTimer as u16
                && decode_stop_mirror(raw) == 1),
        "fully regenerated breath must emit StopMirrorTimer(BREATH)"
    );

    h.apply_aura(SPELL_FORCE_BREATH_BAR, player_guid);
    let _ = h.drain_realm();
    h.tick(1_000).await;
    assert!(
        h.drain_realm()
            .iter()
            .any(|(op, raw)| *op == ServerOpcodes::StartMirrorTimer as u16
                && decode_start_mirror(raw).0 == 1),
        "FORCE_BREATH_BAR (164) must activate breath timer on dry land"
    );

    h.apply_aura(SPELL_WATER_BREATHING, player_guid);
    let _ = h.drain_realm();
    h.tick(1_000).await;
    assert!(
        h.drain_realm()
            .iter()
            .any(|(op, raw)| *op == ServerOpcodes::StopMirrorTimer as u16
                && decode_stop_mirror(raw) == 1),
        "WATER_BREATHING (82) must emit StopMirrorTimer(BREATH)"
    );

    let slots_to_remove: Vec<u8> = h
        .session
        .core()
        .with_owned_player_like_cpp(|p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .filter(|a| {
                    matches!(
                        a.spell_id,
                        SPELL_WATER_BREATHING | SPELL_MOD_WATER_BREATHING
                    )
                })
                .map(|a| a.slot)
                .collect()
        })
        .unwrap();
    for slot in slots_to_remove {
        h.remove_aura(slot);
    }
    h.session.core().with_owned_player_mut_like_cpp(|p| {
        p.unit_mut().set_health(180);
    });
    let _ = h.drain_realm();

    h.tick(1_000).await;
    let _ = h.drain_realm();
    h.tick(181_000).await;

    let death_pkts = h.drain_realm();
    let env_log = death_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::EnvironmentalDamageLog as u16)
        .map(|(_, raw)| decode_env_log(raw))
        .expect("EnvironmentalDamageLog on drowning");
    assert_eq!(env_log.0, player_guid);
    assert_eq!(env_log.1, DAMAGE_DROWNING_LIKE_CPP);
    assert!(
        (200..=210).contains(&env_log.2),
        "20% of 1000 + [0..=10] jitter, got {}",
        env_log.2
    );
    assert_eq!(
        h.session.hub_ref().resolved_player_is_alive_like_cpp(),
        Some(false),
        "lethal drowning must kill player natively"
    );
    assert_eq!(
        CriteriaTypeLikeCpp::from_u16(26),
        Some(CriteriaTypeLikeCpp::DieFromEnvironmentalDamage)
    );
    // C++ `Player::Update` runs `Player::KillPlayer` after `JUST_DIED` -> `StopMirrorTimers(0..3)`.
    assert!(wow_world_entities::kill_player_like_cpp(&mut h.session, &h.spawns).await);
    let stopped_timers: Vec<i32> = h
        .drain_realm()
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::StopMirrorTimer as u16)
        .map(|(_, raw)| decode_stop_mirror(&raw))
        .collect();
    assert_eq!(stopped_timers, vec![0, 1, 2]);
    let breath_after = h
        .session
        .core()
        .with_owned_player_like_cpp(|p| {
            p.gameplay_state().mirror_timers.timers[MIRROR_TIMER_BREATH_LIKE_CPP]
        })
        .unwrap();
    assert_eq!(breath_after, -1);
}

#[tokio::test]
async fn fatigue_ghost_repop_lava_fire_absorb_and_liquid_spell_aura_work_like_cpp() {
    let dark_map = build_synthetic_map(
        12,
        0.0,
        LIQUID_HEADER_TYPE_OCEAN_LIKE_CPP | LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP,
        2,
        20.0,
    );
    let liquids = Arc::new(LiquidTypeStore::from_entries([
        liquid_entry(2, 1, 0),
        liquid_entry(3, 2, 0),
        liquid_entry(4, 2, SPELL_LIQUID_AURA as u32),
    ]));
    let mut h = EnvHarness::new(
        "fatigue",
        0,
        &dark_map,
        AreaTableStore::default(),
        Arc::clone(&liquids),
        1_000,
    );

    h.session.core().with_owned_player_mut_like_cpp(|p| {
        p.gameplay_state_mut().transport = Some(PlayerTransportState {
            guid: ObjectGuid::EMPTY,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            orientation: 0.0,
            seat: 0,
            time: 0,
            prev_time: None,
            vehicle_id: None,
        });
    });
    h.move_z(19.0).await;
    h.tick(1_000).await;
    assert!(
        h.drain_realm()
            .iter()
            .all(|(op, _)| *op != ServerOpcodes::StartMirrorTimer as u16),
        "DarkWater fatigue must be suppressed on transport"
    );

    h.session.core().with_owned_player_mut_like_cpp(|p| {
        p.gameplay_state_mut().transport = None;
        p.unit_mut().set_health(0);
        p.unit_mut().set_death_state(DeathState::Dead);
        p.set_player_flag(PLAYER_FLAGS_GHOST_LIKE_CPP);
    });
    h.move_z(19.0).await;
    h.tick(1_000).await;
    let fatigue_start = h
        .drain_realm()
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::StartMirrorTimer as u16)
        .map(|(_, raw)| decode_start_mirror(&raw))
        .expect("fatigue StartMirrorTimer");
    assert_eq!(
        fatigue_start,
        (
            MIRROR_TIMER_FATIGUE_LIKE_CPP as i32,
            60_000,
            60_000,
            -1,
            0,
            false
        )
    );

    h.session.core().with_owned_player_mut_like_cpp(|p| {
        p.resurrection_state_mut_like_cpp().death_timer_remaining_ms = 360_000;
    });
    h.tick(61_000).await;
    let death_timer_after = h
        .session
        .core()
        .with_owned_player_like_cpp(|p| p.resurrection_state_like_cpp().death_timer_remaining_ms)
        .unwrap();
    assert_eq!(
        death_timer_after, 0,
        "exhausted ghost must execute RepopAtGraveyard and clear repop countdown"
    );

    // 2) Lava tick (no StartMirrorTimer!) mitigated by FIRE school absorb shield (69).
    let lava_map = build_synthetic_map(12, 0.0, LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP, 3, 20.0);
    let mut lava = EnvHarness::new(
        "lava",
        0,
        &lava_map,
        AreaTableStore::default(),
        Arc::clone(&liquids),
        2_000,
    );
    let lava_guid = lava.session.player_guid().expect("guid");
    lava.apply_aura(SPELL_FIRE_WARD_SHIELD, lava_guid);
    let _ = lava.drain_realm();

    lava.move_z(19.0).await;
    lava.tick(500).await;
    lava.tick(1_100).await;
    let lava_pkts = lava.drain_realm();
    assert!(
        lava_pkts
            .iter()
            .all(|(op, _)| *op != ServerOpcodes::StartMirrorTimer as u16),
        "Lava FIRE_TIMER must never send StartMirrorTimer"
    );
    let lava_log = lava_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::EnvironmentalDamageLog as u16)
        .map(|(_, raw)| decode_env_log(raw))
        .expect("lava EnvironmentalDamageLog");
    assert_eq!(lava_log.1, DAMAGE_LAVA_LIKE_CPP);
    assert_eq!(
        lava_log.2, 0,
        "5000 FIRE shield must fully absorb ~200 lava tick"
    );
    assert!(
        (200..=210).contains(&lava_log.4),
        "absorbed must record full lava tick, got {}",
        lava_log.4
    );

    // 3) LiquidTypeEntry::SpellID applies on enter, suppresses default lava tick, and removes on exit.
    let spell_lava_map = build_synthetic_map(12, 0.0, LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP, 4, 20.0);
    let mut sl = EnvHarness::new(
        "liq_spell",
        0,
        &spell_lava_map,
        AreaTableStore::default(),
        liquids,
        2_000,
    );
    let _ = sl.drain_realm();
    sl.move_z(19.0).await;
    let has_liq_aura = sl
        .session
        .core()
        .with_owned_player_like_cpp(|p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_LIQUID_AURA)
        })
        .unwrap();
    assert!(
        has_liq_aura,
        "entering liquid with SpellID must apply triggered liquid aura"
    );
    let _ = sl.drain_realm();
    sl.tick(1_500).await;
    sl.tick(1_500).await;
    assert!(
        sl.drain_realm()
            .iter()
            .all(|(op, _)| *op != ServerOpcodes::EnvironmentalDamageLog as u16),
        "default lava damage must be skipped when _lastLiquid->SpellID != 0"
    );

    sl.move_z(40.0).await;
    let still_has_liq_aura = sl
        .session
        .core()
        .with_owned_player_like_cpp(|p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_LIQUID_AURA)
        })
        .unwrap();
    assert!(
        !still_has_liq_aura,
        "leaving liquid must remove _lastLiquid->SpellID aura"
    );
}
