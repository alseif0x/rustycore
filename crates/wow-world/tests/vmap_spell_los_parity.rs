// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production-linked integration tests for `#30` compiled WITHOUT `cfg(test)`
//! or `test-fixtures`:
//! - End-to-end `CMSG_CAST_SPELL` -> `Spell::CheckCast` LOS prerequisite backed
//!   by the real binary `VMAP_4.B` static mesh parser (`StaticVMapManager`) wired
//!   through `LiveTerrainHeights::new_with_static_vmap_config_like_cpp`.
//! - Verifies `SpellCastResult::LineOfSight` rejection behind a binary `.vmo`
//!   wall, bypass via `SPELL_ATTR2_IGNORE_LINE_OF_SIGHT`, clear cast around/over
//!   the wall, `DisableMgr` `DISABLE_TYPE_VMAP` (`VMAP_DISABLE_LOS`) override,
//!   and VMap roof height integration in `LiveTerrainHeights::static_height_like_cpp`.
//! - When extracted 3.4.3 VMap data is present on the host, verifies real
//!   Northshire Abbey walls block spell casts while the open courtyard allows them.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes, SpellCastResult};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::attributes::SPELL_ATTR2_IGNORE_LINE_OF_SIGHT;
use wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE;
use wow_data::spell::{SpellEffectInfo, SpellInfo};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    DISABLE_TYPE_VMAP, DifficultyStore, DisableDbRowLikeCpp, DisableMgrLikeCpp,
    DisableMgrRefsLikeCpp, EffectiveCoreSpellDb2StoresLikeCpp, MapEntry, MapStore,
    SpellXSpellVisualStore,
};
use wow_entities::{Creature, MapObjectRecord, Player, PlayerSpellRuntimeState};
use wow_map::vmap::Vec3;
use wow_map::{
    MOD_HAS_BOUND, MapManager, VMAP_DISABLE_LOS, VMAP_INVALID_HEIGHT_VALUE, VMAP_MAGIC,
    VMapPosition,
};
use wow_packet::WorldPacket;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world::terrain::LiveTerrainHeights;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};

const MAP_ID: u32 = 0;
const SPELL_BOLT: i32 = 82001;
const SPELL_BOLT_IGNORE_LOS: i32 = 82002;

struct TempDataDir(PathBuf);

impl TempDataDir {
    fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rustycore-vmap-spell-los-test-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("vmaps")).expect("create temp vmaps dir");
        Self(dir)
    }
}

impl Drop for TempDataDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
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
    let tree = [3u32 << 30, objects.len() as u32, 0u32];
    buf.extend_from_slice(&(tree.len() as u32).to_le_bytes());
    for word in tree {
        buf.extend_from_slice(&word.to_le_bytes());
    }
    buf.extend_from_slice(&(objects.len() as u32).to_le_bytes());
    for &obj in objects {
        buf.extend_from_slice(&obj.to_le_bytes());
    }
}

fn write_synthetic_wall_and_roof_vmaps(data_dir: &TempDataDir) {
    // Wall at world (10, 20, 0) spanning y in [15, 25], z in [0, 10] and roof at z = 10.
    // Raw grid tile for (10, 20): gx = 31, gy = 31 => 0000_31_31.vmtile.
    let center_int = VMapPosition {
        x: 10.0,
        y: 20.0,
        z: 0.0,
    }
    .to_internal_rep_like_cpp();
    let center = Vec3::new(center_int.x, center_int.y, center_int.z);
    let bound_low = Vec3::new(center.x - 5.0, center.y - 5.0, 0.0);
    let bound_high = Vec3::new(center.x + 5.0, center.y + 5.0, 10.0);

    let mut vmo = Vec::new();
    vmo.extend_from_slice(VMAP_MAGIC);
    vmo.extend_from_slice(b"WMOD");
    vmo.extend_from_slice(&8u32.to_le_bytes());
    vmo.extend_from_slice(&1u32.to_le_bytes());
    vmo.extend_from_slice(b"GMOD");
    vmo.extend_from_slice(&1u32.to_le_bytes());
    let local_lo = Vec3::new(-5.0, -5.0, 0.0);
    let local_hi = Vec3::new(5.0, 5.0, 10.0);
    write_vec3(&mut vmo, local_lo);
    write_vec3(&mut vmo, local_hi);
    vmo.extend_from_slice(&0x2000u32.to_le_bytes());
    vmo.extend_from_slice(&1u32.to_le_bytes());
    let verts = [
        Vec3::new(0.0, -5.0, 0.0),
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(0.0, 5.0, 10.0),
        Vec3::new(0.0, -5.0, 10.0),
        Vec3::new(-5.0, -5.0, 10.0),
        Vec3::new(5.0, -5.0, 10.0),
        Vec3::new(5.0, 5.0, 10.0),
        Vec3::new(-5.0, 5.0, 10.0),
    ];
    vmo.extend_from_slice(b"VERT");
    vmo.extend_from_slice(&(4u32 + (verts.len() as u32) * 12).to_le_bytes());
    vmo.extend_from_slice(&(verts.len() as u32).to_le_bytes());
    for v in verts {
        write_vec3(&mut vmo, v);
    }
    let tris = [[0u32, 1, 2], [0, 2, 3], [4, 5, 6], [4, 6, 7]];
    vmo.extend_from_slice(b"TRIM");
    vmo.extend_from_slice(&(4u32 + (tris.len() as u32) * 12).to_le_bytes());
    vmo.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for t in tris {
        for idx in t {
            vmo.extend_from_slice(&idx.to_le_bytes());
        }
    }
    vmo.extend_from_slice(b"MBIH");
    write_single_leaf_bih(&mut vmo, local_lo, local_hi, &[0, 1, 2, 3]);
    vmo.extend_from_slice(b"LIQU");
    vmo.extend_from_slice(&0u32.to_le_bytes());
    vmo.extend_from_slice(b"GBIH");
    write_single_leaf_bih(&mut vmo, local_lo, local_hi, &[0]);

    let mut vmtree = Vec::new();
    vmtree.extend_from_slice(VMAP_MAGIC);
    vmtree.extend_from_slice(b"NODE");
    write_single_leaf_bih(&mut vmtree, bound_low, bound_high, &[0]);
    vmtree.extend_from_slice(b"SIDX");
    vmtree.extend_from_slice(&1u32.to_le_bytes());
    vmtree.extend_from_slice(&500u32.to_le_bytes());

    let model_name = "los_wall";
    let mut vmtile = Vec::new();
    vmtile.extend_from_slice(VMAP_MAGIC);
    vmtile.extend_from_slice(&1u32.to_le_bytes());
    vmtile.push(MOD_HAS_BOUND);
    vmtile.push(0);
    vmtile.extend_from_slice(&500u32.to_le_bytes());
    write_vec3(&mut vmtile, center);
    write_vec3(&mut vmtile, Vec3::ZERO);
    vmtile.extend_from_slice(&1.0_f32.to_le_bytes());
    write_vec3(&mut vmtile, bound_low);
    write_vec3(&mut vmtile, bound_high);
    vmtile.extend_from_slice(&(model_name.len() as u32).to_le_bytes());
    vmtile.extend_from_slice(model_name.as_bytes());

    std::fs::write(data_dir.0.join("vmaps/los_wall.vmo"), vmo).expect("write vmo");
    std::fs::write(data_dir.0.join("vmaps/0000.vmtree"), vmtree).expect("write vmtree");
    std::fs::write(data_dir.0.join("vmaps/0000_31_31.vmtile"), vmtile).expect("write vmtile");
}

fn build_spell_store() -> Arc<wow_data::SpellStore> {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_BOLT as u32, 0u8),
        (SPELL_BOLT_IGNORE_LOS as u32, 0u8),
    ]);
    let mut categories = Vec::new();
    let mut misc = Vec::new();
    let mut effects = Vec::new();

    for (idx, &(spell_id, ignore_los)) in [(SPELL_BOLT, false), (SPELL_BOLT_IGNORE_LOS, true)]
        .iter()
        .enumerate()
    {
        let row_id = (idx + 1) as u32;
        store.insert(
            spell_id,
            SpellInfo {
                spell_id,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 50,
                effect_bonus_coefficient: 0.0,
                aura_type: None,
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: SPELL_EFFECT_SCHOOL_DAMAGE,
                    effect_base_points: 50,
                    ..Default::default()
                }],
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
        let mut attrs = [0i32; 15];
        if ignore_los {
            attrs[2] = SPELL_ATTR2_IGNORE_LINE_OF_SIGHT as i32;
        }
        misc.push(SpellMiscEntry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            attributes: attrs,
            casting_time_index: 0,
            duration_index: 0,
            range_index: 0,
            school_mask: 1,
            ..Default::default()
        });
        effects.push(SpellEffectDb2Entry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            effect_index: 0,
            effect: SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_aura: 0,
            effect_amplitude: 0.0,
            effect_attributes: 0,
            effect_aura_period: 0,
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
            effect_base_points: 50,
            effect_die_sides: 0,
            effect_misc_value: [0; 2],
            effect_radius_index: [0; 2],
            effect_spell_class_mask: [0; 4],
            implicit_target: [6, 0],
        });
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

fn build_cast_spell_packet(
    cast_id: ObjectGuid,
    spell_id: i32,
    unit_target: ObjectGuid,
) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&cast_id);
    pkt.write_int32(0); // misc[0]
    pkt.write_int32(0); // misc[1]
    pkt.write_int32(spell_id);
    pkt.write_uint32(0); // SpellCastVisual.SpellXSpellVisualID
    pkt.write_float(0.0); // pitch
    pkt.write_float(0.0); // speed
    pkt.write_packed_guid(&ObjectGuid::EMPTY); // crafting_npc
    pkt.write_uint32(0); // currencies_count
    pkt.write_uint32(0); // reagents_count
    pkt.write_uint32(0); // removed_mods_count
    // Bit section: SendCastFlags(5), hasMoveUpdate(1), weightCount(2), hasCraftingOrderID(1)
    pkt.write_bits(0, 5);
    pkt.write_bit(false);
    pkt.write_bits(0, 2);
    pkt.write_bit(false);
    pkt.flush_bits();

    // SpellTargetData (TARGET_FLAG_UNIT = 0x02)
    pkt.write_bits(0x02, 28); // flags (28 bits)
    pkt.write_bit(false); // hasSrc
    pkt.write_bit(false); // hasDst
    pkt.write_bit(false); // hasOrientation
    pkt.write_bit(false); // hasMapID
    pkt.write_bits(0, 7); // nameLen
    pkt.flush_bits();
    pkt.write_packed_guid(&unit_target);
    pkt.write_packed_guid(&ObjectGuid::EMPTY); // item

    WorldPacket::from_bytes(&pkt.into_data())
}

fn parse_cast_failed_reason(frames: &[Vec<u8>]) -> Option<i32> {
    frames.iter().find_map(|bytes| {
        if bytes.len() < 2
            || u16::from_le_bytes([bytes[0], bytes[1]]) != ServerOpcodes::CastFailed as u16
        {
            return None;
        }
        let mut pkt = WorldPacket::from_bytes(bytes);
        let _ = pkt.read_uint16().ok()?;
        let _ = pkt.read_packed_guid().ok()?;
        let _ = pkt.read_int32().ok()?;
        let _ = wow_packet::packets::spell::SpellCastVisual::read(&mut pkt).ok()?;
        pkt.read_int32().ok()
    })
}

fn has_opcode(frames: &[Vec<u8>], opcode: ServerOpcodes) -> bool {
    frames
        .iter()
        .any(|f| f.len() >= 2 && u16::from_le_bytes([f[0], f[1]]) == opcode as u16)
}

struct VMapLosFixture {
    session: WorldSession,
    catalogs: SessionHandlerCatalogsLikeCpp,
    manager: Arc<Mutex<MapManager>>,
    send_rx: flume::Receiver<Vec<u8>>,
    player_guid: ObjectGuid,
    creature_guid: ObjectGuid,
    next_cast_seq: i64,
}

impl VMapLosFixture {
    fn new(terrain: Arc<LiveTerrainHeights>, player_pos: Position, creature_pos: Position) -> Self {
        let (_packet_tx, packet_rx) = flume::bounded(16);
        let (send_tx, send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            77,
            "VMapLosTester".into(),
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

        let player_guid = ObjectGuid::create_player(1, 9601);
        let creature_guid =
            ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, MAP_ID as u16, 0, 9602, 9602);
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
            player.unit_mut().world_mut().relocate(player_pos);
            player.unit_mut().world_mut().object_mut().add_to_world();
            player.unit_mut().set_death_state(DeathState::Alive);
            player.unit_mut().set_max_health(1000);
            player.unit_mut().set_health(1000);
            player.unit_mut().set_level(80);
            let mut spell_rt = PlayerSpellRuntimeState::default();
            spell_rt.replace_known_spell_ids_like_cpp(vec![SPELL_BOLT, SPELL_BOLT_IGNORE_LOS]);
            player.replace_spell_runtime_like_cpp(spell_rt);
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
                .unwrap();

            let mut creature = Creature::new(false);
            creature
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(creature_guid);
            creature.unit_mut().world_mut().set_map(MAP_ID, 0).unwrap();
            creature.unit_mut().world_mut().relocate(creature_pos);
            creature.unit_mut().world_mut().object_mut().add_to_world();
            creature.unit_mut().set_death_state(DeathState::Alive);
            creature.unit_mut().set_max_health(1000);
            creature.unit_mut().set_health(1000);
            creature.unit_mut().set_level(80);
            creature.set_ai_identity_runtime(9602, 14, 0, 0);
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
                .unwrap();

            mgr.adopt_active_player_like_cpp(player_guid).unwrap()
        };

        let spell_store = build_spell_store();
        session.set_canonical_map_manager(Arc::clone(&manager));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
            core.current_map_id = MAP_ID as u16;
            core.client_visible_guids_like_cpp.insert(creature_guid);
        }
        session.set_state(SessionState::LoggedIn);
        session.set_spell_store(spell_store);
        session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
            id: MAP_ID,
            instance_type: 0,
            flags1: 0,
            flags2: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
        }])));
        session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));
        session.set_live_terrain_like_cpp(terrain);
        session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
            spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
            ..Default::default()
        });

        Self {
            session,
            catalogs: SessionHandlerCatalogsLikeCpp::default(),
            manager,
            send_rx,
            player_guid,
            creature_guid,
            next_cast_seq: 1,
        }
    }

    fn relocate_creature(&self, pos: Position) {
        let mut mgr = self.manager.lock().unwrap();
        let map = mgr.find_map_mut(MAP_ID, 0).unwrap();
        map.map_mut()
            .get_typed_creature_mut(self.creature_guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(pos);
    }

    fn creature_health(&self) -> u64 {
        let mgr = self.manager.lock().unwrap();
        let map = mgr.find_map(MAP_ID, 0).unwrap();
        map.map()
            .get_typed_creature(self.creature_guid)
            .unwrap()
            .unit()
            .data()
            .health
    }

    async fn cast(&mut self, spell_id: i32) -> Vec<Vec<u8>> {
        while self.send_rx.try_recv().is_ok() {}
        let cast_id = ObjectGuid::create_player(1, 950_000 + self.next_cast_seq);
        self.next_cast_seq += 1;
        let pkt = build_cast_spell_packet(cast_id, spell_id, self.creature_guid);
        let entry = registered_handler_entries_like_cpp()
            .find(|e| e.opcode == ClientOpcodes::CastSpell)
            .expect("CMSG_CAST_SPELL must be registered");
        (entry.handler)(&mut self.session, &self.catalogs, pkt).await;
        self.session
            .process_pending_with_catalogs_like_cpp(&self.catalogs)
            .await;
        std::iter::from_fn(|| self.send_rx.try_recv().ok()).collect()
    }
}

#[tokio::test]
async fn cmsg_cast_spell_enforces_binary_vmap_los_ignore_attr_disable_mgr_and_vmap_height() {
    let data_dir = TempDataDir::new();
    write_synthetic_wall_and_roof_vmaps(&data_dir);

    let terrain = Arc::new(LiveTerrainHeights::new_with_static_vmap_config_like_cpp(
        &data_dir.0,
        true,
        true,
        None,
    ));

    // Verify VMap roof height flows through LiveTerrainHeights::static_height_like_cpp
    let roof_z = terrain.static_height_like_cpp(MAP_ID, 11.0, 20.0, 15.0);
    assert!(
        (roof_z - 10.0).abs() < 1e-3,
        "expected VMap roof height 10.0, got {roof_z}"
    );
    assert_eq!(
        terrain.static_height_like_cpp(MAP_ID, 100.0, 100.0, 15.0),
        VMAP_INVALID_HEIGHT_VALUE
    );

    // Player at (5, 20, 5) facing East toward creature at (15, 20, 5) across the wall at x = 10
    let mut fx = VMapLosFixture::new(
        Arc::clone(&terrain),
        Position::new(5.0, 20.0, 5.0, 0.0),
        Position::new(15.0, 20.0, 5.0, std::f32::consts::PI),
    );

    // 1. Normal spell blocked by binary VMap wall -> SpellCastResult::LineOfSight
    let frames = fx.cast(SPELL_BOLT).await;
    assert_eq!(
        parse_cast_failed_reason(&frames),
        Some(SpellCastResult::LineOfSight as i32),
        "expected LineOfSight rejection behind binary VMap wall"
    );
    assert!(!has_opcode(&frames, ServerOpcodes::SpellGo));
    assert_eq!(fx.creature_health(), 1000);

    // 2. SPELL_ATTR2_IGNORE_LINE_OF_SIGHT bypasses the VMap wall
    let frames = fx.cast(SPELL_BOLT_IGNORE_LOS).await;
    assert!(
        has_opcode(&frames, ServerOpcodes::SpellGo),
        "SPELL_ATTR2_IGNORE_LINE_OF_SIGHT must bypass VMap LOS"
    );
    assert!(fx.creature_health() < 1000);

    // 3. Moving target clear of the wall (y = 35 => ray crosses x = 10 at y = 27.5,
    // outside wall span y in [15, 25]) restores LOS for normal spell
    let hp_before = fx.creature_health();
    fx.relocate_creature(Position::new(15.0, 35.0, 5.0, std::f32::consts::PI));
    // Face toward (15, 35) from (5, 20): orientation = atan2(15, 10)
    {
        let mut mgr = fx.manager.lock().unwrap();
        let map = mgr.find_map_mut(MAP_ID, 0).unwrap();
        map.map_mut()
            .get_typed_player_mut(fx.player_guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(5.0, 20.0, 5.0, 15.0_f32.atan2(10.0)));
    }
    let frames = fx.cast(SPELL_BOLT).await;
    assert!(
        has_opcode(&frames, ServerOpcodes::SpellGo),
        "moving target clear of VMap wall must allow normal spell"
    );
    assert!(fx.creature_health() < hp_before);

    // 4. DisableMgr DISABLE_TYPE_VMAP (VMAP_DISABLE_LOS) bypasses LOS behind the wall
    let (disable_mgr, _) = DisableMgrLikeCpp::from_rows_like_cpp(
        [DisableDbRowLikeCpp {
            source_type: DISABLE_TYPE_VMAP,
            entry: MAP_ID,
            flags: u16::from(VMAP_DISABLE_LOS),
            params_0: String::new(),
            params_1: String::new(),
        }],
        DisableMgrRefsLikeCpp::default(),
    );
    let disabled_terrain = Arc::new(LiveTerrainHeights::new_with_static_vmap_config_like_cpp(
        &data_dir.0,
        true,
        true,
        Some(Arc::new(disable_mgr)),
    ));
    let mut fx_disabled = VMapLosFixture::new(
        disabled_terrain,
        Position::new(5.0, 20.0, 5.0, 0.0),
        Position::new(15.0, 20.0, 5.0, std::f32::consts::PI),
    );
    let frames = fx_disabled.cast(SPELL_BOLT).await;
    assert!(
        has_opcode(&frames, ServerOpcodes::SpellGo),
        "DisableMgr VMAP_DISABLE_LOS must allow spell through wall"
    );
}

#[tokio::test]
async fn real_northshire_abbey_vmap_blocks_spell_cast_through_stone_wall_when_data_present() {
    let real_data = PathBuf::from("/home/server/woltk-server-core/Data");
    if !real_data.join("vmaps/0000.vmtree").exists()
        || !real_data.join("vmaps/0000_32_48.vmtile").exists()
    {
        return;
    }

    let terrain = Arc::new(LiveTerrainHeights::new_with_static_vmap_config_like_cpp(
        &real_data, true, true, None,
    ));

    // Across Northshire Abbey stone wall: player at (-8897, -230, 90) facing +Y (pi/2),
    // creature at (-8897, -145, 90)
    let mut fx_blocked = VMapLosFixture::new(
        Arc::clone(&terrain),
        Position::new(-8897.0, -230.0, 90.0, std::f32::consts::FRAC_PI_2),
        Position::new(-8897.0, -145.0, 90.0, 0.0),
    );
    let frames = fx_blocked.cast(SPELL_BOLT).await;
    assert_eq!(
        parse_cast_failed_reason(&frames),
        Some(SpellCastResult::LineOfSight as i32),
        "Northshire Abbey WMO wall must reject CMSG_CAST_SPELL with LineOfSight"
    );

    // Open courtyard in front of Northshire Abbey: player at (-8949.95, -132.49, 85.0)
    // facing +X (0.0), creature at (-8940.0, -132.49, 85.0)
    let mut fx_clear = VMapLosFixture::new(
        terrain,
        Position::new(-8949.95, -132.49, 85.0, 0.0),
        Position::new(-8940.0, -132.49, 85.0, std::f32::consts::PI),
    );
    let frames = fx_clear.cast(SPELL_BOLT).await;
    assert!(
        has_opcode(&frames, ServerOpcodes::SpellGo),
        "open Northshire courtyard must allow CMSG_CAST_SPELL"
    );
}
