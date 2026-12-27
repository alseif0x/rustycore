// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.217 integration tests:
//! 1. Static VMap WMO `GetLocationInfo` / `getAreaAndLiquidData`, `WMOAreaTable.db2` exact +
//!    `WmoGroupID = -1` fallback lookup, `AreaFlags::{ForceIndoors, ForceOutdoors}`,
//!    login/worldport `apply_post_add_zone_from_terrain_like_cpp`, and live `CMSG_MOVE_HEARTBEAT`
//!    indoor mount/aura dismount (`SPELL_ATTR0_ONLY_OUTDOORS` / `SPELL_ATTR0_ONLY_INDOORS`).
//! 2. `WmoLiquid::GetLiquidHeight` bilinear triangle interpolation (`dx > dy` & `dx <= dy`) +
//!    `0x0F` disabled-tile holes, WMO interior Water breath timer & Magma fire damage, and
//!    `IsInWMOInterior(mogpFlags & 0x2000)` suppression of underlying `.map` liquid.
//! 3. `MOD_M2` skip, `VMAP_DISABLE_AREAFLAG` / `VMAP_DISABLE_LIQUIDSTATUS` disable flags,
//!    Outland map `530` liquid `2 -> 15` remap + `AreaTableEntry::LiquidTypeID[SoundBank]`
//!    override with `ParentAreaID` fallback, and 2-story stacked WMO floor selection.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::area::{
    AREA_FLAG_FORCE_INDOORS_LIKE_CPP, AREA_FLAG_FORCE_OUTDOORS_LIKE_CPP,
    AREA_FLAG_IS_SUBZONE_LIKE_CPP, AreaTableEntry, AreaTableStore,
};
use wow_data::maps_world::{
    LiquidTypeEntry, LiquidTypeStore, WmoAreaTableEntry, WmoAreaTableLookupLikeCpp,
};
use wow_data::spell::attributes::{SPELL_ATTR0_ONLY_INDOORS, SPELL_ATTR0_ONLY_OUTDOORS};
use wow_data::spell::{aura_types, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, GraveyardStore, MapEntry, MapStore,
    ServersideSpellStoreLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesStore, SpellCooldownsStore, SpellDurationEntry, SpellDurationStore,
    SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP, LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP,
    LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP, LIQUID_HEADER_TYPE_OCEAN_LIKE_CPP,
    LIQUID_HEADER_TYPE_WATER_LIKE_CPP, MIRROR_TIMER_BREATH_LIKE_CPP, Player,
    UNDERWATER_INLAVA_LIKE_CPP, UNDERWATER_INWATER_LIKE_CPP, Z_LIQUID_STATUS_NO_WATER_LIKE_CPP,
    Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP,
};
use wow_map::MapKey;
use wow_map::vmap::{
    LIQUID_TILE_SIZE, MOD_HAS_BOUND, MOD_M2, StaticVMapManager, VMAP_DISABLE_AREAFLAG,
    VMAP_DISABLE_LIQUIDSTATUS, VMAP_MAGIC, VMapPosition, Vec3,
};
use wow_packet::packets::movement::MovementInfo;
use wow_packet::world_packet::WorldPacket;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world::terrain::LiveTerrainHeights;
use wow_world_application::player_aura_application_cx_like_cpp;
use wow_world_character::apply_post_add_zone_from_terrain_like_cpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_entities::{
    CorpseLifecycleCatalogsLikeCpp, CreatureSpawnCatalogsLikeCpp,
    process_player_full_terrain_status_like_cpp, tick_player_drowning_and_hazards_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const SPELL_OUTDOOR_MOUNT: i32 = 98_701;
const SPELL_INDOOR_ONLY_BUFF: i32 = 98_702;

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("rustycore-p2-217-{tag}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("maps")).unwrap();
        fs::create_dir_all(dir.join("vmaps")).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_vec3(buf: &mut Vec<u8>, v: Vec3) {
    buf.extend_from_slice(&v.x.to_le_bytes());
    buf.extend_from_slice(&v.y.to_le_bytes());
    buf.extend_from_slice(&v.z.to_le_bytes());
}

fn write_single_leaf_bih(buf: &mut Vec<u8>, low: Vec3, high: Vec3, objects: &[u32]) {
    write_vec3(buf, low);
    write_vec3(buf, high);
    for w in [3u32 << 30, objects.len() as u32, 0u32] {
        buf.extend_from_slice(&w.to_le_bytes());
    }
    let tree_len_pos = buf.len() - 12;
    buf.splice(tree_len_pos..tree_len_pos, 3u32.to_le_bytes());
    buf.extend_from_slice(&(objects.len() as u32).to_le_bytes());
    for &obj in objects {
        buf.extend_from_slice(&obj.to_le_bytes());
    }
}

struct SyntheticLiquidGrid {
    tiles_x: u32,
    tiles_y: u32,
    corner: Vec3,
    liquid_type: u32,
    heights: Vec<f32>,
    flags: Option<Vec<u8>>,
}

struct SyntheticGroupSpec {
    low: Vec3,
    high: Vec3,
    floor_z: f32,
    mogp_flags: u32,
    group_wmo_id: u32,
    liquid: Option<SyntheticLiquidGrid>,
}

fn build_synthetic_wmo_vmo(root_wmo_id: u32, groups: &[SyntheticGroupSpec]) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(VMAP_MAGIC);
    buf.extend_from_slice(b"WMOD");
    buf.extend_from_slice(&8u32.to_le_bytes());
    buf.extend_from_slice(&root_wmo_id.to_le_bytes());
    buf.extend_from_slice(b"GMOD");
    buf.extend_from_slice(&(groups.len() as u32).to_le_bytes());
    let (mut tlow, mut thigh) = (
        Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
        Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY),
    );
    for g in groups {
        tlow = Vec3::new(
            tlow.x.min(g.low.x),
            tlow.y.min(g.low.y),
            tlow.z.min(g.low.z),
        );
        thigh = Vec3::new(
            thigh.x.max(g.high.x),
            thigh.y.max(g.high.y),
            thigh.z.max(g.high.z),
        );
        write_vec3(&mut buf, g.low);
        write_vec3(&mut buf, g.high);
        buf.extend_from_slice(&g.mogp_flags.to_le_bytes());
        buf.extend_from_slice(&g.group_wmo_id.to_le_bytes());
        let verts = [
            Vec3::new(g.low.x, g.low.y, g.floor_z),
            Vec3::new(g.high.x, g.low.y, g.floor_z),
            Vec3::new(g.high.x, g.high.y, g.floor_z),
            Vec3::new(g.low.x, g.high.y, g.floor_z),
        ];
        buf.extend_from_slice(b"VERT");
        buf.extend_from_slice(&(4u32 + 48).to_le_bytes());
        buf.extend_from_slice(&4u32.to_le_bytes());
        for v in verts {
            write_vec3(&mut buf, v);
        }
        buf.extend_from_slice(b"TRIM");
        buf.extend_from_slice(&(4u32 + 24).to_le_bytes());
        buf.extend_from_slice(&2u32.to_le_bytes());
        for idx in [0u32, 1, 2, 0, 2, 3] {
            buf.extend_from_slice(&idx.to_le_bytes());
        }
        buf.extend_from_slice(b"MBIH");
        write_single_leaf_bih(&mut buf, g.low, g.high, &[0, 1]);
        buf.extend_from_slice(b"LIQU");
        if let Some(liq) = &g.liquid {
            let mut p = Vec::new();
            p.extend_from_slice(&liq.tiles_x.to_le_bytes());
            p.extend_from_slice(&liq.tiles_y.to_le_bytes());
            write_vec3(&mut p, liq.corner);
            p.extend_from_slice(&liq.liquid_type.to_le_bytes());
            if liq.tiles_x != 0 && liq.tiles_y != 0 {
                for &h in &liq.heights {
                    p.extend_from_slice(&h.to_le_bytes());
                }
                p.extend_from_slice(liq.flags.as_deref().unwrap());
            } else {
                p.extend_from_slice(&liq.heights[0].to_le_bytes());
            }
            buf.extend_from_slice(&(p.len() as u32).to_le_bytes());
            buf.extend_from_slice(&p);
        } else {
            buf.extend_from_slice(&0u32.to_le_bytes());
        }
    }
    let indices: Vec<u32> = (0..groups.len() as u32).collect();
    buf.extend_from_slice(b"GBIH");
    write_single_leaf_bih(&mut buf, tlow, thigh, &indices);
    buf
}

struct SpawnSpec<'a> {
    flags: u8,
    adt_id: u8,
    spawn_id: u32,
    pos: Vec3,
    scale: f32,
    bound_low: Vec3,
    bound_high: Vec3,
    model_name: &'a str,
}

fn build_vmtree(spawns: &[SpawnSpec<'_>]) -> Vec<u8> {
    let (mut low, mut high) = (
        Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
        Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY),
    );
    for s in spawns {
        low = Vec3::new(
            low.x.min(s.bound_low.x),
            low.y.min(s.bound_low.y),
            low.z.min(s.bound_low.z),
        );
        high = Vec3::new(
            high.x.max(s.bound_high.x),
            high.y.max(s.bound_high.y),
            high.z.max(s.bound_high.z),
        );
    }
    let objs: Vec<u32> = (0..spawns.len() as u32).collect();
    let mut buf = Vec::new();
    buf.extend_from_slice(VMAP_MAGIC);
    buf.extend_from_slice(b"NODE");
    write_single_leaf_bih(&mut buf, low, high, &objs);
    buf.extend_from_slice(b"SIDX");
    buf.extend_from_slice(&(spawns.len() as u32).to_le_bytes());
    for s in spawns {
        buf.extend_from_slice(&s.spawn_id.to_le_bytes());
    }
    buf
}

fn build_vmtile(spawns: &[SpawnSpec<'_>]) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(VMAP_MAGIC);
    buf.extend_from_slice(&(spawns.len() as u32).to_le_bytes());
    for s in spawns {
        buf.push(s.flags);
        buf.push(s.adt_id);
        buf.extend_from_slice(&s.spawn_id.to_le_bytes());
        write_vec3(&mut buf, s.pos);
        write_vec3(&mut buf, Vec3::ZERO);
        buf.extend_from_slice(&s.scale.to_le_bytes());
        write_vec3(&mut buf, s.bound_low);
        write_vec3(&mut buf, s.bound_high);
        buf.extend_from_slice(&(s.model_name.len() as u32).to_le_bytes());
        buf.extend_from_slice(s.model_name.as_bytes());
    }
    buf
}

fn build_map(area_id: u16, ground_z: f32, liquid: Option<(u8, u16, f32)>) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"MAPS");
    b.extend_from_slice(&10u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    let (area_off, height_off) = (44u32, 52u32);
    let (liq_off, liq_size) = if liquid.is_some() {
        (68u32, 16u32)
    } else {
        (0u32, 0u32)
    };
    for v in [area_off, 8, height_off, 16, liq_off, liq_size, 0, 0] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(b"AREA");
    b.extend_from_slice(&0x0001u16.to_le_bytes());
    b.extend_from_slice(&area_id.to_le_bytes());
    b.extend_from_slice(b"MHGT");
    b.extend_from_slice(&0x0001u32.to_le_bytes());
    b.extend_from_slice(&ground_z.to_le_bytes());
    b.extend_from_slice(&ground_z.to_le_bytes());
    if let Some((flags, entry, level)) = liquid {
        b.extend_from_slice(b"MLIQ");
        b.push(0x03);
        b.push(flags);
        b.extend_from_slice(&entry.to_le_bytes());
        b.extend_from_slice(&[0u8; 4]);
        b.extend_from_slice(&level.to_le_bytes());
    }
    b
}

fn wmo_entry(
    id: u32,
    wmo_id: u16,
    name_set_id: u8,
    group_id: i32,
    area_table_id: u16,
    flags: u8,
) -> WmoAreaTableEntry {
    WmoAreaTableEntry {
        id,
        area_name: format!("WmoArea_{id}"),
        wmo_id,
        name_set_id,
        wmo_group_id: group_id,
        sound_provider_pref: 0,
        sound_provider_pref_underwater: 0,
        ambience_id: 0,
        uw_ambience: 0,
        zone_music: 0,
        uw_zone_music: 0,
        intro_sound: 0,
        uw_intro_sound: 0,
        area_table_id,
        flags,
    }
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

fn build_spell_stores() -> (
    Arc<SpellStore>,
    Arc<SpellMiscStore>,
    Arc<SpellDurationStore>,
) {
    let misc = |id: u32, spell_id: i32, attr0: u32| {
        let mut attributes = [0i32; 15];
        attributes[0] = attr0 as i32;
        SpellMiscEntry {
            id,
            attributes,
            difficulty_id: 0,
            casting_time_index: 0,
            duration_index: 1,
            range_index: 0,
            school_mask: 1,
            speed: 0.0,
            launch_delay: 0.0,
            min_duration: 0.0,
            spell_icon_file_data_id: 0,
            active_icon_file_data_id: 0,
            content_tuning_id: 0,
            show_future_spell_player_condition_id: 0,
            spell_id: spell_id as u32,
        }
    };
    let eff = |id: u32, spell_id: i32| SpellEffectDb2Entry {
        id,
        difficulty_id: 0,
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura: aura_types::SPELL_AURA_DUMMY as i16,
        effect_aura_period: 0,
        effect_base_points: 0,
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
        effect_misc_value: [0; 2],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
        spell_id: spell_id as u32,
    };
    let all_ids = [SPELL_OUTDOOR_MOUNT, SPELL_INDOOR_ONLY_BUFF];
    let misc_entries = vec![
        misc(1, SPELL_OUTDOOR_MOUNT, SPELL_ATTR0_ONLY_OUTDOORS),
        misc(2, SPELL_INDOOR_ONLY_BUFF, SPELL_ATTR0_ONLY_INDOORS),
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
            SpellEffectDb2Store::from_entries([
                eff(1, SPELL_OUTDOOR_MOUNT),
                eff(2, SPELL_INDOOR_ONLY_BUFF),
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
    let dur = Arc::new(SpellDurationStore::from_entries([SpellDurationEntry {
        id: 1,
        duration: 60_000,
        duration_per_level: 0,
        max_duration: 60_000,
    }]));
    (
        spell,
        Arc::new(SpellMiscStore::from_entries(misc_entries)),
        dur,
    )
}

fn build_session(
    map_id: u16,
    pos: Position,
    live_terrain: Arc<LiveTerrainHeights>,
    area_table: AreaTableStore,
    liquid_store: LiquidTypeStore,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
) {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_world_map(u32::from(map_id), 0);
    let registry = Arc::new(PlayerRegistry::new());
    let guid = ObjectGuid::create_player(1, 217_001);
    let mut player = Player::new(Some(217_001), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name("WmoTester");
        u.world_mut().set_map(u32::from(map_id), 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_max_health(10_000);
        u.set_health(10_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(u32::from(map_id), 0), pos)
            .unwrap();
        h
    };
    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, rx_realm) = flume::bounded(256);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        217_001,
        "WmoTester".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_player_registry(Arc::clone(&registry));
    session.set_live_terrain_like_cpp(live_terrain);
    session.set_vmap_indoor_check_like_cpp(true);
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: u32::from(map_id),
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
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
        cat.area_table_store = Some(Arc::new(area_table));
    }
    wow_world::install_liquid_type_store_like_cpp(&mut session, Some(Arc::new(liquid_store)));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);
    let _ = SessionHubHostLikeCpp::core(&session).with_owned_player_mut_like_cpp(|p| {
        p.unit_mut()
            .subsystems_mut()
            .auras
            .set_persisted_player_aura_authority_complete_like_cpp(true);
    });
    SessionHubHostLikeCpp::hub_mut(&mut session).set_player_moved_unit_guid_like_cpp(guid);
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "WmoTester",
                217_001,
                0,
                0,
                1,
                1,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: tx_inst,
            realm_send_tx: tx_realm,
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
    (session, rx_inst, rx_realm, guid)
}

fn apply_aura(session: &mut WorldSession, spell_id: i32, caster_guid: ObjectGuid) {
    let mut spell_state = wow_world_spell::SessionSpellState::new_like_cpp();
    let mut inv = wow_world_inventory::InventoryState::new_like_cpp();
    let loot = wow_world_loot::LootState::new_like_cpp();
    let quests = wow_world_quest::SessionQuestState::new();
    let hub = SessionHubHostLikeCpp::hub_mut(session);
    let mut cx =
        player_aura_application_cx_like_cpp(hub, &mut spell_state, &mut inv, &loot, &quests, false);
    cx.apply_aura_with_effect_mask_like_cpp(spell_id, caster_guid, 60_000, 0x01, 1)
        .expect("apply aura");
}

async fn send_move_heartbeat(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    guid: ObjectGuid,
    pos: Position,
    time: u32,
) {
    let mut info = MovementInfo::default();
    info.guid = guid;
    info.position = pos;
    info.time = time;
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint16(ClientOpcodes::MoveHeartbeat as u16);
    info.write(&mut pkt);
    pkt.reset_read();
    let _ = pkt.read_uint16();
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::MoveHeartbeat)
        .unwrap();
    (entry.handler)(session, catalogs, pkt).await;
}

#[tokio::test]
async fn wmo_indoor_detection_resolves_subarea_and_dismounts_only_outdoors_aura_like_cpp() {
    let dir = TempDir::new("indoor");
    let wmo_int = VMapPosition {
        x: 10.0,
        y: 20.0,
        z: 0.0,
    }
    .to_internal_rep_like_cpp();
    let center = Vec3::new(wmo_int.x, wmo_int.y, 0.0);
    let vmo = build_synthetic_wmo_vmo(
        500,
        &[
            SyntheticGroupSpec {
                low: Vec3::new(-5.0, -5.0, 10.0),
                high: Vec3::new(5.0, 5.0, 20.0),
                floor_z: 10.0,
                mogp_flags: 0x2000,
                group_wmo_id: 12,
                liquid: None,
            },
            SyntheticGroupSpec {
                low: Vec3::new(6.0, -5.0, 10.0),
                high: Vec3::new(16.0, 5.0, 20.0),
                floor_z: 10.0,
                mogp_flags: 0x2000,
                group_wmo_id: 13,
                liquid: None,
            },
            SyntheticGroupSpec {
                low: Vec3::new(-16.0, -5.0, 10.0),
                high: Vec3::new(-6.0, 5.0, 20.0),
                floor_z: 10.0,
                mogp_flags: 0x2000,
                group_wmo_id: 14,
                liquid: None,
            },
        ],
    );
    let spawns = [SpawnSpec {
        flags: MOD_HAS_BOUND,
        adt_id: 3,
        spawn_id: 901,
        pos: center,
        scale: 1.0,
        bound_low: Vec3::new(center.x - 16.0, center.y - 5.0, 10.0),
        bound_high: Vec3::new(center.x + 16.0, center.y + 5.0, 20.0),
        model_name: "stormwind_hall",
    }];
    fs::write(dir.0.join("vmaps/stormwind_hall.vmo"), vmo).unwrap();
    fs::write(dir.0.join("vmaps/0000.vmtree"), build_vmtree(&spawns)).unwrap();
    fs::write(dir.0.join("vmaps/0000_31_31.vmtile"), build_vmtile(&spawns)).unwrap();
    fs::write(dir.0.join("maps/0000_31_31.map"), build_map(12, 0.0, None)).unwrap();

    let wmo_lookup = Arc::new(WmoAreaTableLookupLikeCpp::from_entries([
        wmo_entry(1, 500, 3, 12, 5148, 2),
        wmo_entry(2, 500, 3, 13, 5149, 4),
        wmo_entry(3, 500, 3, -1, 1519, 2),
    ]));
    let area_table = AreaTableStore::from_entries([
        AreaTableEntry {
            id: 12,
            continent_id: 0,
            parent_area_id: 0,
            area_bit: -1,
            exploration_level: 1,
            mount_flags: 0,
            flags: 0,
        },
        AreaTableEntry {
            id: 1519,
            continent_id: 0,
            parent_area_id: 0,
            area_bit: -1,
            exploration_level: 1,
            mount_flags: 0,
            flags: 0,
        },
        AreaTableEntry {
            id: 5148,
            continent_id: 0,
            parent_area_id: 1519,
            area_bit: -1,
            exploration_level: 1,
            mount_flags: 0,
            flags: AREA_FLAG_IS_SUBZONE_LIKE_CPP,
        },
        AreaTableEntry {
            id: 5149,
            continent_id: 0,
            parent_area_id: 1519,
            area_bit: -1,
            exploration_level: 1,
            mount_flags: 0,
            flags: AREA_FLAG_IS_SUBZONE_LIKE_CPP,
        },
        AreaTableEntry {
            id: 9001,
            continent_id: 0,
            parent_area_id: 0,
            area_bit: -1,
            exploration_level: 1,
            mount_flags: 0,
            flags: AREA_FLAG_FORCE_INDOORS_LIKE_CPP,
        },
        AreaTableEntry {
            id: 9002,
            continent_id: 0,
            parent_area_id: 0,
            area_bit: -1,
            exploration_level: 1,
            mount_flags: 0,
            flags: AREA_FLAG_FORCE_INDOORS_LIKE_CPP | AREA_FLAG_FORCE_OUTDOORS_LIKE_CPP,
        },
    ]);
    let terrain = Arc::new(
        LiveTerrainHeights::new_with_static_vmap_config_like_cpp(&dir.0, true, true, None)
            .with_wmo_area_table_like_cpp(wmo_lookup),
    );
    let (mut session, rx_inst, _rx_realm, guid) = build_session(
        0,
        Position::new(40.0, 20.0, 0.5, 0.0),
        Arc::clone(&terrain),
        area_table.clone(),
        LiquidTypeStore::from_entries([]),
    );

    // 1. Login/worldport post-add terrain resolution stamps `is_outdoors` and WMO sub-area.
    assert!(apply_post_add_zone_from_terrain_like_cpp(
        &mut session,
        0,
        &Position::new(10.0, 20.0, 10.5, 0.0)
    ));
    assert_eq!(
        session
            .hub_ref()
            .player_world_local_state_like_cpp()
            .and_then(|s| s.is_outdoors_like_cpp()),
        Some(false)
    );
    assert_eq!(
        session.hub_ref().player_zone_area_like_cpp(),
        Some((1519, 5148))
    );

    // 2. Move outdoors -> indoor-only aura stripped, mount stays.
    apply_aura(&mut session, SPELL_OUTDOOR_MOUNT, guid);
    apply_aura(&mut session, SPELL_INDOOR_ONLY_BUFF, guid);
    while rx_inst.try_recv().is_ok() {}
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    send_move_heartbeat(
        &mut session,
        &catalogs,
        guid,
        Position::new(40.0, 20.0, 0.5, 0.0),
        1_000,
    )
    .await;
    assert_eq!(
        session
            .hub_ref()
            .player_world_local_state_like_cpp()
            .and_then(|s| s.is_outdoors_like_cpp()),
        Some(true)
    );
    assert_eq!(
        session.hub_ref().player_zone_area_like_cpp(),
        Some((12, 12))
    );
    assert!(
        session
            .hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .unwrap()
            .values()
            .any(|a| a.spell_id == SPELL_OUTDOOR_MOUNT)
    );
    assert!(
        !session
            .hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .unwrap()
            .values()
            .any(|a| a.spell_id == SPELL_INDOOR_ONLY_BUFF)
    );
    while rx_inst.try_recv().is_ok() {}

    // 3. Walk inside indoor WMO group 12 -> `is_outdoors == false`, mount dismounted & SMSG_AURA_UPDATE emitted.
    send_move_heartbeat(
        &mut session,
        &catalogs,
        guid,
        Position::new(10.0, 20.0, 10.5, 0.0),
        2_000,
    )
    .await;
    assert_eq!(
        session
            .hub_ref()
            .player_world_local_state_like_cpp()
            .and_then(|s| s.is_outdoors_like_cpp()),
        Some(false)
    );
    assert_eq!(
        session.hub_ref().player_zone_area_like_cpp(),
        Some((1519, 5148))
    );
    assert!(
        !session
            .hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .unwrap()
            .values()
            .any(|a| a.spell_id == SPELL_OUTDOOR_MOUNT)
    );
    assert!(std::iter::from_fn(|| rx_inst.try_recv().ok()).any(|raw| {
        WorldPacket::from_bytes(&raw).server_opcode() == Some(ServerOpcodes::AuraUpdate)
    }));

    // 4. Re-mount and step onto group 13 (`flags = 4` ForceOutdoors) -> stays outdoors & mounted.
    apply_aura(&mut session, SPELL_OUTDOOR_MOUNT, guid);
    send_move_heartbeat(
        &mut session,
        &catalogs,
        guid,
        Position::new(0.0, 20.0, 10.5, 0.0),
        3_000,
    )
    .await;
    assert_eq!(
        session
            .hub_ref()
            .player_world_local_state_like_cpp()
            .and_then(|s| s.is_outdoors_like_cpp()),
        Some(true)
    );
    assert_eq!(
        session.hub_ref().player_zone_area_like_cpp(),
        Some((1519, 5149))
    );
    assert!(
        session
            .hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .unwrap()
            .values()
            .any(|a| a.spell_id == SPELL_OUTDOOR_MOUNT)
    );

    // 5. Group 14 resolves via `WmoGroupID = -1` root fallback.
    let fb = terrain.full_terrain_status_like_cpp(
        0,
        20.0,
        20.0,
        10.5,
        0x1F,
        2.031_28,
        Some(&area_table),
        None,
        |_| 0,
    );
    assert_eq!((fb.zone_id, fb.area_id, fb.outdoors), (1519, 1519, false));

    // 6. Non-WMO `AreaFlags::ForceIndoors` & `ForceOutdoors` precedence.
    fs::write(
        dir.0.join("maps/0000_31_30.map"),
        build_map(9001, 0.0, None),
    )
    .unwrap();
    assert!(
        !terrain
            .full_terrain_status_like_cpp(
                0,
                10.0,
                600.0,
                1.0,
                0x1F,
                2.031_28,
                Some(&area_table),
                None,
                |_| 0
            )
            .outdoors
    );
    fs::write(
        dir.0.join("maps/0000_30_30.map"),
        build_map(9002, 0.0, None),
    )
    .unwrap();
    assert!(
        terrain
            .full_terrain_status_like_cpp(
                0,
                600.0,
                600.0,
                1.0,
                0x1F,
                2.031_28,
                Some(&area_table),
                None,
                |_| 0
            )
            .outdoors
    );
}

#[tokio::test]
async fn wmo_liquid_bilinear_height_mirror_timers_and_interior_grid_suppression_like_cpp() {
    let dir = TempDir::new("liquid");
    let wmo_int = VMapPosition {
        x: 10.0,
        y: 20.0,
        z: 0.0,
    }
    .to_internal_rep_like_cpp();
    let center = Vec3::new(wmo_int.x, wmo_int.y, 0.0);
    let step = LIQUID_TILE_SIZE;
    let water_grid = SyntheticLiquidGrid {
        tiles_x: 2,
        tiles_y: 2,
        corner: Vec3::new(0.0, 0.0, 14.0),
        liquid_type: 1,
        heights: vec![14.0, 16.0, 16.0, 18.0, 22.0, 22.0, 18.0, 22.0, 22.0],
        flags: Some(vec![0x00, 0x0F, 0x00, 0x00]),
    };
    let vmo = build_synthetic_wmo_vmo(
        600,
        &[
            SyntheticGroupSpec {
                low: Vec3::new(0.0, 0.0, 10.0),
                high: Vec3::new(step * 2.0, step * 2.0, 25.0),
                floor_z: 10.0,
                mogp_flags: 0x2000,
                group_wmo_id: 1,
                liquid: Some(water_grid),
            },
            SyntheticGroupSpec {
                low: Vec3::new(-10.0, 0.0, 10.0),
                high: Vec3::new(-1.0, 10.0, 25.0),
                floor_z: 10.0,
                mogp_flags: 0x2000,
                group_wmo_id: 2,
                liquid: None,
            },
            SyntheticGroupSpec {
                low: Vec3::new(-22.0, 0.0, 10.0),
                high: Vec3::new(-12.0, 10.0, 25.0),
                floor_z: 10.0,
                mogp_flags: 0x0008,
                group_wmo_id: 3,
                liquid: None,
            },
            SyntheticGroupSpec {
                low: Vec3::new(0.0, -12.0, 10.0),
                high: Vec3::new(10.0, -2.0, 25.0),
                floor_z: 10.0,
                mogp_flags: 0x2000,
                group_wmo_id: 4,
                liquid: Some(SyntheticLiquidGrid {
                    tiles_x: 0,
                    tiles_y: 0,
                    corner: Vec3::new(0.0, -12.0, 14.0),
                    liquid_type: 3,
                    heights: vec![14.0],
                    flags: None,
                }),
            },
        ],
    );
    let spawns = [SpawnSpec {
        flags: MOD_HAS_BOUND,
        adt_id: 0,
        spawn_id: 902,
        pos: center,
        scale: 1.0,
        bound_low: Vec3::new(center.x - 22.0, center.y - 12.0, 10.0),
        bound_high: Vec3::new(center.x + step * 2.0, center.y + step * 2.0, 25.0),
        model_name: "canal_wmo",
    }];
    fs::write(dir.0.join("vmaps/canal_wmo.vmo"), vmo).unwrap();
    fs::write(dir.0.join("vmaps/0000.vmtree"), build_vmtree(&spawns)).unwrap();
    fs::write(dir.0.join("vmaps/0000_31_31.vmtile"), build_vmtile(&spawns)).unwrap();
    fs::write(
        dir.0.join("maps/0000_31_31.map"),
        build_map(
            1519,
            0.0,
            Some((LIQUID_HEADER_TYPE_OCEAN_LIKE_CPP, 2, 18.0)),
        ),
    )
    .unwrap();

    let liquid_store = LiquidTypeStore::from_entries([
        liquid_entry(1, 0, 0),
        liquid_entry(2, 1, 0),
        liquid_entry(3, 2, 0),
    ]);
    let terrain = Arc::new(LiveTerrainHeights::new_with_static_vmap_config_like_cpp(
        &dir.0, true, true, None,
    ));

    // Bilinear (a) `dx=0.75 > dy=0.25` => 17.0; (b) `dx=0.25 <= dy=0.75` => 18.0; disabled tile `0x0F` => NO_WATER.
    let (wx_a, wy_a) = (10.0 - 0.75 * step, 20.0 - 0.25 * step);
    let sa = terrain.full_terrain_status_like_cpp(
        0,
        wx_a,
        wy_a,
        11.0,
        0x1F,
        2.031_28,
        None,
        Some(&liquid_store),
        |_| 0,
    );
    assert_eq!(sa.liquid_status, Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP);
    assert!((sa.liquid_data.unwrap().level - 17.0).abs() < 1e-3);
    let sb = terrain.full_terrain_status_like_cpp(
        0,
        10.0 - 0.25 * step,
        20.0 - 0.75 * step,
        11.0,
        0x1F,
        2.031_28,
        None,
        Some(&liquid_store),
        |_| 0,
    );
    assert!((sb.liquid_data.unwrap().level - 18.0).abs() < 1e-3);
    assert_eq!(
        terrain
            .full_terrain_status_like_cpp(
                0,
                10.0 - 1.5 * step,
                20.0 - 0.5 * step,
                11.0,
                0x1F,
                2.031_28,
                None,
                Some(&liquid_store),
                |_| 0
            )
            .liquid_status,
        Z_LIQUID_STATUS_NO_WATER_LIKE_CPP
    );

    // Dry interior WMO suppresses `.map` Ocean; dry exterior WMO allows `.map` Ocean.
    assert_eq!(
        terrain
            .full_terrain_status_like_cpp(
                0,
                15.0,
                15.0,
                11.0,
                0x1F,
                2.031_28,
                None,
                Some(&liquid_store),
                |_| 0
            )
            .liquid_status,
        Z_LIQUID_STATUS_NO_WATER_LIKE_CPP
    );
    let ext = terrain.full_terrain_status_like_cpp(
        0,
        25.0,
        15.0,
        11.0,
        0x1F,
        2.031_28,
        None,
        Some(&liquid_store),
        |_| 0,
    );
    assert_eq!(
        (ext.liquid_status, ext.liquid_data.unwrap().entry),
        (Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP, 2)
    );

    // Live session breath mirror timer in WMO water & fire damage in WMO magma.
    let (mut session, _rx_inst, rx_realm, _guid) = build_session(
        0,
        Position::new(wx_a, wy_a, 11.0, 0.0),
        Arc::clone(&terrain),
        AreaTableStore::from_entries([]),
        liquid_store,
    );
    let (spawns_cat, graveyards, item_gen) = (
        CreatureSpawnCatalogsLikeCpp::default(),
        GraveyardStore::default(),
        ObjectGuidGenerator::new(HighGuid::Item, 1),
    );
    process_player_full_terrain_status_like_cpp(
        &mut session,
        0,
        Position::new(wx_a, wy_a, 11.0, 0.0),
        &spawns_cat,
        &item_gen,
    )
    .await;
    assert_ne!(
        session
            .core()
            .with_owned_player_like_cpp(|p| p.gameplay_state().mirror_timers.flags)
            .unwrap()
            & UNDERWATER_INWATER_LIKE_CPP,
        0
    );
    tick_player_drowning_and_hazards_like_cpp(
        &mut session,
        1_000,
        CorpseLifecycleCatalogsLikeCpp {
            item_guid_generator: &item_gen,
            creature_spawns: &spawns_cat,
            graveyards: &graveyards,
        },
    )
    .await;
    assert!(
        std::iter::from_fn(|| rx_realm.try_recv().ok())
            .any(|raw| WorldPacket::from_bytes(&raw).server_opcode()
                == Some(ServerOpcodes::StartMirrorTimer))
    );
    tick_player_drowning_and_hazards_like_cpp(
        &mut session,
        1_000,
        CorpseLifecycleCatalogsLikeCpp {
            item_guid_generator: &item_gen,
            creature_spawns: &spawns_cat,
            graveyards: &graveyards,
        },
    )
    .await;
    let breath = session
        .core()
        .with_owned_player_like_cpp(|p| {
            p.gameplay_state().mirror_timers.timers[MIRROR_TIMER_BREATH_LIKE_CPP]
        })
        .unwrap();
    assert!(breath > 0 && breath < 180_000);

    process_player_full_terrain_status_like_cpp(
        &mut session,
        0,
        Position::new(5.0, 25.0, 11.0, 0.0),
        &spawns_cat,
        &item_gen,
    )
    .await;
    assert_ne!(
        session
            .core()
            .with_owned_player_like_cpp(|p| p.gameplay_state().mirror_timers.flags)
            .unwrap()
            & UNDERWATER_INLAVA_LIKE_CPP,
        0
    );
    let hp_before = session
        .core()
        .with_owned_player_like_cpp(|p| p.unit().data().health)
        .unwrap();
    tick_player_drowning_and_hazards_like_cpp(
        &mut session,
        1_000,
        CorpseLifecycleCatalogsLikeCpp {
            item_guid_generator: &item_gen,
            creature_spawns: &spawns_cat,
            graveyards: &graveyards,
        },
    )
    .await;
    tick_player_drowning_and_hazards_like_cpp(
        &mut session,
        1_500,
        CorpseLifecycleCatalogsLikeCpp {
            item_guid_generator: &item_gen,
            creature_spawns: &spawns_cat,
            graveyards: &graveyards,
        },
    )
    .await;
    let hp_after = session
        .core()
        .with_owned_player_like_cpp(|p| p.unit().data().health)
        .unwrap();
    assert!(
        hp_after < hp_before,
        "WMO interior magma must deal fire damage"
    );
}

#[test]
fn vmap_m2_skip_disable_flags_outland_remap_and_stacked_floors_like_cpp() {
    let dir = TempDir::new("edge");
    let wmo_int = VMapPosition {
        x: 10.0,
        y: 20.0,
        z: 0.0,
    }
    .to_internal_rep_like_cpp();
    let center = Vec3::new(wmo_int.x, wmo_int.y, 0.0);
    let stacked_vmo = build_synthetic_wmo_vmo(
        700,
        &[
            SyntheticGroupSpec {
                low: Vec3::new(-5.0, -5.0, 10.0),
                high: Vec3::new(5.0, 5.0, 19.0),
                floor_z: 10.0,
                mogp_flags: 0x2000,
                group_wmo_id: 1,
                liquid: Some(SyntheticLiquidGrid {
                    tiles_x: 0,
                    tiles_y: 0,
                    corner: Vec3::new(-5.0, -5.0, 15.0),
                    liquid_type: 2,
                    heights: vec![15.0],
                    flags: None,
                }),
            },
            SyntheticGroupSpec {
                low: Vec3::new(-5.0, -5.0, 20.0),
                high: Vec3::new(5.0, 5.0, 30.0),
                floor_z: 20.0,
                mogp_flags: 0x0008,
                group_wmo_id: 2,
                liquid: Some(SyntheticLiquidGrid {
                    tiles_x: 0,
                    tiles_y: 0,
                    corner: Vec3::new(-5.0, -5.0, 25.0),
                    liquid_type: 1,
                    heights: vec![25.0],
                    flags: None,
                }),
            },
        ],
    );
    let m2_vmo = build_synthetic_wmo_vmo(
        701,
        &[SyntheticGroupSpec {
            low: Vec3::new(-4.0, -4.0, 10.0),
            high: Vec3::new(4.0, 4.0, 20.0),
            floor_z: 10.0,
            mogp_flags: 0x2000,
            group_wmo_id: 99,
            liquid: None,
        }],
    );
    let spawns = [
        SpawnSpec {
            flags: MOD_HAS_BOUND,
            adt_id: 1,
            spawn_id: 910,
            pos: center,
            scale: 1.0,
            bound_low: Vec3::new(center.x - 5.0, center.y - 5.0, 10.0),
            bound_high: Vec3::new(center.x + 5.0, center.y + 5.0, 30.0),
            model_name: "stacked_tower",
        },
        SpawnSpec {
            flags: MOD_HAS_BOUND | MOD_M2,
            adt_id: 1,
            spawn_id: 911,
            pos: Vec3::new(center.x + 20.0, center.y, 0.0),
            scale: 1.0,
            bound_low: Vec3::new(center.x + 16.0, center.y - 4.0, 10.0),
            bound_high: Vec3::new(center.x + 24.0, center.y + 4.0, 20.0),
            model_name: "doodad_m2",
        },
    ];
    fs::write(dir.0.join("vmaps/stacked_tower.vmo"), stacked_vmo).unwrap();
    fs::write(dir.0.join("vmaps/doodad_m2.vmo"), m2_vmo).unwrap();
    fs::write(dir.0.join("vmaps/0530.vmtree"), build_vmtree(&spawns)).unwrap();
    fs::write(dir.0.join("vmaps/0530_31_31.vmtile"), build_vmtile(&spawns)).unwrap();

    let wmo_lookup = Arc::new(WmoAreaTableLookupLikeCpp::from_entries([
        wmo_entry(10, 700, 1, 1, 3520, 0),
        wmo_entry(11, 700, 1, 2, 3521, 0),
    ]));
    let area_table = AreaTableStore::from_entries([
        AreaTableEntry {
            id: 3520,
            continent_id: 530,
            parent_area_id: 0,
            area_bit: -1,
            exploration_level: 70,
            mount_flags: 0,
            flags: 0,
        },
        AreaTableEntry {
            id: 3521,
            continent_id: 530,
            parent_area_id: 3520,
            area_bit: -1,
            exploration_level: 70,
            mount_flags: 0,
            flags: AREA_FLAG_IS_SUBZONE_LIKE_CPP,
        },
    ])
    .with_liquid_type_ids_like_cpp([(3520, [41, 0, 0, 0])]);
    let liquid_store = LiquidTypeStore::from_entries([
        liquid_entry(1, 0, 0),
        liquid_entry(2, 1, 0),
        liquid_entry(15, 2, 0),
        liquid_entry(41, 0, 0),
    ]);

    let terrain =
        LiveTerrainHeights::new_with_static_vmap_config_like_cpp(&dir.0, true, true, None)
            .with_wmo_area_table_like_cpp(Arc::clone(&wmo_lookup));
    let f1 = terrain.full_terrain_status_like_cpp(
        530,
        10.0,
        20.0,
        12.0,
        LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP | LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP,
        2.031_28,
        Some(&area_table),
        Some(&liquid_store),
        |_| 0,
    );
    assert!((f1.floor_z - 10.0).abs() < 1e-3 && f1.area_id == 3520 && !f1.outdoors);
    assert_eq!(
        (
            f1.liquid_data.unwrap().entry,
            f1.liquid_data.unwrap().type_flags
        ),
        (15, LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP)
    );

    let f2 = terrain.full_terrain_status_like_cpp(
        530,
        10.0,
        20.0,
        21.0,
        LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP,
        2.031_28,
        Some(&area_table),
        Some(&liquid_store),
        |_| 0,
    );
    assert!(
        (f2.floor_z - 20.0).abs() < 1e-3
            && (f2.zone_id, f2.area_id, f2.outdoors) == (3520, 3521, true)
    );
    assert_eq!(
        (
            f2.liquid_data.unwrap().entry,
            f2.liquid_data.unwrap().type_flags
        ),
        (41, LIQUID_HEADER_TYPE_WATER_LIKE_CPP)
    );

    // `MOD_M2` ignored.
    let m2_probe = terrain.full_terrain_status_like_cpp(
        530,
        -10.0,
        20.0,
        12.0,
        0x1F,
        2.031_28,
        Some(&area_table),
        Some(&liquid_store),
        |_| 3483,
    );
    assert!(m2_probe.wmo_area_info.is_none() && m2_probe.area_id == 3483);

    // `VMAP_DISABLE_LIQUIDSTATUS` keeps area, suppresses liquid.
    let no_liq = LiveTerrainHeights::new_with_static_vmap_line_of_sight(
        &dir.0,
        Arc::new(
            StaticVMapManager::new(dir.0.join("vmaps"), true, true)
                .with_disable_checker(|m, f| m == 530 && (f & VMAP_DISABLE_LIQUIDSTATUS) != 0),
        ),
    )
    .with_wmo_area_table_like_cpp(Arc::clone(&wmo_lookup));
    let s_nl = no_liq.full_terrain_status_like_cpp(
        530,
        10.0,
        20.0,
        12.0,
        0x1F,
        2.031_28,
        Some(&area_table),
        Some(&liquid_store),
        |_| 0,
    );
    assert_eq!(
        (s_nl.area_id, s_nl.liquid_status),
        (3520, Z_LIQUID_STATUS_NO_WATER_LIKE_CPP)
    );

    // `VMAP_DISABLE_AREAFLAG` suppresses area, keeps liquid.
    let no_area = LiveTerrainHeights::new_with_static_vmap_line_of_sight(
        &dir.0,
        Arc::new(
            StaticVMapManager::new(dir.0.join("vmaps"), true, true)
                .with_disable_checker(|m, f| m == 530 && (f & VMAP_DISABLE_AREAFLAG) != 0),
        ),
    )
    .with_wmo_area_table_like_cpp(wmo_lookup);
    let s_na = no_area.full_terrain_status_like_cpp(
        530,
        10.0,
        20.0,
        12.0,
        0x1F,
        2.031_28,
        Some(&area_table),
        Some(&liquid_store),
        |_| 3483,
    );
    assert!(
        s_na.wmo_area_info.is_none()
            && s_na.area_id == 3483
            && s_na.liquid_data.unwrap().entry == 15
    );
}
