// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.174 integration tests:
//! 1. `CAST_FLAG_IMMUNITY` mechanic immunity mask (`SpellInfo::GetMechanicImmunityMask` +
//!    `SpellInfo::CanBeInterrupted` + `Unit::GetMechanicImmunityMask`) in both
//!    `SMSG_SPELL_START` (`player_cast_publication_like_cpp`) and
//!    `SMSG_SPELL_CHANNEL_START` (live channeled cast execution).
//! 2. Death Knight `CAST_FLAG_RUNE_LIST` `RemainingRunes { start, count, cooldowns: [] }`
//!    on both rune-cost `TakePower` casts and pre-Go launch `SPELL_EFFECT_ACTIVATE_RUNE`.
//! 3. `SPELL_AURA_ABILITY_IGNORE_AURASTATE` (`262`) via `Unit::HasAuraTypeWithAffectMask`
//!    (`SpellInfo::IsAffected`) for Mage Ice Lance (`228598`) frozen 3x scaling and
//!    `SpellAuraRestrictions.CasterAuraState` cast gating.
//! 4. Warlock Felhunter Shadow Bite (`SPELLFAMILY_WARLOCK`, `SpellFamilyFlags[1] & 0x0040_0000`)
//!    `+30%` damage per active owner DoT (`Unit::GetDoTsByCaster(GetOwnerGUID())`) through
//!    real registered `CMSG_PET_CAST_SPELL` handler dispatch.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{ClientOpcodes, DeathState, PowerType, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{aura_types, cast_prerequisites, spell_effect_types};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellAuraRestrictionsEntry,
    SpellAuraRestrictionsStore, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesEntry, SpellCategoriesStore, SpellClassOptionsEntry, SpellClassOptionsStore,
    SpellCooldownsStore, SpellDurationEntry, SpellDurationStore, SpellEffectDb2Entry,
    SpellEffectDb2Store, SpellEffectInfo, SpellInfo, SpellInterruptsEntry, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerCostInfoLikeCpp, SpellPowerDifficultyStore,
    SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    ActiveState, AppliedAuraRef, AuraApplicationLikeCpp, CharmInfoState, Creature, MapObjectRecord,
    Pet, PetSpellState, PetSpellType, PetType, Player, ReactState, SpellCastMetadata,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    PlayerCastPublicationPhaseLikeCpp, SpellbookHostLikeCpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    player_cast_publication_like_cpp, represented_spell_damage_bonus_done_like_cpp,
};

const CAST_FLAG_NO_GCD_LIKE_CPP: u32 = 0x0004_0000;
const CAST_FLAG_RUNE_LIST_LIKE_CPP: u32 = 0x0020_0000;
const CAST_FLAG_IMMUNITY_LIKE_CPP: u32 = 0x0400_0000;
const MECHANIC_ROOT_LIKE_CPP: u32 = 7;
const MECHANIC_SILENCE_LIKE_CPP: u32 = 9;
const MECHANIC_INTERRUPT_LIKE_CPP: u32 = 26;
const SPELL_ATTR1_IS_CHANNELLED_LIKE_CPP: u32 = 0x0000_0004;
const SPELL_ATTR7_NO_UI_NOT_INTERRUPTIBLE_LIKE_CPP: u32 = 0x0000_2000;
const SPELL_AURA_PREVENT_INTERRUPT_LIKE_CPP: i32 = 203;
const CLASS_MAGE_LIKE_CPP: u8 = 8;
const CLASS_WARLOCK_LIKE_CPP: u8 = 9;
const CLASS_DEATH_KNIGHT_LIKE_CPP: u8 = 6;
const SPELLFAMILY_MAGE_LIKE_CPP: u8 = 3;
const SPELLFAMILY_WARLOCK_LIKE_CPP: u8 = 5;
const ICE_LANCE_SPELL_ID_LIKE_CPP: u32 = 228_598;

fn db2_eff(
    id: u32,
    spell_id: u32,
    effect: u32,
    aura_type: i32,
    base_points: i32,
    misc_value: [i32; 2],
    effect_spell_class_mask: [u32; 4],
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: aura_type as i16,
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
        effect_base_points: base_points,
        effect_die_sides: 0,
        effect_misc_value: misc_value,
        effect_radius_index: [0; 2],
        effect_spell_class_mask,
        implicit_target: [6, 0],
    }
}

fn spell_info(
    spell_id: i32,
    effect: u32,
    aura_type: i32,
    base_points: i32,
    misc_value_1: i32,
    effect_spell_class_mask: [u32; 4],
    power_costs: Vec<SpellPowerCostInfoLikeCpp>,
) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: effect,
        effect_base_points: base_points,
        effect_bonus_coefficient: 0.0,
        aura_type: (aura_type != 0).then_some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs,
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect,
            effect_aura: aura_type,
            effect_base_points: base_points,
            effect_misc_value_1: misc_value_1,
            effect_spell_class_mask,
            ..Default::default()
        }],
    }
}

fn runtime_aura(slot: u8, spell_id: i32, caster_guid: ObjectGuid) -> AuraApplicationLikeCpp {
    AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid,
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

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            let op = u16::from_le_bytes([raw[0], raw[1]]);
            out.push((op, raw));
        }
    }
    out
}

fn setup_session_with_player(
    account_id: u32,
    player_guid: ObjectGuid,
    class_id: u8,
    spell_store: Arc<SpellStore>,
    spell_misc_store: Option<Arc<SpellMiscStore>>,
    class_options: Arc<SpellClassOptionsStore>,
    aura_restrictions: Option<Arc<SpellAuraRestrictionsStore>>,
    duration_store: Option<Arc<SpellDurationStore>>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    Arc<Mutex<MapManager>>,
    Arc<PlayerRegistry>,
) {
    let (_in_tx, packet_rx) = flume::bounded(16);
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();

    let mut session = WorldSession::new(
        account_id,
        format!("P2174Tester{account_id}"),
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
        player.unit_mut().set_class(class_id);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(10_000);
        player.unit_mut().set_max_power(PowerType::Mana, 5_000);
        player.unit_mut().set_power(PowerType::Mana, 5_000);
        if class_id == CLASS_DEATH_KNIGHT_LIKE_CPP {
            player.unit_mut().set_power_index(PowerType::Runes, Some(1));
            player.unit_mut().set_max_power(PowerType::Runes, 6);
            player.unit_mut().set_power(PowerType::Runes, 6);
        }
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
        class_id,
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
    session.set_spell_store(Arc::clone(&spell_store));
    if let Some(misc_store) = spell_misc_store {
        session.set_spell_misc_store(misc_store);
    }
    session.set_spell_class_options_store(class_options);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_ids([])));
    session.set_creature_spawn_catalogs_like_cpp(Arc::new(
        CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
    ));
    if let Some(restrictions) = aura_restrictions {
        session.set_spell_aura_restrictions_store(restrictions);
    }
    if let Some(durations) = duration_store {
        session.set_spell_duration_store(durations);
    }

    (session, send_rx, manager, registry)
}

fn spawn_creature(guid: ObjectGuid, hp: u64, max_hp: u64) -> Creature {
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut()
        .world_mut()
        .relocate(Position::new(12.0, 10.0, 0.0, 0.0));
    c.unit_mut().world_mut().object_mut().add_to_world();
    c.unit_mut().set_death_state(DeathState::Alive);
    c.unit_mut().set_level(80);
    c.unit_mut().set_max_health(max_hp);
    c.unit_mut().set_health(hp);
    c.set_ai_identity_runtime(2001, 14, 0, 0);
    c
}

fn build_pet_cast_spell_wire(
    pet_guid: ObjectGuid,
    client_cast_id: ObjectGuid,
    spell_id: i32,
    target_guid: ObjectGuid,
) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_packed_guid(&pet_guid);
    w.write_packed_guid(&client_cast_id);
    w.write_int32(0); // misc0
    w.write_int32(0); // misc1
    w.write_int32(spell_id);
    w.write_uint32(0); // SpellCastVisual
    w.write_float(0.0); // pitch
    w.write_float(0.0); // speed
    w.write_packed_guid(&ObjectGuid::EMPTY); // crafting_npc
    w.write_uint32(0); // currencies
    w.write_uint32(0); // reagents
    w.write_uint32(0); // removed_mods
    w.write_bits(0, 5); // send_cast_flags
    w.write_bit(false); // has_move_update
    w.write_bits(0, 2); // weight_count
    w.write_bit(false); // has_crafting_order
    w.flush_bits();
    // SpellTargetData
    w.write_bits(0x2, 28); // TARGET_FLAG_UNIT
    w.write_bit(false); // has_src
    w.write_bit(false); // has_dst
    w.write_bit(false); // has_orient
    w.write_bit(false); // has_mapid
    w.write_bits(0, 7); // name_len
    w.flush_bits();
    w.write_packed_guid(&target_guid);
    w.write_packed_guid(&ObjectGuid::EMPTY);
    WorldPacket::from_bytes(w.data())
}

#[tokio::test]
async fn cast_flag_immunity_mechanic_mask_for_spell_start_and_channel_start() {
    const SPELL_INTERRUPTIBLE_SILENCE: u32 = 174_001;
    const SPELL_NON_INTERRUPTIBLE: u32 = 174_002;
    const SPELL_ATTR7_INTERRUPTIBLE: u32 = 174_003;
    const SPELL_PREVENT_INTERRUPT_BUFF: u32 = 174_004;
    const SPELL_MECH_SILENCE_IMMUNE: u32 = 174_005;
    const SPELL_MECH_INTERRUPT_MASK_IMMUNE: u32 = 174_006;
    const SPELL_MECH_ROOT_IMMUNE: u32 = 174_007;
    const SPELL_CHANNELED_SILENCE: u32 = 174_008;

    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_INTERRUPTIBLE_SILENCE, 0),
        (SPELL_NON_INTERRUPTIBLE, 0),
        (SPELL_ATTR7_INTERRUPTIBLE, 0),
        (SPELL_PREVENT_INTERRUPT_BUFF, 0),
        (SPELL_MECH_SILENCE_IMMUNE, 0),
        (SPELL_MECH_INTERRUPT_MASK_IMMUNE, 0),
        (SPELL_MECH_ROOT_IMMUNE, 0),
        (SPELL_CHANNELED_SILENCE, 0),
    ]);
    let s1 = spell_info(
        SPELL_INTERRUPTIBLE_SILENCE as i32,
        spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
        0,
        100,
        0,
        [0; 4],
        Vec::new(),
    );
    let s2 = spell_info(
        SPELL_NON_INTERRUPTIBLE as i32,
        spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
        0,
        100,
        0,
        [0; 4],
        Vec::new(),
    );
    let s3 = spell_info(
        SPELL_ATTR7_INTERRUPTIBLE as i32,
        spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
        0,
        100,
        0,
        [0; 4],
        Vec::new(),
    );
    let s4 = spell_info(
        SPELL_PREVENT_INTERRUPT_BUFF as i32,
        spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        SPELL_AURA_PREVENT_INTERRUPT_LIKE_CPP,
        0,
        0,
        [0x01, 0, 0, 0],
        Vec::new(),
    );
    let s_chan = spell_info(
        SPELL_CHANNELED_SILENCE as i32,
        spell_effect_types::SPELL_EFFECT_HEAL,
        0,
        10,
        0,
        [0; 4],
        Vec::new(),
    );
    base.insert(SPELL_INTERRUPTIBLE_SILENCE as i32, s1.clone());
    base.insert(SPELL_NON_INTERRUPTIBLE as i32, s2.clone());
    base.insert(SPELL_ATTR7_INTERRUPTIBLE as i32, s3.clone());
    base.insert(SPELL_PREVENT_INTERRUPT_BUFF as i32, s4);
    base.insert(SPELL_CHANNELED_SILENCE as i32, s_chan);

    let mut attr7_words = [0_i32; 15];
    attr7_words[7] = SPELL_ATTR7_NO_UI_NOT_INTERRUPTIBLE_LIKE_CPP as i32;
    let mut chan_words = [0_i32; 15];
    chan_words[1] = SPELL_ATTR1_IS_CHANNELLED_LIKE_CPP as i32;

    let spell_store = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([
                SpellCategoriesEntry {
                    id: 1,
                    difficulty_id: 0,
                    category: 0,
                    defense_type: 1,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: cast_prerequisites::SPELL_PREVENTION_TYPE_SILENCE as i8,
                    start_recovery_category: 0,
                    charge_category: 0,
                    spell_id: SPELL_INTERRUPTIBLE_SILENCE,
                },
                SpellCategoriesEntry {
                    id: 2,
                    difficulty_id: 0,
                    category: 0,
                    defense_type: 1,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 0,
                    spell_id: SPELL_NON_INTERRUPTIBLE,
                },
                SpellCategoriesEntry {
                    id: 3,
                    difficulty_id: 0,
                    category: 0,
                    defense_type: 1,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 0,
                    spell_id: SPELL_ATTR7_INTERRUPTIBLE,
                },
                SpellCategoriesEntry {
                    id: 4,
                    difficulty_id: 0,
                    category: 0,
                    defense_type: 1,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: cast_prerequisites::SPELL_PREVENTION_TYPE_SILENCE as i8,
                    start_recovery_category: 0,
                    charge_category: 0,
                    spell_id: SPELL_CHANNELED_SILENCE,
                },
            ]),
            SpellMiscStore::from_entries([
                SpellMiscEntry {
                    id: 1,
                    spell_id: SPELL_INTERRUPTIBLE_SILENCE,
                    school_mask: 0x04,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 2,
                    spell_id: SPELL_NON_INTERRUPTIBLE,
                    school_mask: 0x04,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 3,
                    spell_id: SPELL_ATTR7_INTERRUPTIBLE,
                    attributes: attr7_words,
                    school_mask: 0x04,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 4,
                    spell_id: SPELL_CHANNELED_SILENCE,
                    attributes: chan_words,
                    duration_index: 1,
                    school_mask: 0x04,
                    ..Default::default()
                },
            ]),
            SpellEffectDb2Store::from_entries([
                db2_eff(
                    1,
                    SPELL_INTERRUPTIBLE_SILENCE,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    0,
                    100,
                    [0, 0],
                    [0; 4],
                ),
                db2_eff(
                    2,
                    SPELL_NON_INTERRUPTIBLE,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    0,
                    100,
                    [0, 0],
                    [0; 4],
                ),
                db2_eff(
                    3,
                    SPELL_ATTR7_INTERRUPTIBLE,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    0,
                    100,
                    [0, 0],
                    [0; 4],
                ),
                db2_eff(
                    4,
                    SPELL_PREVENT_INTERRUPT_BUFF,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    SPELL_AURA_PREVENT_INTERRUPT_LIKE_CPP,
                    0,
                    [0, 0],
                    [0x01, 0, 0, 0],
                ),
                db2_eff(
                    5,
                    SPELL_CHANNELED_SILENCE,
                    spell_effect_types::SPELL_EFFECT_HEAL,
                    0,
                    10,
                    [0, 0],
                    [0; 4],
                ),
            ]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([SpellInterruptsEntry {
                id: 1,
                difficulty_id: 0,
                interrupt_flags: 0,
                aura_interrupt_flags: [0; 2],
                channel_interrupt_flags: [0; 2],
                spell_id: SPELL_NON_INTERRUPTIBLE,
            }]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));

    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_INTERRUPTIBLE_SILENCE as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE_LIKE_CPP,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_PREVENT_INTERRUPT_BUFF as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE_LIKE_CPP,
            spell_class_mask: [0; 4],
        },
    ]));
    let durations = Arc::new(SpellDurationStore::from_entries([SpellDurationEntry {
        id: 1,
        duration: 3_000,
        duration_per_level: 0,
        max_duration: 3_000,
    }]));

    let player_guid = ObjectGuid::create_player(0, 17401);
    let (mut session, send_rx, manager, _reg) = setup_session_with_player(
        17401,
        player_guid,
        CLASS_MAGE_LIKE_CPP,
        Arc::clone(&spell_store),
        None,
        class_options,
        None,
        Some(durations),
    );

    // Apply MECHANIC_SILENCE (77), MECHANIC_INTERRUPT (147 bitmask), and unrelated MECHANIC_ROOT (77).
    {
        let mut guard = manager.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let player = map.get_typed_player_mut(player_guid).unwrap();
        let auras = &mut player.unit_mut().subsystems_mut().auras;
        let a_sil = AppliedAuraRef::new(SPELL_MECH_SILENCE_IMMUNE, player_guid, 0, 1);
        auras
            .applied_aura_types
            .entry(aura_types::SPELL_AURA_MECHANIC_IMMUNITY)
            .or_default()
            .push(a_sil);
        auras
            .applied_aura_misc_values
            .insert(a_sil, MECHANIC_SILENCE_LIKE_CPP as i32);

        let a_int = AppliedAuraRef::new(SPELL_MECH_INTERRUPT_MASK_IMMUNE, player_guid, 1, 1);
        auras
            .applied_aura_types
            .entry(aura_types::SPELL_AURA_MECHANIC_IMMUNITY_MASK)
            .or_default()
            .push(a_int);
        auras
            .applied_aura_misc_values
            .insert(a_int, (1_u32 << (MECHANIC_INTERRUPT_LIKE_CPP - 1)) as i32);

        let a_root = AppliedAuraRef::new(SPELL_MECH_ROOT_IMMUNE, player_guid, 2, 1);
        auras
            .applied_aura_types
            .entry(aura_types::SPELL_AURA_MECHANIC_IMMUNITY)
            .or_default()
            .push(a_root);
        auras
            .applied_aura_misc_values
            .insert(a_root, MECHANIC_ROOT_LIKE_CPP as i32);
    }

    let expected_mask =
        (1_u32 << MECHANIC_SILENCE_LIKE_CPP) | (1_u32 << MECHANIC_INTERRUPT_LIKE_CPP);
    let meta = SpellCastMetadata::default();

    // 1. Timed cast of silence-interruptible spell emits CAST_FLAG_IMMUNITY with SILENCE | INTERRUPT only.
    let (data_timed, flags_timed) = player_cast_publication_like_cpp(
        &session,
        &s1,
        &meta,
        PlayerCastPublicationPhaseLikeCpp::Start { timed: true },
    );
    assert_ne!(flags_timed & CAST_FLAG_IMMUNITY_LIKE_CPP, 0);
    assert_eq!(data_timed.immunities.school, 0);
    assert_eq!(data_timed.immunities.value, expected_mask);

    // 2. Instant cast (`timed: false`) omits CAST_FLAG_IMMUNITY.
    let (data_instant, flags_instant) = player_cast_publication_like_cpp(
        &session,
        &s1,
        &meta,
        PlayerCastPublicationPhaseLikeCpp::Start { timed: false },
    );
    assert_eq!(flags_instant & CAST_FLAG_IMMUNITY_LIKE_CPP, 0);
    assert_eq!(data_instant.immunities.value, 0);

    // 3. Non-interruptible spell omits CAST_FLAG_IMMUNITY.
    let (data_non_int, flags_non_int) = player_cast_publication_like_cpp(
        &session,
        &s2,
        &meta,
        PlayerCastPublicationPhaseLikeCpp::Start { timed: true },
    );
    assert_eq!(flags_non_int & CAST_FLAG_IMMUNITY_LIKE_CPP, 0);
    assert_eq!(data_non_int.immunities.value, 0);

    // 4. SPELL_ATTR7_NO_UI_NOT_INTERRUPTIBLE still satisfies CanBeInterrupted -> sets mask.
    let (data_attr7, flags_attr7) = player_cast_publication_like_cpp(
        &session,
        &s3,
        &meta,
        PlayerCastPublicationPhaseLikeCpp::Start { timed: true },
    );
    assert_ne!(flags_attr7 & CAST_FLAG_IMMUNITY_LIKE_CPP, 0);
    assert_eq!(data_attr7.immunities.value, expected_mask);

    // 5. End-to-end channeled cast emits SMSG_SPELL_CHANNEL_START with interrupt_immunities.immunities == expected_mask.
    let _ = drain_opcodes(&send_rx);
    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 174_001);
    let spawn_catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    let cast_id =
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 0, 0, 0, SPELL_CHANNELED_SILENCE, 1);
    let chan_meta = SpellCastMetadata {
        from_client: true,
        client_cast_id: Some(cast_id),
        ..SpellCastMetadata::default()
    };
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &guid_gen,
        &spawn_catalogs,
        SPELL_CHANNELED_SILENCE as i32,
        player_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        chan_meta,
    )
    .await
    .expect("channeled spell executes");

    let frames = drain_opcodes(&send_rx);
    let (_, raw_channel) = frames
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::SpellChannelStart as u16)
        .expect("SMSG_SPELL_CHANNEL_START emitted");
    let mut pkt = WorldPacket::from_bytes(&raw_channel[2..]);
    let _cg = pkt.read_packed_guid().unwrap();
    let sid = pkt.read_int32().unwrap();
    let _v1 = pkt.read_uint32().unwrap();
    let _dur = pkt.read_uint32().unwrap();
    let has_imm = pkt.read_bit().unwrap();
    let _has_heal = pkt.read_bit().unwrap();
    assert_eq!(sid, SPELL_CHANNELED_SILENCE as i32);
    assert!(has_imm, "channel start must carry InterruptImmunities bit");
    let school_imm = pkt.read_int32().unwrap();
    let mech_imm = pkt.read_int32().unwrap();
    assert_eq!(school_imm, 0);
    assert_eq!(mech_imm as u32, expected_mask);

    // 6. Adding SPELL_AURA_PREVENT_INTERRUPT (203) matching s1 suppresses CanBeInterrupted -> value == 0.
    {
        let mut guard = manager.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let player = map.get_typed_player_mut(player_guid).unwrap();
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                10,
                SPELL_PREVENT_INTERRUPT_BUFF as i32,
                player_guid,
            ));
    }
    let (data_prevented, flags_prevented) = player_cast_publication_like_cpp(
        &session,
        &s1,
        &meta,
        PlayerCastPublicationPhaseLikeCpp::Start { timed: true },
    );
    assert_eq!(flags_prevented & CAST_FLAG_IMMUNITY_LIKE_CPP, 0);
    assert_eq!(data_prevented.immunities.value, 0);
}

#[tokio::test]
async fn death_knight_rune_list_reports_start_and_post_debit_or_activate_counts() {
    const SPELL_RUNE_STRIKE_COST: u32 = 174_101;
    const SPELL_BLOOD_TAP_ACTIVATE: u32 = 174_102;

    let rune_cost = vec![SpellPowerCostInfoLikeCpp {
        order_index: 0,
        power_type: PowerType::Runes as i8,
        mana_cost: 2,
        mana_cost_per_level: 0,
        mana_per_second: 0,
        power_cost_pct: 0.0,
        power_cost_max_pct: 0.0,
        power_pct_per_second: 0.0,
        required_aura_spell_id: 0,
        optional_cost: 0,
    }];

    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_RUNE_STRIKE_COST, 0),
        (SPELL_BLOOD_TAP_ACTIVATE, 0),
    ]);
    base.insert(
        SPELL_RUNE_STRIKE_COST as i32,
        spell_info(
            SPELL_RUNE_STRIKE_COST as i32,
            spell_effect_types::SPELL_EFFECT_HEAL,
            0,
            10,
            0,
            [0; 4],
            rune_cost,
        ),
    );
    base.insert(
        SPELL_BLOOD_TAP_ACTIVATE as i32,
        spell_info(
            SPELL_BLOOD_TAP_ACTIVATE as i32,
            spell_effect_types::SPELL_EFFECT_ACTIVATE_RUNE,
            0,
            1,
            0,
            [0; 4],
            Vec::new(),
        ),
    );
    let spell_store = Arc::new(base);
    let class_options = Arc::new(SpellClassOptionsStore::from_entries([]));
    let player_guid = ObjectGuid::create_player(0, 17402);
    let (mut session, send_rx, manager, _reg) = setup_session_with_player(
        17402,
        player_guid,
        CLASS_DEATH_KNIGHT_LIKE_CPP,
        spell_store,
        None,
        class_options,
        None,
        None,
    );

    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 174_000);
    let spawn_catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    let parse_spell_go_flags_and_runes = |raw: &[u8]| -> (u32, Option<(u8, u8, Vec<u8>)>) {
        let mut p = WorldPacket::from_bytes(&raw[2..]);
        let _caster = p.read_packed_guid().unwrap();
        let _caster_unit = p.read_packed_guid().unwrap();
        let _cast_id = p.read_packed_guid().unwrap();
        let _orig_cast_id = p.read_packed_guid().unwrap();
        let _spell_id = p.read_int32().unwrap();
        let _vis1 = p.read_uint32().unwrap();
        let cast_flags = p.read_uint32().unwrap();
        let _cast_flags_ex = p.read_uint32().unwrap();
        let _cast_time = p.read_uint32().unwrap();
        let _travel = p.read_uint32().unwrap();
        let _pitch = p.read_float().unwrap();
        let _dest_idx = p.read_uint8().unwrap();
        let _imm_school = p.read_uint32().unwrap();
        let _imm_val = p.read_uint32().unwrap();
        let _heal_pts = p.read_uint32().unwrap();
        let _heal_type = p.read_uint8().unwrap();
        let _heal_beacon = p.read_packed_guid().unwrap();

        let hit_count = p.read_bits(16).unwrap();
        let miss_count = p.read_bits(16).unwrap();
        let _miss_status_count = p.read_bits(16).unwrap();
        let rem_power_count = p.read_bits(9).unwrap();
        let has_runes = p.read_bit().unwrap();
        let _target_pts = p.read_bits(16).unwrap();
        let _has_ammo_disp = p.read_bit().unwrap();
        let _has_ammo_inv = p.read_bit().unwrap();

        // Skip empty SpellTargetData (flags:28, 4 bool bits, name_len:7 + 2 packed guids).
        let _t_flags = p.read_bits(28).unwrap();
        let _t_src = p.read_bit().unwrap();
        let _t_dst = p.read_bit().unwrap();
        let _t_ori = p.read_bit().unwrap();
        let _t_map = p.read_bit().unwrap();
        let _t_name = p.read_bits(7).unwrap();
        let _t_unit = p.read_packed_guid().unwrap();
        let _t_item = p.read_packed_guid().unwrap();

        for _ in 0..hit_count {
            let _ = p.read_packed_guid().unwrap();
        }
        assert_eq!(miss_count, 0);
        for _ in 0..rem_power_count {
            let _amt = p.read_int32().unwrap();
            let _pt = p.read_int8().unwrap();
        }
        let runes = if has_runes {
            let start = p.read_uint8().unwrap();
            let count = p.read_uint8().unwrap();
            let cd_len = p.read_uint32().unwrap() as usize;
            let mut cds = Vec::with_capacity(cd_len);
            for _ in 0..cd_len {
                cds.push(p.read_uint8().unwrap());
            }
            Some((start, count, cds))
        } else {
            None
        };
        (cast_flags, runes)
    };

    // Cast 1: Spend 2 runes (6 -> 4 => start 0x3F, count 0x0F).
    let res_rev = SessionHubHostLikeCpp::core(&session)
        .player_handle_like_cpp
        .and_then(|h| {
            manager
                .lock()
                .unwrap()
                .player_active_residence_revision_like_cpp(h)
        })
        .map(|(_, rev)| rev);
    let _ = drain_opcodes(&send_rx);
    let cast1 =
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 0, 0, 0, SPELL_RUNE_STRIKE_COST, 1);
    let meta1 = SpellCastMetadata {
        from_client: true,
        client_cast_id: Some(cast1),
        prepared_residence_revision: res_rev,
        ..SpellCastMetadata::default()
    };
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &guid_gen,
        &spawn_catalogs,
        SPELL_RUNE_STRIKE_COST as i32,
        player_guid,
        cast1,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        meta1,
    )
    .await
    .expect("DK rune cost spell executes");

    let frames1 = drain_opcodes(&send_rx);
    let (_, raw_go1) = frames1
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .expect("SMSG_SPELL_GO emitted for rune debit");
    let (flags1, runes1) = parse_spell_go_flags_and_runes(raw_go1);
    assert_ne!(flags1 & CAST_FLAG_RUNE_LIST_LIKE_CPP, 0);
    assert_ne!(flags1 & CAST_FLAG_NO_GCD_LIKE_CPP, 0);
    assert_eq!(runes1, Some((0x3F, 0x0F, Vec::new())));

    let runes_after_debit = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .get_power(PowerType::Runes);
    assert_eq!(runes_after_debit, 4);

    // Cast 2: SPELL_EFFECT_ACTIVATE_RUNE restores 1 rune at launch before SendSpellGo (4 -> 5 => start 0x0F, count 0x1F).
    let cast2 =
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 0, 0, 0, SPELL_BLOOD_TAP_ACTIVATE, 2);
    let meta2 = SpellCastMetadata {
        from_client: true,
        client_cast_id: Some(cast2),
        prepared_residence_revision: res_rev,
        ..SpellCastMetadata::default()
    };
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &guid_gen,
        &spawn_catalogs,
        SPELL_BLOOD_TAP_ACTIVATE as i32,
        player_guid,
        cast2,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        meta2,
    )
    .await
    .expect("DK activate rune spell executes");

    let frames2 = drain_opcodes(&send_rx);
    let (_, raw_go2) = frames2
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .expect("SMSG_SPELL_GO emitted for activate rune");
    let (flags2, runes2) = parse_spell_go_flags_and_runes(raw_go2);
    assert_ne!(flags2 & CAST_FLAG_RUNE_LIST_LIKE_CPP, 0);
    assert_eq!(runes2, Some((0x0F, 0x1F, Vec::new())));

    let runes_after_activate = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .get_power(PowerType::Runes);
    assert_eq!(
        runes_after_activate, 5,
        "EffectActivateRune must apply once at launch and not double-apply post-Go"
    );
}

#[test]
fn ability_ignore_aurastate_enables_ice_lance_frozen_triple_and_caster_aura_state() {
    const FINGERS_OF_FROST_AURA: u32 = 44_544;
    const UNRELATED_IGNORE_AURA: u32 = 174_201;
    const SPELL_REQUIRES_CASTER_FROZEN: u32 = 174_202;

    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store([
        (ICE_LANCE_SPELL_ID_LIKE_CPP, 0),
        (FINGERS_OF_FROST_AURA, 0),
        (UNRELATED_IGNORE_AURA, 0),
        (SPELL_REQUIRES_CASTER_FROZEN, 0),
    ]);
    base.insert(
        ICE_LANCE_SPELL_ID_LIKE_CPP as i32,
        spell_info(
            ICE_LANCE_SPELL_ID_LIKE_CPP as i32,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            100,
            0,
            [0; 4],
            Vec::new(),
        ),
    );
    base.insert(
        FINGERS_OF_FROST_AURA as i32,
        spell_info(
            FINGERS_OF_FROST_AURA as i32,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_ABILITY_IGNORE_AURASTATE,
            0,
            0,
            [0x0002_0000, 0, 0, 0],
            Vec::new(),
        ),
    );
    base.insert(
        UNRELATED_IGNORE_AURA as i32,
        spell_info(
            UNRELATED_IGNORE_AURA as i32,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_ABILITY_IGNORE_AURASTATE,
            0,
            0,
            [0x0000_0001, 0, 0, 0],
            Vec::new(),
        ),
    );
    base.insert(
        SPELL_REQUIRES_CASTER_FROZEN as i32,
        spell_info(
            SPELL_REQUIRES_CASTER_FROZEN as i32,
            spell_effect_types::SPELL_EFFECT_DUMMY,
            0,
            0,
            0,
            [0; 4],
            Vec::new(),
        ),
    );

    let ice_misc_entries = vec![SpellMiscEntry {
        id: 1,
        spell_id: ICE_LANCE_SPELL_ID_LIKE_CPP,
        school_mask: 0x10, // Frost
        ..Default::default()
    }];
    let ice_misc_store = Arc::new(SpellMiscStore::from_entries(ice_misc_entries.clone()));
    let spell_store = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries(ice_misc_entries),
            SpellEffectDb2Store::from_entries([
                db2_eff(
                    1,
                    ICE_LANCE_SPELL_ID_LIKE_CPP,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    0,
                    100,
                    [0, 0],
                    [0; 4],
                ),
                db2_eff(
                    2,
                    FINGERS_OF_FROST_AURA,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_ABILITY_IGNORE_AURASTATE,
                    0,
                    [0, 0],
                    [0x0002_0000, 0, 0, 0],
                ),
                db2_eff(
                    3,
                    UNRELATED_IGNORE_AURA,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_ABILITY_IGNORE_AURASTATE,
                    0,
                    [0, 0],
                    [0x0000_0001, 0, 0, 0],
                ),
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

    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: ICE_LANCE_SPELL_ID_LIKE_CPP as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE_LIKE_CPP,
            spell_class_mask: [0x0002_0000, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: FINGERS_OF_FROST_AURA as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE_LIKE_CPP,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: UNRELATED_IGNORE_AURA as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE_LIKE_CPP,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 4,
            spell_id: SPELL_REQUIRES_CASTER_FROZEN as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE_LIKE_CPP,
            spell_class_mask: [0x0002_0000, 0, 0, 0],
        },
    ]));
    let restrictions = Arc::new(SpellAuraRestrictionsStore::from_entries([
        SpellAuraRestrictionsEntry {
            id: 1,
            difficulty_id: 0,
            caster_aura_state: wow_entities::AURA_STATE_FROZEN,
            target_aura_state: 0,
            exclude_caster_aura_state: 0,
            exclude_target_aura_state: 0,
            caster_aura_spell: 0,
            target_aura_spell: 0,
            exclude_caster_aura_spell: 0,
            exclude_target_aura_spell: 0,
            spell_id: SPELL_REQUIRES_CASTER_FROZEN,
        },
    ]));

    let player_guid = ObjectGuid::create_player(0, 17403);
    let target_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 2001, 17403);
    let (session, _send_rx, manager, _reg) = setup_session_with_player(
        17403,
        player_guid,
        CLASS_MAGE_LIKE_CPP,
        spell_store,
        Some(ice_misc_store),
        class_options,
        Some(restrictions),
        None,
    );
    {
        let mut guard = manager.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let dummy = spawn_creature(target_guid, 10_000, 10_000);
        map.insert_map_object_record(MapObjectRecord::new_creature(dummy).unwrap())
            .unwrap();
    }

    // 1. Unfrozen target + no Fingers of Frost -> 1x base damage (100), caster aura state gate fails.
    let base_dmg = represented_spell_damage_bonus_done_like_cpp(
        &session,
        ICE_LANCE_SPELL_ID_LIKE_CPP as i32,
        0,
        player_guid,
        target_guid,
        0.0,
        0.0,
        100,
    );
    assert_eq!(base_dmg, 100);
    {
        let (spell_state, hub) = session.split_spell_state_ref();
        assert!(
            !spell_state.represented_login_passive_spell_cast_gate_like_cpp(
                hub,
                SPELL_REQUIRES_CASTER_FROZEN as i32
            )
        );
    }

    // 2. Non-matching mask SPELL_AURA_ABILITY_IGNORE_AURASTATE does NOT trigger 3x or bypass gate.
    {
        let mut guard = manager.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let player = map.get_typed_player_mut(player_guid).unwrap();
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                0,
                UNRELATED_IGNORE_AURA as i32,
                player_guid,
            ));
    }
    let mismatched_dmg = represented_spell_damage_bonus_done_like_cpp(
        &session,
        ICE_LANCE_SPELL_ID_LIKE_CPP as i32,
        0,
        player_guid,
        target_guid,
        0.0,
        0.0,
        100,
    );
    assert_eq!(mismatched_dmg, 100);

    // 3. Matching Fingers of Frost aura -> Ice Lance deals 3x (300) on unfrozen target & gate passes!
    {
        let mut guard = manager.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let player = map.get_typed_player_mut(player_guid).unwrap();
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                1,
                FINGERS_OF_FROST_AURA as i32,
                player_guid,
            ));
    }
    let fof_dmg = represented_spell_damage_bonus_done_like_cpp(
        &session,
        ICE_LANCE_SPELL_ID_LIKE_CPP as i32,
        0,
        player_guid,
        target_guid,
        0.0,
        0.0,
        100,
    );
    assert_eq!(fof_dmg, 300);
    {
        let (spell_state, hub) = session.split_spell_state_ref();
        assert!(
            spell_state.represented_login_passive_spell_cast_gate_like_cpp(
                hub,
                SPELL_REQUIRES_CASTER_FROZEN as i32
            )
        );
    }
}

#[tokio::test]
async fn warlock_felhunter_shadow_bite_scales_thirty_pct_per_owner_dot() {
    const SPELL_SHADOW_BITE: u32 = 54_049;
    const SPELL_OTHER_PET_BITE: u32 = 54_099;
    const SPELL_CORRUPTION: u32 = 172;
    const SPELL_AGONY_PCT: u32 = 174_301;
    const SPELL_NON_DOT_SLOW: u32 = 174_302;

    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_SHADOW_BITE, 0),
        (SPELL_OTHER_PET_BITE, 0),
        (SPELL_CORRUPTION, 0),
        (SPELL_AGONY_PCT, 0),
        (SPELL_NON_DOT_SLOW, 0),
    ]);
    base.insert(
        SPELL_SHADOW_BITE as i32,
        spell_info(
            SPELL_SHADOW_BITE as i32,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            100,
            0,
            [0; 4],
            Vec::new(),
        ),
    );
    base.insert(
        SPELL_OTHER_PET_BITE as i32,
        spell_info(
            SPELL_OTHER_PET_BITE as i32,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            100,
            0,
            [0; 4],
            Vec::new(),
        ),
    );
    base.insert(
        SPELL_CORRUPTION as i32,
        spell_info(
            SPELL_CORRUPTION as i32,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_PERIODIC_DAMAGE,
            25,
            0,
            [0; 4],
            Vec::new(),
        ),
    );
    base.insert(
        SPELL_AGONY_PCT as i32,
        spell_info(
            SPELL_AGONY_PCT as i32,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT,
            5,
            0,
            [0; 4],
            Vec::new(),
        ),
    );
    base.insert(
        SPELL_NON_DOT_SLOW as i32,
        spell_info(
            SPELL_NON_DOT_SLOW as i32,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_MOD_DECREASE_SPEED,
            -50,
            0,
            [0; 4],
            Vec::new(),
        ),
    );

    let spell_store = Arc::new(base);
    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_SHADOW_BITE as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_WARLOCK_LIKE_CPP,
            spell_class_mask: [0, 0x0040_0000, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_OTHER_PET_BITE as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_WARLOCK_LIKE_CPP,
            spell_class_mask: [0x0000_0001, 0, 0, 0],
        },
    ]));

    let owner_guid = ObjectGuid::create_player(0, 17404);
    let other_warlock_guid = ObjectGuid::create_player(0, 17499);
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 0, 0, 0, 417, 17404);
    let target_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 2001, 17404);

    let (mut session, _send_rx, manager, _reg) = setup_session_with_player(
        17404,
        owner_guid,
        CLASS_WARLOCK_LIKE_CPP,
        spell_store,
        None,
        class_options,
        None,
        None,
    );

    {
        let mut guard = manager.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();

        let mut pet = Pet::new(owner_guid, PetType::Summon);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(pet_guid);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .set_map(0, 0)
            .unwrap();
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .add_to_world();
        pet.creature_mut()
            .unit_mut()
            .set_death_state(DeathState::Alive);
        pet.creature_mut().unit_mut().set_level(80);
        pet.creature_mut().unit_mut().set_max_health(4_000);
        pet.creature_mut().unit_mut().set_health(4_000);
        pet.creature_mut()
            .unit_mut()
            .set_max_power(PowerType::Mana, 2_000);
        pet.creature_mut()
            .unit_mut()
            .set_power(PowerType::Mana, 2_000);
        pet.add_spell(
            SPELL_SHADOW_BITE,
            ActiveState::Enabled,
            PetSpellState::Unchanged,
            PetSpellType::Normal,
        );
        pet.add_spell(
            SPELL_OTHER_PET_BITE,
            ActiveState::Enabled,
            PetSpellState::Unchanged,
            PetSpellType::Normal,
        );
        pet.creature_mut().set_react_state(ReactState::Defensive);
        pet.creature_mut()
            .unit_mut()
            .subsystems_mut()
            .control
            .charm_info = Some(CharmInfoState::default());
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_pet(pet).unwrap())
            .unwrap();
        map.get_typed_player_mut(owner_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .control
            .set_pet_guid(pet_guid);

        let mut enemy = spawn_creature(target_guid, 10_000, 10_000);
        // Apply 1 DoT by a DIFFERENT caster — must NOT boost Shadow Bite.
        let other_dot = AppliedAuraRef::new(SPELL_CORRUPTION, other_warlock_guid, 0, 1);
        enemy
            .unit_mut()
            .subsystems_mut()
            .auras
            .applied_aura_types
            .entry(aura_types::SPELL_AURA_PERIODIC_DAMAGE)
            .or_default()
            .push(other_dot);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(enemy).unwrap())
            .unwrap();
    }

    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    async fn dispatch_pet_cast(
        session: &mut WorldSession,
        catalogs: &SessionHandlerCatalogsLikeCpp,
        pet_guid: ObjectGuid,
        target_guid: ObjectGuid,
        spell_id: u32,
        seq: i64,
    ) {
        let entry = registered_handler_entries_like_cpp()
            .find(|e| e.opcode == ClientOpcodes::PetCastSpell)
            .expect("CMSG_PET_CAST_SPELL registered");
        let cid = ObjectGuid::create_world_object(HighGuid::Cast, 0, 0, 0, 0, spell_id, seq);
        let pkt = build_pet_cast_spell_wire(pet_guid, cid, spell_id as i32, target_guid);
        (entry.handler)(session, catalogs, pkt).await;
    }

    // Case 1: 0 owner DoTs (only another warlock's DoT) -> exact base 100 damage.
    dispatch_pet_cast(
        &mut session,
        &catalogs,
        pet_guid,
        target_guid,
        SPELL_SHADOW_BITE,
        1,
    )
    .await;
    let hp_after_1 = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(target_guid)
        .unwrap()
        .current_health();
    assert_eq!(10_000 - hp_after_1, 100);

    // Add 2 owner DoTs (1 applied PERIODIC_DAMAGE + 1 runtime PERIODIC_DAMAGE_PERCENT)
    // plus 1 non-DoT slow aura by owner.
    {
        let mut guard = manager.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let _ = map.with_creature_mut_like_cpp(target_guid, |enemy| {
            let auras = &mut enemy.unit_mut().subsystems_mut().auras;
            let dot1 = AppliedAuraRef::new(SPELL_CORRUPTION, owner_guid, 1, 1);
            auras
                .applied_aura_types
                .entry(aura_types::SPELL_AURA_PERIODIC_DAMAGE)
                .or_default()
                .push(dot1);
            // Same (slot=1, SPELL_CORRUPTION) in runtime_applications proves no double-count!
            auras.insert_runtime_application_like_cpp(runtime_aura(
                1,
                SPELL_CORRUPTION as i32,
                owner_guid,
            ));
            // Second distinct owner DoT (PERIODIC_DAMAGE_PERCENT) via runtime_applications.
            auras.insert_runtime_application_like_cpp(runtime_aura(
                2,
                SPELL_AGONY_PCT as i32,
                owner_guid,
            ));
            // Non-DoT aura by owner — must NOT count.
            auras.insert_runtime_application_like_cpp(runtime_aura(
                3,
                SPELL_NON_DOT_SLOW as i32,
                owner_guid,
            ));
        });
    }

    // Case 2: 2 owner DoTs -> +60% -> exact 160 damage.
    dispatch_pet_cast(
        &mut session,
        &catalogs,
        pet_guid,
        target_guid,
        SPELL_SHADOW_BITE,
        2,
    )
    .await;
    let hp_after_2 = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(target_guid)
        .unwrap()
        .current_health();
    assert_eq!(hp_after_1 - hp_after_2, 160);

    // Case 3: Non-Shadow-Bite pet spell under same 2 DoTs -> unscaled 100 damage.
    dispatch_pet_cast(
        &mut session,
        &catalogs,
        pet_guid,
        target_guid,
        SPELL_OTHER_PET_BITE,
        3,
    )
    .await;
    let hp_after_3 = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(target_guid)
        .unwrap()
        .current_health();
    assert_eq!(hp_after_2 - hp_after_3, 100);
}
