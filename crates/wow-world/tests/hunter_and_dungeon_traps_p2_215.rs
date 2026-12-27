// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.215 integration tests: Live Canonical `GAMEOBJECT_TYPE_TRAP` Hunter
//! & Dungeon Trap Combat Engine (`GameObject::Update`, `GameObject.cpp:1276-1669`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::unit::{UnitDynFlags, UnitFlags};
use wow_constants::{DeathState, PowerType, ServerOpcodes, UnitState};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::{FactionTemplateEntry, FactionTemplateStore};
use wow_data::spell::{aura_types, implicit_targets as tgt, spell_effect_types};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore,
    SpellCastingRequirementsStore, SpellCategoriesStore, SpellClassOptionsEntry,
    SpellClassOptionsStore, SpellCooldownsStore, SpellDurationEntry, SpellDurationStore,
    SpellEffectDb2Entry, SpellEffectDb2Store, SpellEffectInfo, SpellInfo, SpellInterruptsEntry,
    SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
    SpellPowerStore, SpellRadiusEntry, SpellRadiusStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    Creature, GAMEOBJECT_TYPE_DOOR, GAMEOBJECT_TYPE_TRAP, GameObject,
    GameObjectCreateLifecycleRecord, GameObjectTemplateLifecycleRecord, GoState, LootState,
    MAX_GAMEOBJECT_DATA, MapObjectRecord, Player, UNIT_MASK_TOTEM, Unit,
};
use wow_map::MapKey;
use wow_world::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_creature::{
    CreatureTextCatalogsLikeCpp, SmartScriptHolder, SmartScriptStore,
    tick_live_guardians_on_maps_like_cpp, tick_live_traps_on_maps_with_stores_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const FACTION_ALLIANCE: u32 = 1;
const FACTION_HORDE: u32 = 1610;
const FACTION_MONSTER: u32 = 14;

const SPELL_FREEZING_TRAP_EFFECT: i32 = 3_355;
const SPELL_EXPLOSIVE_TRAP_EFFECT: i32 = 13_812;
const SPELL_FROST_TRAP_EFFECT: i32 = 13_810;
const SPELL_SNAKE_TRAP_EFFECT: i32 = 57_879;
const SPELL_DUNGEON_FLAME_TRAP: i32 = 95_215;

const ENTRY_SNAKE_VIPER: u32 = 19_921;
const ENTRY_FREEZING_TRAP_GO: u32 = 187_650;
const ENTRY_EXPLOSIVE_TRAP_GO: u32 = 187_651;
const ENTRY_FROST_TRAP_GO: u32 = 187_652;
const ENTRY_SNAKE_TRAP_GO: u32 = 187_653;
const ENTRY_DUNGEON_TRAP_GO: u32 = 195_215;
const ENTRY_DUNGEON_DOOR_GO: u32 = 195_216;

const AURA_INTERRUPT_FLAG_DAMAGE: i32 = 0x0000_0002;
const AURA_INTERRUPT_FLAG_DIRECT_DAMAGE: i32 = 0x0004_0000;

struct TrapTestStores {
    spell: Arc<SpellStore>,
    duration: Arc<SpellDurationStore>,
    radius: Arc<SpellRadiusStore>,
    class_options: Arc<SpellClassOptionsStore>,
    factions: FactionTemplateStore,
}

fn faction_templates() -> FactionTemplateStore {
    FactionTemplateStore::from_entries([
        FactionTemplateEntry {
            id: FACTION_ALLIANCE,
            faction: 1,
            flags: 0,
            faction_group: 0x03,
            friend_group: 0x02,
            enemy_group: 0x0C,
            enemies: [0; 8],
            friend: [0; 8],
        },
        FactionTemplateEntry {
            id: FACTION_HORDE,
            faction: 2,
            flags: 0,
            faction_group: 0x05,
            friend_group: 0x04,
            enemy_group: 0x0A,
            enemies: [0; 8],
            friend: [0; 8],
        },
        FactionTemplateEntry {
            id: FACTION_MONSTER,
            faction: 14,
            flags: 0,
            faction_group: 0x08,
            friend_group: 0x08,
            enemy_group: 0x07,
            enemies: [0; 8],
            friend: [0; 8],
        },
    ])
}

#[allow(clippy::too_many_arguments)]
fn db2_effect(
    id: u32,
    sid: i32,
    effect_index: i32,
    effect: u32,
    aura: i32,
    bp: i32,
    m1: i32,
    r1: u32,
    t1: u32,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id: sid as u32,
        difficulty_id: 0,
        effect_index,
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
        effect_misc_value: [m1, 0],
        effect_radius_index: [r1, 0],
        effect_spell_class_mask: [0; 4],
        implicit_target: [t1 as i16, 0],
    }
}

fn make_effect(
    idx: u32,
    effect: u32,
    aura: i32,
    bp: i32,
    m1: i32,
    r1: u32,
    t1: u32,
) -> SpellEffectInfo {
    SpellEffectInfo {
        effect_index: idx,
        effect,
        effect_aura: aura,
        effect_base_points: bp,
        effect_mechanic: 0,
        effect_amplitude: 0.0,
        effect_die_sides: 0,
        effect_bonus_coefficient_from_ap: 0.0,
        effect_spell_class_mask: [0; 4],
        effect_misc_value_1: m1,
        effect_misc_value_2: 0,
        effect_trigger_spell: 0,
        effect_radius_index_1: r1,
        position_facing: 0.0,
        chain_targets: 0,
        implicit_target_1: t1,
        implicit_target_2: 0,
        polarity_metadata: None,
    }
}

fn make_spell(
    sid: i32,
    eff: u32,
    aura: Option<i32>,
    bp: i32,
    effects: Vec<SpellEffectInfo>,
) -> SpellInfo {
    SpellInfo {
        spell_id: sid,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: eff,
        effect_base_points: bp,
        effect_bonus_coefficient: 0.0,
        aura_type: aura,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects,
    }
}

fn build_trap_stores() -> TrapTestStores {
    let duration = Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: 1,
            duration: 20_000,
            duration_per_level: 0,
            max_duration: 20_000,
        },
        SpellDurationEntry {
            id: 2,
            duration: 30_000,
            duration_per_level: 0,
            max_duration: 30_000,
        },
        SpellDurationEntry {
            id: 3,
            duration: 15_000,
            duration_per_level: 0,
            max_duration: 15_000,
        },
    ]));
    let radius = Arc::new(SpellRadiusStore::from_entries([SpellRadiusEntry {
        id: 10,
        radius: 10.0,
        radius_per_level: 0.0,
        radius_min: 10.0,
        radius_max: 10.0,
    }]));
    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_FREEZING_TRAP_EFFECT,
            modal_next_spell: 0,
            spell_class_set: 9,
            spell_class_mask: [0x8, 0, 0, 0],
        },
    ]));
    let misc = SpellMiscStore::from_entries([
        SpellMiscEntry {
            id: 1,
            spell_id: SPELL_FREEZING_TRAP_EFFECT as u32,
            duration_index: 1,
            school_mask: 0x10,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 2,
            spell_id: SPELL_EXPLOSIVE_TRAP_EFFECT as u32,
            duration_index: 1,
            school_mask: 0x04,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 3,
            spell_id: SPELL_FROST_TRAP_EFFECT as u32,
            duration_index: 2,
            school_mask: 0x10,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 4,
            spell_id: SPELL_SNAKE_TRAP_EFFECT as u32,
            duration_index: 3,
            school_mask: 0x08,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 5,
            spell_id: SPELL_DUNGEON_FLAME_TRAP as u32,
            duration_index: 0,
            school_mask: 0x04,
            ..Default::default()
        },
    ]);
    let interrupts = SpellInterruptsStore::from_entries([SpellInterruptsEntry {
        id: 1,
        difficulty_id: 0,
        interrupt_flags: 0,
        aura_interrupt_flags: [
            AURA_INTERRUPT_FLAG_DAMAGE | AURA_INTERRUPT_FLAG_DIRECT_DAMAGE,
            0,
        ],
        channel_interrupt_flags: [0, 0],
        spell_id: SPELL_FREEZING_TRAP_EFFECT as u32,
    }]);
    let db2_effects = SpellEffectDb2Store::from_entries([
        db2_effect(
            1,
            SPELL_FREEZING_TRAP_EFFECT,
            0,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_MOD_STUN,
            0,
            0,
            0,
            tgt::TARGET_UNIT_TARGET_ENEMY,
        ),
        db2_effect(
            2,
            SPELL_EXPLOSIVE_TRAP_EFFECT,
            0,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            500,
            0,
            10,
            tgt::TARGET_UNIT_SRC_AREA_ENEMY,
        ),
        db2_effect(
            3,
            SPELL_EXPLOSIVE_TRAP_EFFECT,
            1,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_PERIODIC_DAMAGE,
            90,
            0,
            10,
            tgt::TARGET_UNIT_SRC_AREA_ENEMY,
        ),
        db2_effect(
            4,
            SPELL_FROST_TRAP_EFFECT,
            0,
            spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA,
            aura_types::SPELL_AURA_MOD_DECREASE_SPEED,
            -50,
            0,
            10,
            tgt::TARGET_UNIT_SRC_AREA_ENEMY,
        ),
        db2_effect(
            5,
            SPELL_SNAKE_TRAP_EFFECT,
            0,
            spell_effect_types::SPELL_EFFECT_SUMMON,
            0,
            3,
            ENTRY_SNAKE_VIPER as i32,
            0,
            tgt::TARGET_DEST_CASTER,
        ),
        db2_effect(
            6,
            SPELL_DUNGEON_FLAME_TRAP,
            0,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            250,
            0,
            0,
            tgt::TARGET_UNIT_TARGET_ENEMY,
        ),
    ]);

    let ids = [
        SPELL_FREEZING_TRAP_EFFECT,
        SPELL_EXPLOSIVE_TRAP_EFFECT,
        SPELL_FROST_TRAP_EFFECT,
        SPELL_SNAKE_TRAP_EFFECT,
        SPELL_DUNGEON_FLAME_TRAP,
    ];
    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
        ids.iter().map(|&id| (id as u32, 0u8)),
    );
    base.insert(
        SPELL_FREEZING_TRAP_EFFECT,
        make_spell(
            SPELL_FREEZING_TRAP_EFFECT,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            Some(aura_types::SPELL_AURA_MOD_STUN),
            0,
            vec![make_effect(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_STUN,
                0,
                0,
                0,
                tgt::TARGET_UNIT_TARGET_ENEMY,
            )],
        ),
    );
    base.insert(
        SPELL_EXPLOSIVE_TRAP_EFFECT,
        make_spell(
            SPELL_EXPLOSIVE_TRAP_EFFECT,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            None,
            500,
            vec![
                make_effect(
                    0,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    0,
                    500,
                    0,
                    10,
                    tgt::TARGET_UNIT_SRC_AREA_ENEMY,
                ),
                make_effect(
                    1,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_PERIODIC_DAMAGE,
                    90,
                    0,
                    10,
                    tgt::TARGET_UNIT_SRC_AREA_ENEMY,
                ),
            ],
        ),
    );
    base.insert(
        SPELL_FROST_TRAP_EFFECT,
        make_spell(
            SPELL_FROST_TRAP_EFFECT,
            spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA,
            Some(aura_types::SPELL_AURA_MOD_DECREASE_SPEED),
            -50,
            vec![make_effect(
                0,
                spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA,
                aura_types::SPELL_AURA_MOD_DECREASE_SPEED,
                -50,
                0,
                10,
                tgt::TARGET_UNIT_SRC_AREA_ENEMY,
            )],
        ),
    );
    base.insert(
        SPELL_SNAKE_TRAP_EFFECT,
        make_spell(
            SPELL_SNAKE_TRAP_EFFECT,
            spell_effect_types::SPELL_EFFECT_SUMMON,
            None,
            3,
            vec![make_effect(
                0,
                spell_effect_types::SPELL_EFFECT_SUMMON,
                0,
                3,
                ENTRY_SNAKE_VIPER as i32,
                0,
                tgt::TARGET_DEST_CASTER,
            )],
        ),
    );
    base.insert(
        SPELL_DUNGEON_FLAME_TRAP,
        make_spell(
            SPELL_DUNGEON_FLAME_TRAP,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            None,
            250,
            vec![make_effect(
                0,
                spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                250,
                0,
                0,
                tgt::TARGET_UNIT_TARGET_ENEMY,
            )],
        ),
    );
    let spell = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            misc,
            db2_effects,
            SpellShapeshiftStore::from_entries([]),
            interrupts,
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    TrapTestStores {
        spell,
        duration,
        radius,
        class_options,
        factions: faction_templates(),
    }
}

fn unit_has_aura_spell(unit: &Unit, spell_id: i32) -> bool {
    unit.subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
        .any(|a| a.spell_id == spell_id)
}

fn clear_unit_aura_spell(unit: &mut Unit, spell_id: i32, now_ms: u64) {
    let slots: Vec<u8> = unit
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .iter()
        .filter(|(_, a)| a.spell_id == spell_id)
        .map(|(&slot, _)| slot)
        .collect();
    for slot in slots {
        if unit
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(slot)
            .is_some()
            && spell_id == SPELL_FREEZING_TRAP_EFFECT
        {
            unit.subsystems_mut().auras.apply_diminishing_aura(
                wow_entities::DIMINISHING_INCAPACITATE,
                false,
                now_ms,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn register_player_on_map(
    canonical: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    name: &str,
    pos: Position,
    faction: u32,
    hp: u64,
    phase_id: Option<u32>,
    is_gm: bool,
) -> flume::Receiver<Vec<u8>> {
    let (tx, rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::bounded(8);
    let (phase_tx, _phase_rx) = flume::bounded(8);
    let mut player = Player::new(Some(1), false);
    if is_gm {
        player.set_game_master_like_cpp(true);
    }
    let u = player.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    if let Some(pid) = phase_id {
        u.world_mut().phase_shift_mut().insert(pid);
    }
    u.set_level(80);
    u.set_max_health(hp);
    u.set_health(hp);
    u.set_max_power(PowerType::Mana, 4_000);
    u.set_power(PowerType::Mana, 4_000);
    u.set_death_state(DeathState::Alive);
    u.set_faction(faction);
    u.world_mut().object_mut().add_to_world();
    let handle = {
        let mut guard = canonical.lock().unwrap();
        let h = guard
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        guard
            .attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();
        h
    };
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                1,
                3,
                0,
                2,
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
            send_tx: tx.clone(),
            realm_send_tx: tx,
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
    rx
}

fn spawn_creature(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    entry: u32,
    pos: Position,
    faction: u32,
    hp: u64,
    is_totem: bool,
) {
    let mut creature = Creature::new(false);
    let u = creature.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().object_mut().set_entry(entry);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(80);
    u.set_max_health(hp);
    u.set_health(hp);
    u.set_death_state(DeathState::Alive);
    u.set_faction(faction);
    if is_totem {
        creature.add_unit_type_mask_like_cpp(UNIT_MASK_TOTEM);
    }
    creature.unit_mut().world_mut().object_mut().add_to_world();
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

#[allow(clippy::too_many_arguments)]
fn summon_hunter_trap_on_map(
    canonical: &SharedCanonicalMapManager,
    owner_guid: ObjectGuid,
    slot: usize,
    entry: u32,
    pos: Position,
    trap_spell_id: i32,
    radius_raw: u32,
    charges: u32,
    cooldown_secs: u32,
    start_delay_secs: u32,
    duration_ms: i32,
) -> ObjectGuid {
    let mut data = [0_u32; MAX_GAMEOBJECT_DATA];
    data[2] = radius_raw;
    data[3] = trap_spell_id as u32;
    data[4] = charges;
    data[5] = cooldown_secs;
    data[7] = start_delay_secs;
    let template = GameObjectTemplateLifecycleRecord {
        entry,
        name: format!("Trap-{entry}"),
        go_type: GAMEOBJECT_TYPE_TRAP,
        display_id: 4_444,
        scale: 1.0,
        faction: 0,
        flags: 0,
        data,
        world_effect_id: 0,
        anim_kit_id: 0,
        level: 0,
        percent_health: 100,
        custom_param: 0,
    };
    let mut guard = canonical.lock().unwrap();
    let map = guard.find_map_mut(0, 0).unwrap().map_mut();
    let _ = map.gameobject_prepare_owner_slot_for_summon_like_cpp(owner_guid, slot, 1_499);
    let outcome = map.gameobject_summon_object_for_owner_slot_like_cpp(
        owner_guid,
        slot,
        1_499,
        template,
        pos,
        duration_ms,
    );
    let guid = outcome.guid.expect("summoned trap guid");
    let owner_phase = map
        .get_typed_player(owner_guid)
        .unwrap()
        .unit()
        .world()
        .phase_shift()
        .clone();
    if let Some(go) = map.get_typed_game_object_mut(guid) {
        *go.world_mut().phase_shift_mut() = owner_phase;
    }
    guid
}

fn spawn_static_go(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    entry: u32,
    go_type: u32,
    pos: Position,
    data: [u32; MAX_GAMEOBJECT_DATA],
) {
    let go = GameObject::try_create_from_lifecycle(GameObjectCreateLifecycleRecord {
        guid,
        map_id: 0,
        instance_id: 0,
        position: pos,
        rotation: [0.0, 0.0, 0.0, 1.0],
        anim_progress: 255,
        go_state: GoState::Ready,
        art_kit: 0,
        dynamic: false,
        spawn_id: guid.counter() as u64,
        template: GameObjectTemplateLifecycleRecord {
            entry,
            name: format!("GO-{entry}"),
            go_type,
            display_id: 1_111,
            scale: 1.0,
            faction: 0,
            flags: 0,
            data,
            world_effect_id: 0,
            anim_kit_id: 0,
            level: 0,
            percent_health: 100,
            custom_param: 0,
        },
    })
    .unwrap();
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<u16> {
    let mut out = Vec::new();
    while let Ok(buf) = rx.try_recv() {
        if buf.len() >= 2 {
            out.push(u16::from_le_bytes([buf[0], buf[1]]));
        }
    }
    out
}

fn catalogs_from_stores(
    stores: &TrapTestStores,
    smart: Option<Arc<SmartScriptStore>>,
) -> CreatureTextCatalogsLikeCpp {
    let mut cats = CreatureTextCatalogsLikeCpp::default()
        .with_spell_store_like_cpp(Arc::clone(&stores.spell))
        .with_spell_duration_store_like_cpp(Arc::clone(&stores.duration))
        .with_spell_visual_stores_like_cpp(
            Arc::new(wow_data::SpellXSpellVisualStore::from_entries([])),
            Arc::new(DifficultyStore::from_entries([])),
        );
    if let Some(s) = smart {
        cats = cats.with_smart_scripts_like_cpp(s);
    }
    cats
}

#[allow(clippy::too_many_arguments)]
fn tick_traps(
    catalogs: &CreatureTextCatalogsLikeCpp,
    stores: &TrapTestStores,
    canonical: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_fn: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
    now_ms: i64,
    now_unix: i64,
    dirty: &mut Vec<(u16, u32)>,
) {
    tick_live_traps_on_maps_with_stores_like_cpp(
        catalogs,
        Some(&stores.factions),
        Some(&stores.radius),
        Some(&stores.class_options),
        canonical,
        registry,
        group_fn,
        diff_ms,
        Some(now_ms),
        Some(now_unix),
        dirty,
    );
}

#[test]
fn hunter_freezing_trap_arming_dr_damage_break_and_despawn_like_cpp() {
    let stores = build_trap_stores();
    let catalogs = catalogs_from_stores(&stores, None);
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = PlayerRegistry::new();

    let hunter_guid = ObjectGuid::create_player(1, 215_001);
    let horde_guid = ObjectGuid::create_player(1, 215_002);
    let mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 77_001, 215_101);
    let hunter_rx = register_player_on_map(
        &canonical,
        &registry,
        hunter_guid,
        "Rexxar",
        Position::new(100.0, 100.0, 10.0, 0.0),
        FACTION_ALLIANCE,
        12_000,
        None,
        false,
    );
    let horde_rx = register_player_on_map(
        &canonical,
        &registry,
        horde_guid,
        "Thrall",
        Position::new(150.0, 100.0, 10.0, 0.0),
        FACTION_HORDE,
        12_000,
        None,
        false,
    );
    spawn_creature(
        &canonical,
        mob_guid,
        77_001,
        Position::new(102.0, 100.0, 10.0, 0.0),
        FACTION_MONSTER,
        5_000,
        false,
    );

    // Put Hunter IN COMBAT so `start_delay_secs = 2` holds arming (`GameObject.cpp:1291`).
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(hunter_guid)
        .unwrap()
        .unit_mut()
        .set_unit_flags_like_cpp(UnitFlags::IN_COMBAT);

    let trap_guid = summon_hunter_trap_on_map(
        &canonical,
        hunter_guid,
        0,
        ENTRY_FREEZING_TRAP_GO,
        Position::new(101.0, 100.0, 10.0, 0.0),
        SPELL_FREEZING_TRAP_EFFECT,
        6,
        1,
        0,
        2,
        60_000,
    );
    let base_ms: i64 = 100_000;
    let base_unix: i64 = 1_750_000_000;
    let mut dirty = Vec::new();
    let no_group = |_: ObjectGuid| None;

    // Tick 1 at T+0: NotReady -> Ready with 2s arming delay; MUST NOT trigger yet.
    tick_traps(
        &catalogs, &stores, &canonical, &registry, &no_group, 100, base_ms, base_unix, &mut dirty,
    );
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert_eq!(
            map.get_typed_game_object(trap_guid).unwrap().loot_state(),
            LootState::Ready
        );
        assert!(!unit_has_aura_spell(
            map.get_typed_creature(mob_guid).unwrap().unit(),
            SPELL_FREEZING_TRAP_EFFECT
        ));
    }

    // Tick 2 at T+2100ms: delay elapsed -> triggers Freezing Trap onto mob, sets STUNNED, JustDeactivated.
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        100,
        base_ms + 2_100,
        base_unix + 2,
        &mut dirty,
    );
    let hunter_ops = drain_opcodes(&hunter_rx);
    assert!(hunter_ops.contains(&(ServerOpcodes::SpellGo as u16)));
    assert!(hunter_ops.contains(&(ServerOpcodes::AuraUpdate as u16)));
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert_eq!(
            map.get_typed_game_object(trap_guid).unwrap().loot_state(),
            LootState::JustDeactivated
        );
        let mob = map.get_typed_creature(mob_guid).unwrap();
        assert!(unit_has_aura_spell(mob.unit(), SPELL_FREEZING_TRAP_EFFECT));
        assert!(mob.unit().has_unit_state(UnitState::STUNNED.bits()));
        assert!(
            mob.unit()
                .subsystems()
                .combat
                .is_in_combat_with(hunter_guid)
        );
    }

    // Tick 3: `JustDeactivated` despawns trap and clears Hunter's `gameobject_slots[0]`.
    dirty.clear();
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        100,
        base_ms + 2_200,
        base_unix + 2,
        &mut dirty,
    );
    assert!(dirty.contains(&(0, 0)));
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert!(map.get_typed_game_object(trap_guid).is_none());
        assert_eq!(
            map.get_typed_player(hunter_guid)
                .unwrap()
                .unit()
                .subsystems()
                .control
                .gameobject_slots[0],
            ObjectGuid::EMPTY
        );
    }

    // PvP Diminishing Returns (8s cap -> 4s -> 2s -> Immune) out of combat (instant arming).
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(hunter_guid)
        .unwrap()
        .unit_mut()
        .set_unit_flags_like_cpp(UnitFlags::empty());
    for (idx, expected_dur) in [Some(8_000_i32), Some(4_000_i32), Some(2_000_i32), None]
        .into_iter()
        .enumerate()
    {
        let t_ms = base_ms + 10_000 + (idx as i64) * 1_000;
        let t_unix = base_unix + 10 + idx as i64;
        clear_unit_aura_spell(
            canonical
                .lock()
                .unwrap()
                .find_map_mut(0, 0)
                .unwrap()
                .map_mut()
                .get_typed_player_mut(horde_guid)
                .unwrap()
                .unit_mut(),
            SPELL_FREEZING_TRAP_EFFECT,
            t_ms as u64,
        );
        let _ = drain_opcodes(&horde_rx);
        let pvp_trap = summon_hunter_trap_on_map(
            &canonical,
            hunter_guid,
            0,
            ENTRY_FREEZING_TRAP_GO,
            Position::new(150.5, 100.0, 10.0, 0.0),
            SPELL_FREEZING_TRAP_EFFECT,
            6,
            1,
            0,
            2,
            60_000,
        );
        tick_traps(
            &catalogs, &stores, &canonical, &registry, &no_group, 100, t_ms, t_unix, &mut dirty,
        );
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let app_dur = map
            .get_typed_player(horde_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .find(|a| a.spell_id == SPELL_FREEZING_TRAP_EFFECT)
            .map(|a| a.duration_total);
        assert_eq!(
            app_dur, expected_dur,
            "Freezing Trap PvP DR #{idx} must follow 8s/4s/2s/Immune"
        );
        assert_eq!(
            map.get_typed_game_object(pvp_trap).unwrap().loot_state(),
            LootState::JustDeactivated
        );
    }

    // Damage from Explosive Trap breaks Freezing Trap CC on the frozen mob.
    let _ = summon_hunter_trap_on_map(
        &canonical,
        hunter_guid,
        1,
        ENTRY_EXPLOSIVE_TRAP_GO,
        Position::new(102.0, 100.0, 10.0, 0.0),
        SPELL_EXPLOSIVE_TRAP_EFFECT,
        6,
        1,
        0,
        0,
        60_000,
    );
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        100,
        base_ms + 20_000,
        base_unix + 20,
        &mut dirty,
    );
    let guard = canonical.lock().unwrap();
    let mob = guard
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(mob_guid)
        .unwrap();
    assert!(!unit_has_aura_spell(mob.unit(), SPELL_FREEZING_TRAP_EFFECT));
    assert!(!mob.unit().has_unit_state(UnitState::STUNNED.bits()));
}

#[test]
fn hunter_explosive_trap_aoe_dot_kill_and_owner_tap_like_cpp() {
    let stores = build_trap_stores();
    let catalogs = catalogs_from_stores(&stores, None);
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = PlayerRegistry::new();

    let hunter_guid = ObjectGuid::create_player(1, 215_101);
    let party_ally = ObjectGuid::create_player(1, 215_102);
    let group_guid = ObjectGuid::create_player(1, 999_077);
    let weak_mob = ObjectGuid::create_creature_like_cpp(1, 0, 77_010, 215_201);
    let sturdy_mob = ObjectGuid::create_creature_like_cpp(1, 0, 77_011, 215_202);
    let far_mob = ObjectGuid::create_creature_like_cpp(1, 0, 77_012, 215_203);
    let enemy_totem = ObjectGuid::create_creature_like_cpp(1, 0, 77_013, 215_204);

    let hunter_rx = register_player_on_map(
        &canonical,
        &registry,
        hunter_guid,
        "Alleria",
        Position::new(200.0, 200.0, 10.0, 0.0),
        FACTION_ALLIANCE,
        10_000,
        None,
        false,
    );
    let _ally_rx = register_player_on_map(
        &canonical,
        &registry,
        party_ally,
        "Turalyon",
        Position::new(202.0, 200.0, 10.0, 0.0),
        FACTION_ALLIANCE,
        10_000,
        None,
        false,
    );
    spawn_creature(
        &canonical,
        enemy_totem,
        77_013,
        Position::new(201.0, 200.0, 10.0, 0.0),
        FACTION_MONSTER,
        500,
        true,
    );

    let trap_guid = summon_hunter_trap_on_map(
        &canonical,
        hunter_guid,
        0,
        ENTRY_EXPLOSIVE_TRAP_GO,
        Position::new(201.0, 200.0, 10.0, 0.0),
        SPELL_EXPLOSIVE_TRAP_EFFECT,
        6,
        1,
        0,
        0,
        60_000,
    );
    let group_fn = move |g: ObjectGuid| (g == hunter_guid || g == party_ally).then_some(group_guid);
    let mut dirty = Vec::new();

    // Totem alone MUST NOT trigger owned Hunter trap.
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &group_fn,
        100,
        50_000,
        1_750_000_000,
        &mut dirty,
    );
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(trap_guid)
            .unwrap()
            .loot_state(),
        LootState::Ready
    );

    spawn_creature(
        &canonical,
        weak_mob,
        77_010,
        Position::new(202.0, 200.0, 10.0, 0.0),
        FACTION_MONSTER,
        300,
        false,
    );
    spawn_creature(
        &canonical,
        sturdy_mob,
        77_011,
        Position::new(207.0, 200.0, 10.0, 0.0),
        FACTION_MONSTER,
        2_000,
        false,
    );
    spawn_creature(
        &canonical,
        far_mob,
        77_012,
        Position::new(216.0, 200.0, 10.0, 0.0),
        FACTION_MONSTER,
        2_000,
        false,
    );

    let _ = drain_opcodes(&hunter_rx);
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &group_fn,
        100,
        50_100,
        1_750_000_000,
        &mut dirty,
    );
    let ops = drain_opcodes(&hunter_rx);
    assert!(ops.contains(&(ServerOpcodes::SpellGo as u16)));
    assert!(ops.contains(&(ServerOpcodes::SpellNonMeleeDamageLog as u16)));

    let guard = canonical.lock().unwrap();
    let map = guard.find_map(0, 0).unwrap().map();
    let weak = map.get_typed_creature(weak_mob).unwrap();
    assert_eq!(weak.unit().death_state(), DeathState::Corpse);
    assert_eq!(weak.current_health(), 0);
    assert!(weak.has_loot_recipient());
    assert!(
        weak.unit()
            .world()
            .object()
            .has_dynamic_flag(UnitDynFlags::Lootable as u32)
    );

    let sturdy = map.get_typed_creature(sturdy_mob).unwrap();
    assert_eq!(sturdy.current_health(), 1_500);
    assert!(unit_has_aura_spell(
        sturdy.unit(),
        SPELL_EXPLOSIVE_TRAP_EFFECT
    ));
    assert!(
        sturdy
            .unit()
            .subsystems()
            .combat
            .is_in_combat_with(hunter_guid)
    );
    assert_eq!(
        map.get_typed_creature(far_mob).unwrap().current_health(),
        2_000
    );
    assert_eq!(
        map.get_typed_player(party_ally)
            .unwrap()
            .unit()
            .data()
            .health,
        10_000
    );
}

#[test]
fn hunter_frost_trap_persistent_area_aura_and_snake_trap_guardians_like_cpp() {
    let stores = build_trap_stores();
    let catalogs = catalogs_from_stores(&stores, None);
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = PlayerRegistry::new();

    let hunter_guid = ObjectGuid::create_player(1, 215_301);
    let mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 77_020, 215_302);
    let _hunter_rx = register_player_on_map(
        &canonical,
        &registry,
        hunter_guid,
        "Sylvanas",
        Position::new(300.0, 300.0, 10.0, 0.0),
        FACTION_ALLIANCE,
        10_000,
        None,
        false,
    );
    spawn_creature(
        &canonical,
        mob_guid,
        77_020,
        Position::new(301.0, 300.0, 10.0, 0.0),
        FACTION_MONSTER,
        5_000,
        false,
    );

    // 1. Frost Trap (`13810`) -> PersistentAreaAura DynamicObject + enter/leave slow + expiry.
    let _frost = summon_hunter_trap_on_map(
        &canonical,
        hunter_guid,
        0,
        ENTRY_FROST_TRAP_GO,
        Position::new(301.0, 300.0, 10.0, 0.0),
        SPELL_FROST_TRAP_EFFECT,
        6,
        1,
        0,
        0,
        60_000,
    );
    let no_group = |_: ObjectGuid| None;
    let mut dirty = Vec::new();
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        100,
        10_000,
        1_750_000_000,
        &mut dirty,
    );
    assert!(dirty.contains(&(0, 0)));

    let dyn_guid = {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let nearby = map.nearby_cell_guids_like_cpp(301.0, 300.0, 30.0);
        let dg = nearby
            .grid
            .dynamic_objects
            .iter()
            .chain(nearby.world.dynamic_objects.iter())
            .copied()
            .find(|&g| {
                map.get_typed_dynamic_object(g)
                    .is_some_and(|d| d.spell_id() == SPELL_FROST_TRAP_EFFECT)
            })
            .expect("Frost Trap must spawn canonical DynamicObject");
        assert!(unit_has_aura_spell(
            map.get_typed_creature(mob_guid).unwrap().unit(),
            SPELL_FROST_TRAP_EFFECT
        ));
        dg
    };

    // Walk out of 10 yd patch -> slow stripped; walk back in -> reapplied; expire 30s -> removed.
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_creature_mut(mob_guid)
        .unwrap()
        .unit_mut()
        .world_mut()
        .relocate(Position::new(320.0, 300.0, 10.0, 0.0));
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        500,
        10_500,
        1_750_000_000,
        &mut dirty,
    );
    assert!(!unit_has_aura_spell(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap()
            .unit(),
        SPELL_FROST_TRAP_EFFECT
    ));

    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_creature_mut(mob_guid)
        .unwrap()
        .unit_mut()
        .world_mut()
        .relocate(Position::new(301.0, 300.0, 10.0, 0.0));
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        500,
        11_000,
        1_750_000_001,
        &mut dirty,
    );
    assert!(unit_has_aura_spell(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap()
            .unit(),
        SPELL_FROST_TRAP_EFFECT
    ));

    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        30_000,
        41_000,
        1_750_000_031,
        &mut dirty,
    );
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert!(map.get_typed_dynamic_object(dyn_guid).is_none());
        assert!(!unit_has_aura_spell(
            map.get_typed_creature(mob_guid).unwrap().unit(),
            SPELL_FROST_TRAP_EFFECT
        ));
    }

    // 2. Snake Trap (`57879`) -> spawns 3 Viper guardians driven by `tick_live_guardians_on_maps_like_cpp`.
    let _snake = summon_hunter_trap_on_map(
        &canonical,
        hunter_guid,
        1,
        ENTRY_SNAKE_TRAP_GO,
        Position::new(301.0, 300.0, 10.0, 0.0),
        SPELL_SNAKE_TRAP_EFFECT,
        6,
        1,
        0,
        0,
        60_000,
    );
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        100,
        42_000,
        1_750_000_032,
        &mut dirty,
    );
    let snake_count = {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        map.typed_combat_unit_guids_like_cpp()
            .into_iter()
            .filter(|&g| {
                g.is_creature()
                    && map.get_typed_creature(g).is_some_and(|c| {
                        c.entry() == ENTRY_SNAKE_VIPER
                            && c.runtime_like_cpp()
                                .guardian_runtime_like_cpp
                                .is_some_and(|rt| rt.owner_guid == hunter_guid)
                    })
            })
            .count()
    };
    assert_eq!(snake_count, 3, "Snake Trap must spawn 3 Viper guardians");

    tick_live_guardians_on_maps_like_cpp(
        &catalogs, &canonical, &registry, &no_group, 2_100, &mut dirty,
    );
    let mob_hp_after = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(mob_guid)
        .unwrap()
        .current_health();
    assert!(
        mob_hp_after < 5_000,
        "Snake Trap guardians must deal melee damage; hp={mob_hp_after}"
    );
}

#[test]
fn dungeon_reusable_trap_phase_gm_expiry_and_smartai_like_cpp() {
    let stores = build_trap_stores();
    let smart_row = SmartScriptHolder::from_raw_columns(
        ENTRY_DUNGEON_TRAP_GO as i64,
        1,
        0,
        0,
        Vec::new(),
        70,
        0,
        100,
        0,
        [LootState::Activated as u32, 0, 0, 0, 0],
        String::new(),
        118,
        [0; 7],
        13,
        [ENTRY_DUNGEON_DOOR_GO, 0, 50, 0],
        0.0,
        0.0,
        0.0,
        0.0,
    )
    .expect("valid SmartGameObjectAI row");
    let catalogs = catalogs_from_stores(
        &stores,
        Some(Arc::new(SmartScriptStore::from_rows(vec![smart_row]))),
    );

    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = PlayerRegistry::new();

    let gm_guid = ObjectGuid::create_player(1, 215_401);
    let phased_guid = ObjectGuid::create_player(1, 215_402);
    let normal_guid = ObjectGuid::create_player(1, 215_403);
    let _gm_rx = register_player_on_map(
        &canonical,
        &registry,
        gm_guid,
        "GameMaster",
        Position::new(400.5, 400.0, 10.0, 0.0),
        FACTION_ALLIANCE,
        10_000,
        None,
        true,
    );
    let _phased_rx = register_player_on_map(
        &canonical,
        &registry,
        phased_guid,
        "PhasedHero",
        Position::new(400.5, 400.0, 10.0, 0.0),
        FACTION_ALLIANCE,
        10_000,
        Some(42),
        false,
    );
    let normal_rx = register_player_on_map(
        &canonical,
        &registry,
        normal_guid,
        "Delver",
        Position::new(430.0, 400.0, 10.0, 0.0),
        FACTION_ALLIANCE,
        10_000,
        None,
        false,
    );

    let dungeon_trap_guid = ObjectGuid::create_world_object(
        HighGuid::GameObject,
        0,
        1,
        0,
        0,
        ENTRY_DUNGEON_TRAP_GO,
        215_501,
    );
    let door_guid = ObjectGuid::create_world_object(
        HighGuid::GameObject,
        0,
        1,
        0,
        0,
        ENTRY_DUNGEON_DOOR_GO,
        215_502,
    );
    let mut trap_data = [0_u32; MAX_GAMEOBJECT_DATA];
    trap_data[2] = 10; // radius 10 -> 5.0 yd
    trap_data[3] = SPELL_DUNGEON_FLAME_TRAP as u32;
    trap_data[4] = 0; // reusable
    trap_data[5] = 8; // 8s cooldown
    spawn_static_go(
        &canonical,
        dungeon_trap_guid,
        ENTRY_DUNGEON_TRAP_GO,
        GAMEOBJECT_TYPE_TRAP,
        Position::new(400.0, 400.0, 10.0, 0.0),
        trap_data,
    );
    spawn_static_go(
        &canonical,
        door_guid,
        ENTRY_DUNGEON_DOOR_GO,
        GAMEOBJECT_TYPE_DOOR,
        Position::new(405.0, 400.0, 10.0, 0.0),
        [0_u32; MAX_GAMEOBJECT_DATA],
    );

    let no_group = |_: ObjectGuid| None;
    let mut dirty = Vec::new();
    let base_ms: i64 = 200_000;
    let base_unix: i64 = 1_750_000_000;

    // 1. GM + wrong-phase player standing 0.5 yd away MUST NOT trigger.
    tick_traps(
        &catalogs, &stores, &canonical, &registry, &no_group, 100, base_ms, base_unix, &mut dirty,
    );
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert_eq!(
            map.get_typed_player(gm_guid).unwrap().unit().data().health,
            10_000
        );
        assert_eq!(
            map.get_typed_player(phased_guid)
                .unwrap()
                .unit()
                .data()
                .health,
            10_000
        );
        assert_eq!(
            map.get_typed_game_object(door_guid).unwrap().data().state,
            GoState::Ready as i8
        );
    }

    // 2. Normal same-phase player steps in -> takes 250 dmg, SmartGameObjectAI opens door, returns Ready.
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(normal_guid)
        .unwrap()
        .unit_mut()
        .world_mut()
        .relocate(Position::new(401.0, 400.0, 10.0, 0.0));
    let _ = drain_opcodes(&normal_rx);
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        100,
        base_ms + 1_000,
        base_unix + 1,
        &mut dirty,
    );
    assert!(drain_opcodes(&normal_rx).contains(&(ServerOpcodes::SpellGo as u16)));
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert_eq!(
            map.get_typed_player(normal_guid)
                .unwrap()
                .unit()
                .data()
                .health,
            9_750
        );
        assert_eq!(
            map.get_typed_game_object(dungeon_trap_guid)
                .unwrap()
                .loot_state(),
            LootState::Ready
        );
        assert_eq!(
            map.get_typed_game_object(door_guid).unwrap().data().state,
            GoState::Active as i8
        );
    }

    // 3. During 8s cooldown -> does NOT re-trigger; after 8s -> re-triggers!
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        100,
        base_ms + 5_000,
        base_unix + 5,
        &mut dirty,
    );
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(normal_guid)
            .unwrap()
            .unit()
            .data()
            .health,
        9_750
    );
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        100,
        base_ms + 9_100,
        base_unix + 9,
        &mut dirty,
    );
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(normal_guid)
            .unwrap()
            .unit()
            .data()
            .health,
        9_500
    );

    // 4. Summoned trap duration expiry (`60s`) despawns trap and clears owner slot.
    let timed_trap = summon_hunter_trap_on_map(
        &canonical,
        normal_guid,
        0,
        ENTRY_FREEZING_TRAP_GO,
        Position::new(415.0, 400.0, 10.0, 0.0),
        SPELL_FREEZING_TRAP_EFFECT,
        6,
        1,
        0,
        0,
        60_000,
    );
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        100,
        base_ms + 10_000,
        base_unix + 10,
        &mut dirty,
    );
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(timed_trap)
            .is_some()
    );
    tick_traps(
        &catalogs,
        &stores,
        &canonical,
        &registry,
        &no_group,
        100,
        base_ms + 75_000,
        base_unix + 75,
        &mut dirty,
    );
    let guard = canonical.lock().unwrap();
    let map = guard.find_map(0, 0).unwrap().map();
    assert!(map.get_typed_game_object(timed_trap).is_none());
    assert_eq!(
        map.get_typed_player(normal_guid)
            .unwrap()
            .unit()
            .subsystems()
            .control
            .gameobject_slots[0],
        ObjectGuid::EMPTY
    );
}
