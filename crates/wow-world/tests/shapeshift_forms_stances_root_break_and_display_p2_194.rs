// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.194 integration tests:
//! - Live cast-time `SpellInfo::CheckShapeshift` (`NotShapeshift` / `OnlyShapeshift`),
//!   `SPELL_ATTR0_ONLY_STEALTHED` (`OnlyStealthed`), and `SPELL_AURA_MOD_IGNORE_SHAPESHIFT` (`275`).
//! - Complete `AuraEffect::HandleAuraModShapeshift` (`36`): mutual exclusion, Druid
//!   `Unit::RemoveAurasByShapeShift` (`MECHANIC_ROOT | MECHANIC_SNARE` excluding
//!   `SPELL_ATTR0_CU_AURA_CC`), Polymorph break, Druid shift-out root/snare break, and
//!   `SpellAuraInterruptFlags::SHAPESHIFTING` (`0x8000`) on non-Stance forms.
//! - Warrior Stance Mastery (`12678`) + Tactical Mastery (`12677`) rage retention cap,
//!   Druid Bear/Dire Bear (`5 | 8`) + Cat (`1`) display power & Furor (`17061`) handling.
//! - Form display morph (`Unit::GetModelForForm` Alliance/Horde/Glyphs), `UpdateObject`
//!   VALUES broadcast to self + visible peer, and `SMSG_MOVE_SET_COLLISION_HEIGHT`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{
    DeathState, PowerType, ServerOpcodes, SpellAuraInterruptFlags, SpellCastResult,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{attributes, aura_types, shapeshift_form_flags, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesStore, SpellClassOptionsEntry, SpellClassOptionsStore, SpellCooldownsStore,
    SpellEffectDb2Entry, SpellEffectDb2Store, SpellEffectInfo, SpellInfo, SpellInterruptsEntry,
    SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
    SpellPowerStore, SpellShapeshiftEntry, SpellShapeshiftFormEntry, SpellShapeshiftFormStore,
    SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraRef, Player, RepresentedAuraEffectAmountLikeCpp,
    SpellCastMetadata, TRIGGERED_FULL_MASK_LIKE_CPP,
};
use wow_map::{ManagedMapKind, MapKey};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, SharedCanonicalMapManager, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{DurableCreatureRuntimeCommandsLikeCpp, SessionCommand};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    AuraHostLikeCpp, check_client_cast_prerequisites_like_cpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const CLASS_WARRIOR: u8 = 1;
const CLASS_DRUID: u8 = 11;
const RACE_NIGHT_ELF: u8 = 4;
const RACE_TAUREN: u8 = 6;
const NATIVE_DISPLAY: u32 = 54;

const FORM_CAT: u32 = 1;
const FORM_DIRE_BEAR: u32 = 8;
const FORM_GHOST_WOLF: u32 = 16;
const FORM_BATTLE_STANCE: u32 = 17;
const FORM_DEFENSIVE_STANCE: u32 = 18;

const DISPLAY_CAT_ALLIANCE: u32 = 892;
const DISPLAY_CAT_HORDE: u32 = 8_571;
const DISPLAY_BEAR_ALLIANCE: u32 = 2_281;
const DISPLAY_GHOST_WOLF_BASE: u32 = 1_236;

const SPELL_CAT_FORM: i32 = 768;
const SPELL_DIRE_BEAR_FORM: i32 = 9_634;
const SPELL_GHOST_WOLF: i32 = 2_645;
const SPELL_GLYPH_SPECTRAL_WOLF: i32 = 58_135;
const SPELL_BATTLE_STANCE: i32 = 2_457;
const SPELL_DEFENSIVE_STANCE: i32 = 71;
const SPELL_STANCE_MASTERY: i32 = 12_678;
const SPELL_TACTICAL_MASTERY_R3: i32 = 12_677;
const SPELL_FUROR_R5: i32 = 17_061;
const SPELL_CAT_ONLY_ABILITY: i32 = 91_601;
const SPELL_CASTER_ONLY_ABILITY: i32 = 91_602;
const SPELL_STEALTH_ONLY_ABILITY: i32 = 91_603;
const SPELL_STEALTH_AURA: i32 = 1_784;
const SPELL_IGNORE_SHAPESHIFT_BUFF: i32 = 91_604;
const SPELL_ROOT_DEBUFF: i32 = 339;
const SPELL_SNARE_DEBUFF: i32 = 116;
const SPELL_STUN_SNARE_CC: i32 = 91_605;
const SPELL_POLYMORPH: i32 = 118;
const SPELL_SHIFT_BREAKABLE_BUFF: i32 = 91_606;

const MECHANIC_ROOT: i32 = 7;
const MECHANIC_SNARE: i32 = 11;
const MECHANIC_POLYMORPH: i32 = 17;

struct P2194Stores {
    spell: Arc<SpellStore>,
    forms: Arc<SpellShapeshiftFormStore>,
    class_opts: Arc<SpellClassOptionsStore>,
}

fn spawn_player(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    pos: Position,
    race: u8,
    class: u8,
) -> wow_map::PlayerHandle {
    let mut player = Player::new(Some(1), false);
    let u = player.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(80);
    u.set_race(race);
    u.set_class(class);
    u.set_display_id(NATIVE_DISPLAY, true);
    u.set_max_health(10_000);
    u.set_health(10_000);
    u.set_power_index(PowerType::Mana, Some(0));
    u.set_power_index(PowerType::Rage, Some(1));
    u.set_power_index(PowerType::Energy, Some(2));
    u.set_max_power(PowerType::Mana, 5_000);
    u.set_power(PowerType::Mana, 5_000);
    u.set_max_power(PowerType::Rage, 1_000);
    u.set_power(PowerType::Rage, 0);
    u.set_max_power(PowerType::Energy, 100);
    u.set_power(PowerType::Energy, 80);
    u.set_death_state(DeathState::Alive);
    u.set_faction(1);
    u.world_mut().object_mut().add_to_world();
    let mut guard = canonical.lock().unwrap();
    let handle = guard
        .install_detached_player_like_cpp(Box::new(player))
        .unwrap();
    guard
        .attach_player_like_cpp(handle, MapKey::new(0, 0), pos)
        .unwrap();
    handle
}

fn insert_aura(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    slot: u8,
    spell_id: i32,
    is_positive: bool,
    aura_type: Option<i32>,
    interrupt_flags: u32,
    amount: i32,
) {
    let mut guard = canonical.lock().unwrap();
    let unit = guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(guid)
        .unwrap()
        .unit_mut();
    let flags = if is_positive { 0x0104 } else { 0x0014 };
    let auras = &mut unit.subsystems_mut().auras;
    auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid: guid,
        slot,
        duration_total: 30_000,
        duration_remaining: 30_000,
        stack_count: 1,
        aura_flags: flags,
        effect_mask: 0x01,
        aura_interrupt_flags: interrupt_flags,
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
    });
    if let Some(at) = aura_type {
        let applied = AppliedAuraRef::new(spell_id as u32, guid, slot, 0x01);
        auras.register_applied_aura(applied, None, interrupt_flags, 0);
        auras
            .applied_aura_types
            .entry(at)
            .or_default()
            .push(applied);
        auras.applied_aura_amounts.insert(applied, amount);
    }
    auras.set_visible(slot, AuraRef::new(spell_id as u32, guid));
}

#[allow(clippy::too_many_arguments)]
fn mk_eff(
    idx: u32,
    effect: u32,
    aura: i32,
    bp: i32,
    m1: i32,
    mech: i32,
    class_mask: [u32; 4],
) -> SpellEffectInfo {
    SpellEffectInfo {
        effect_index: idx,
        effect,
        effect_aura: aura,
        effect_base_points: bp,
        effect_mechanic: mech,
        effect_amplitude: 0.0,
        effect_die_sides: 0,
        effect_bonus_coefficient_from_ap: 0.0,
        effect_spell_class_mask: class_mask,
        effect_misc_value_1: m1,
        effect_misc_value_2: 0,
        effect_trigger_spell: 0,
        effect_radius_index_1: 0,
        position_facing: 0.0,
        chain_targets: 0,
        implicit_target_1: 0,
        implicit_target_2: 0,
        polarity_metadata: None,
    }
}

fn mk_spell(id: i32, effects: Vec<SpellEffectInfo>) -> SpellInfo {
    let first_eff = effects.first().map_or(0, |e| e.effect);
    let first_bp = effects.first().map_or(0, |e| e.effect_base_points);
    let first_aura = effects.first().map(|e| e.effect_aura).filter(|&a| a != 0);
    SpellInfo {
        spell_id: id,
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

fn mk_db2_eff(id: u32, sid: i32, e: &SpellEffectInfo) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id: sid as u32,
        difficulty_id: 0,
        effect_index: e.effect_index as i32,
        effect: e.effect,
        effect_aura: e.effect_aura as i16,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura_period: 0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_item_type: 0,
        effect_mechanic: e.effect_mechanic,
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
        effect_base_points: e.effect_base_points,
        effect_die_sides: 0,
        effect_misc_value: [e.effect_misc_value_1, e.effect_misc_value_2],
        effect_radius_index: [0, 0],
        effect_spell_class_mask: e.effect_spell_class_mask,
        implicit_target: [0, 0],
    }
}

fn build_stores() -> P2194Stores {
    let spells = vec![
        mk_spell(
            SPELL_CAT_FORM,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_SHAPESHIFT,
                0,
                FORM_CAT as i32,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_DIRE_BEAR_FORM,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_SHAPESHIFT,
                0,
                FORM_DIRE_BEAR as i32,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_GHOST_WOLF,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_SHAPESHIFT,
                0,
                FORM_GHOST_WOLF as i32,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_GLYPH_SPECTRAL_WOLF,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_DUMMY,
                0,
                0,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_BATTLE_STANCE,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_SHAPESHIFT,
                0,
                FORM_BATTLE_STANCE as i32,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_DEFENSIVE_STANCE,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_SHAPESHIFT,
                0,
                FORM_DEFENSIVE_STANCE as i32,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_STANCE_MASTERY,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_DUMMY,
                10,
                0,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_TACTICAL_MASTERY_R3,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_DUMMY,
                15,
                0,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_FUROR_R5,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_DUMMY,
                100,
                0,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_CAT_ONLY_ABILITY,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_DUMMY,
                0,
                0,
                0,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_CASTER_ONLY_ABILITY,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_DUMMY,
                0,
                0,
                0,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_STEALTH_ONLY_ABILITY,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_DUMMY,
                0,
                0,
                0,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_STEALTH_AURA,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_STEALTH,
                0,
                0,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_IGNORE_SHAPESHIFT_BUFF,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_IGNORE_SHAPESHIFT,
                0,
                0,
                0,
                [0x01, 0, 0, 0],
            )],
        ),
        mk_spell(
            SPELL_ROOT_DEBUFF,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_ROOT,
                0,
                0,
                MECHANIC_ROOT,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_SNARE_DEBUFF,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_DECREASE_SPEED,
                -50,
                0,
                MECHANIC_SNARE,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_STUN_SNARE_CC,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_STUN,
                0,
                0,
                MECHANIC_SNARE,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_POLYMORPH,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_TRANSFORM,
                0,
                856,
                MECHANIC_POLYMORPH,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_SHIFT_BREAKABLE_BUFF,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_DUMMY,
                0,
                0,
                0,
                [0; 4],
            )],
        ),
    ];

    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
        spells.iter().map(|s| (s.spell_id as u32, 0u8)),
    );
    let mut db2_effects = Vec::new();
    let mut eid = 1u32;
    for s in spells {
        for e in &s.effects {
            db2_effects.push(mk_db2_eff(eid, s.spell_id, e));
            eid += 1;
        }
        base.insert(s.spell_id, s);
    }

    let mut not_shifted_attrs = [0i32; 15];
    not_shifted_attrs[0] = attributes::SPELL_ATTR0_NOT_SHAPESHIFTED as i32;
    let mut only_stealthed_attrs = [0i32; 15];
    only_stealthed_attrs[0] = attributes::SPELL_ATTR0_ONLY_STEALTHED as i32;
    let misc_entries = vec![
        SpellMiscEntry {
            id: 1,
            spell_id: SPELL_CASTER_ONLY_ABILITY as u32,
            attributes: not_shifted_attrs,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 2,
            spell_id: SPELL_STEALTH_ONLY_ABILITY as u32,
            attributes: only_stealthed_attrs,
            ..Default::default()
        },
    ];
    let shapeshift_entries = vec![
        SpellShapeshiftEntry {
            id: 1,
            spell_id: SPELL_CAT_ONLY_ABILITY,
            shapeshift_mask: [1i32 << (FORM_CAT - 1), 0],
            shapeshift_exclude: [0, 0],
            stance_bar_order: 0,
        },
        SpellShapeshiftEntry {
            id: 2,
            spell_id: SPELL_STEALTH_ONLY_ABILITY,
            shapeshift_mask: [1i32 << (FORM_CAT - 1), 0],
            shapeshift_exclude: [0, 0],
            stance_bar_order: 0,
        },
    ];
    let interrupts = vec![SpellInterruptsEntry {
        id: 1,
        spell_id: SPELL_SHIFT_BREAKABLE_BUFF as u32,
        difficulty_id: 0,
        interrupt_flags: 0,
        aura_interrupt_flags: [SpellAuraInterruptFlags::SHAPESHIFTING.bits() as i32, 0],
        channel_interrupt_flags: [0, 0],
    }];

    let spell = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries(misc_entries),
            SpellEffectDb2Store::from_entries(db2_effects),
            SpellShapeshiftStore::from_entries(shapeshift_entries),
            SpellInterruptsStore::from_entries(interrupts),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));

    let mk_form = |id: u32, flags: i32, d0: u32, d1: u32| SpellShapeshiftFormEntry {
        id,
        name: String::new(),
        creature_type: 1,
        flags,
        attack_icon_file_id: 0,
        bonus_action_bar: 0,
        combat_round_time: 1_000,
        damage_variance: 0.0,
        mount_type_id: 0,
        creature_display_id: [d0, d1, 0, 0],
        preset_spell_id: [0; 8],
    };
    let forms = Arc::new(SpellShapeshiftFormStore::from_entries([
        mk_form(
            FORM_CAT,
            shapeshift_form_flags::CAN_ONLY_CAST_SHAPESHIFT_SPELLS,
            DISPLAY_CAT_ALLIANCE,
            DISPLAY_CAT_HORDE,
        ),
        mk_form(
            FORM_DIRE_BEAR,
            shapeshift_form_flags::CAN_ONLY_CAST_SHAPESHIFT_SPELLS,
            DISPLAY_BEAR_ALLIANCE,
            0,
        ),
        mk_form(FORM_GHOST_WOLF, 0, DISPLAY_GHOST_WOLF_BASE, 0),
        mk_form(FORM_BATTLE_STANCE, shapeshift_form_flags::STANCE, 0, 0),
        mk_form(FORM_DEFENSIVE_STANCE, shapeshift_form_flags::STANCE, 0, 0),
    ]));

    let class_opts = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_CAT_ONLY_ABILITY,
            modal_next_spell: 0,
            spell_class_set: 7,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_STEALTH_ONLY_ABILITY,
            modal_next_spell: 0,
            spell_class_set: 7,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: SPELL_IGNORE_SHAPESHIFT_BUFF,
            modal_next_spell: 0,
            spell_class_set: 7,
            spell_class_mask: [0x01, 0, 0, 0],
        },
    ]));

    P2194Stores {
        spell,
        forms,
        class_opts,
    }
}

fn build_session(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    stores: &P2194Stores,
    guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
    name: &str,
) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let (send_tx, send_rx) = flume::bounded(256);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        1,
        name.into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);
    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
    cat.spell_catalogs.spell_store = Some(Arc::clone(&stores.spell));
    cat.spell_catalogs.spell_shapeshift_form_store = Some(Arc::clone(&stores.forms));
    cat.spell_catalogs
        .set_spell_class_options_store(Arc::clone(&stores.class_opts));
    (session, send_rx)
}

fn register_observer(
    registry: &Arc<PlayerRegistry>,
    guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
    pos: Position,
) -> flume::Receiver<SessionCommand> {
    let (send_tx, _send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, cmd_rx) = flume::unbounded();
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "Peer",
                guid.counter() as u32,
                0,
                0,
                4,
                1,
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
    cmd_rx
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(b) = rx.try_recv() {
        if b.len() >= 2 {
            out.push((u16::from_le_bytes([b[0], b[1]]), b));
        }
    }
    out
}

fn check_strict_cast(
    session: &mut WorldSession,
    stores: &P2194Stores,
    spell_id: i32,
    target: ObjectGuid,
) -> bool {
    let info = stores.spell.get(spell_id).unwrap();
    check_client_cast_prerequisites_like_cpp(
        session,
        info,
        ObjectGuid::EMPTY,
        &SpellCastVisual::default(),
        target,
        None,
        info.cast_time_ms,
        true,
        SpellCastMetadata {
            from_client: true,
            trigger_cast_flags_like_cpp: 0,
            ..SpellCastMetadata::default()
        },
    )
}

async fn cast_triggered(session: &mut WorldSession, spell_id: i32, target: ObjectGuid) {
    let catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        &item_gen,
        &catalogs,
        spell_id,
        target,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: target,
            ..SpellTargetData::default()
        },
        SpellCastMetadata {
            from_client: false,
            trigger_cast_flags_like_cpp: TRIGGERED_FULL_MASK_LIKE_CPP,
            ..SpellCastMetadata::default()
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn cast_time_shapeshift_and_stealth_enforcement_p2_194() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let pos = Position::new(5.0, 5.0, 0.0, 0.0);

    let guid = ObjectGuid::create_player(0, 601);
    let handle = spawn_player(&canonical, guid, pos, RACE_NIGHT_ELF, CLASS_DRUID);
    let (mut session, rx) = build_session(&canonical, &registry, &stores, guid, handle, "Druid");

    // 1. Cat-only ability in caster form -> fails with `SpellCastResult::OnlyShapeshift`.
    let _ = drain_opcodes(&rx);
    assert!(!check_strict_cast(
        &mut session,
        &stores,
        SPELL_CAT_ONLY_ABILITY,
        guid
    ));
    let pkts = drain_opcodes(&rx);
    assert!(
        pkts.iter()
            .any(|(op, b)| *op == ServerOpcodes::CastFailed as u16
                && b.contains(&(SpellCastResult::OnlyShapeshift as u8)))
    );

    // 2. Shift into Cat Form -> Cat-only succeeds, Caster-only (`SPELL_ATTR0_NOT_SHAPESHIFTED`) fails with `NotShapeshift`.
    cast_triggered(&mut session, SPELL_CAT_FORM, guid).await;
    let _ = drain_opcodes(&rx);
    assert!(check_strict_cast(
        &mut session,
        &stores,
        SPELL_CAT_ONLY_ABILITY,
        guid
    ));
    assert!(
        !drain_opcodes(&rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CastFailed as u16)
    );

    assert!(!check_strict_cast(
        &mut session,
        &stores,
        SPELL_CASTER_ONLY_ABILITY,
        guid
    ));
    let pkts = drain_opcodes(&rx);
    assert!(
        pkts.iter()
            .any(|(op, b)| *op == ServerOpcodes::CastFailed as u16
                && b.contains(&(SpellCastResult::NotShapeshift as u8)))
    );

    // 3. `SPELL_ATTR0_ONLY_STEALTHED` fails without Stealth, succeeds with Stealth.
    assert!(!check_strict_cast(
        &mut session,
        &stores,
        SPELL_STEALTH_ONLY_ABILITY,
        guid
    ));
    let pkts = drain_opcodes(&rx);
    assert!(
        pkts.iter()
            .any(|(op, b)| *op == ServerOpcodes::CastFailed as u16
                && b.contains(&(SpellCastResult::OnlyStealthed as u8)))
    );

    insert_aura(
        &canonical,
        guid,
        20,
        SPELL_STEALTH_AURA,
        true,
        Some(aura_types::SPELL_AURA_MOD_STEALTH),
        0,
        0,
    );
    assert!(check_strict_cast(
        &mut session,
        &stores,
        SPELL_STEALTH_ONLY_ABILITY,
        guid
    ));
    assert!(
        !drain_opcodes(&rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CastFailed as u16)
    );

    // 4. `SPELL_AURA_MOD_IGNORE_SHAPESHIFT` (`275`) bypasses both form and stealth gates.
    {
        let mut guard = canonical.lock().unwrap();
        let auras = &mut guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras;
        auras.clear_runtime_applications_like_cpp();
        auras.applied_aura_types.clear();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap()
            .unit_mut()
            .set_shapeshift_form_id_like_cpp(0);
    }
    insert_aura(
        &canonical,
        guid,
        21,
        SPELL_IGNORE_SHAPESHIFT_BUFF,
        true,
        Some(aura_types::SPELL_AURA_MOD_IGNORE_SHAPESHIFT),
        0,
        0,
    );
    let _ = drain_opcodes(&rx);
    assert!(check_strict_cast(
        &mut session,
        &stores,
        SPELL_CAT_ONLY_ABILITY,
        guid
    ));
    assert!(check_strict_cast(
        &mut session,
        &stores,
        SPELL_STEALTH_ONLY_ABILITY,
        guid
    ));
    assert!(
        !drain_opcodes(&rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CastFailed as u16)
    );
}

#[tokio::test]
async fn druid_root_snare_polymorph_break_mutual_exclusion_furor_and_display_p2_194() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let pos = Position::new(10.0, 10.0, 0.0, 0.0);

    let druid_guid = ObjectGuid::create_player(0, 602);
    let peer_guid = ObjectGuid::create_player(0, 603);
    let druid_handle = spawn_player(&canonical, druid_guid, pos, RACE_TAUREN, CLASS_DRUID);
    let peer_handle = spawn_player(&canonical, peer_guid, pos, RACE_NIGHT_ELF, CLASS_WARRIOR);
    let (mut session, rx) = build_session(
        &canonical,
        &registry,
        &stores,
        druid_guid,
        druid_handle,
        "TaurenDruid",
    );
    let peer_cmds = register_observer(&registry, peer_guid, peer_handle, pos);

    // Seed Root, Snare, CC-flagged Stun+Snare, Polymorph, Shapeshifting-interruptible buff, and Furor R5 (100%).
    insert_aura(
        &canonical,
        druid_guid,
        0,
        SPELL_ROOT_DEBUFF,
        false,
        Some(aura_types::SPELL_AURA_MOD_ROOT),
        0,
        0,
    );
    insert_aura(
        &canonical,
        druid_guid,
        1,
        SPELL_SNARE_DEBUFF,
        false,
        Some(aura_types::SPELL_AURA_MOD_DECREASE_SPEED),
        0,
        -50,
    );
    insert_aura(
        &canonical,
        druid_guid,
        2,
        SPELL_STUN_SNARE_CC,
        false,
        Some(aura_types::SPELL_AURA_MOD_STUN),
        0,
        0,
    );
    insert_aura(
        &canonical,
        druid_guid,
        3,
        SPELL_POLYMORPH,
        false,
        Some(aura_types::SPELL_AURA_TRANSFORM),
        0,
        0,
    );
    insert_aura(
        &canonical,
        druid_guid,
        4,
        SPELL_SHIFT_BREAKABLE_BUFF,
        true,
        None,
        SpellAuraInterruptFlags::SHAPESHIFTING.bits(),
        0,
    );
    insert_aura(
        &canonical,
        druid_guid,
        5,
        SPELL_FUROR_R5,
        true,
        None,
        0,
        100,
    );

    // 1. Shift into Cat Form (Tauren Horde -> Horde Cat DisplayID 8571).
    let _ = drain_opcodes(&rx);
    cast_triggered(&mut session, SPELL_CAT_FORM, druid_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let u = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(druid_guid)
            .unwrap()
            .unit();
        let auras = u.subsystems().auras.runtime_applications_like_cpp();
        assert!(
            !auras.values().any(|a| a.spell_id == SPELL_ROOT_DEBUFF),
            "Cat Form breaks Root"
        );
        assert!(
            !auras.values().any(|a| a.spell_id == SPELL_SNARE_DEBUFF),
            "Cat Form breaks Snare"
        );
        assert!(
            auras.values().any(|a| a.spell_id == SPELL_STUN_SNARE_CC),
            "SPELL_ATTR0_CU_AURA_CC preserved"
        );
        assert!(
            !auras.values().any(|a| a.spell_id == SPELL_POLYMORPH),
            "Cat Form breaks Polymorph"
        );
        assert!(
            !auras
                .values()
                .any(|a| a.spell_id == SPELL_SHIFT_BREAKABLE_BUFF),
            "Shapeshifting interrupt flag cleared"
        );
        assert_eq!(u.shapeshift_form_id_like_cpp(), FORM_CAT as u8);
        assert_eq!(u.data().display_id, DISPLAY_CAT_HORDE as i32);
        assert_eq!(u.data().display_power, PowerType::Energy as u8);
        assert_eq!(
            u.get_power(PowerType::Energy),
            80,
            "Furor 100% retains 80 energy"
        );
    }
    let pkts = drain_opcodes(&rx);
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
    );
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::MoveSetCollisionHeight as u16)
    );
    let mut peer_saw_update = false;
    while let Ok(cmd) = peer_cmds.try_recv() {
        if let SessionCommand::SendIfVisibleLikeCpp(p) = cmd
            && p.packet_bytes.len() >= 2
            && u16::from_le_bytes([p.packet_bytes[0], p.packet_bytes[1]])
                == ServerOpcodes::UpdateObject as u16
        {
            peer_saw_update = true;
        }
    }
    assert!(
        peer_saw_update,
        "visible peer must receive VALUES UpdateObject for display morph"
    );

    // 2. Shift directly into Dire Bear Form (mutual exclusion removes Cat Form, Horde falls back to Alliance model 2281, Furor grants 10 Rage).
    cast_triggered(&mut session, SPELL_DIRE_BEAR_FORM, druid_guid).await;
    let bear_slot = {
        let guard = canonical.lock().unwrap();
        let u = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(druid_guid)
            .unwrap()
            .unit();
        let auras = u.subsystems().auras.runtime_applications_like_cpp();
        assert!(
            !auras.values().any(|a| a.spell_id == SPELL_CAT_FORM),
            "mutual exclusion removes Cat Form"
        );
        assert_eq!(u.shapeshift_form_id_like_cpp(), FORM_DIRE_BEAR as u8);
        assert_eq!(
            u.data().display_id,
            DISPLAY_BEAR_ALLIANCE as i32,
            "Horde model 0 falls back to Alliance model"
        );
        assert_eq!(u.data().display_power, PowerType::Rage as u8);
        assert_eq!(
            u.get_power(PowerType::Rage),
            100,
            "Furor 100% grants 10 Rage (100 internal)"
        );
        auras
            .values()
            .find(|a| a.spell_id == SPELL_DIRE_BEAR_FORM)
            .unwrap()
            .slot
    };

    // 3. Shift OUT to caster form -> Druid shift-out breaks newly applied Root, restores Mana and native DisplayID.
    insert_aura(
        &canonical,
        druid_guid,
        30,
        SPELL_ROOT_DEBUFF,
        false,
        Some(aura_types::SPELL_AURA_MOD_ROOT),
        0,
        0,
    );
    session.remove_aura(bear_slot).unwrap();
    {
        let guard = canonical.lock().unwrap();
        let u = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(druid_guid)
            .unwrap()
            .unit();
        assert_eq!(u.shapeshift_form_id_like_cpp(), 0);
        assert_eq!(
            u.data().display_id,
            NATIVE_DISPLAY as i32,
            "native display restored"
        );
        assert_eq!(u.data().display_power, PowerType::Mana as u8);
        assert!(
            !u.subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_ROOT_DEBUFF)
        );
    }
}

#[tokio::test]
async fn warrior_stances_rage_retention_and_ghost_wolf_glyph_p2_194() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let pos = Position::new(15.0, 15.0, 0.0, 0.0);

    let warr_guid = ObjectGuid::create_player(0, 604);
    let warr_handle = spawn_player(&canonical, warr_guid, pos, RACE_NIGHT_ELF, CLASS_WARRIOR);
    let (mut session, _rx) = build_session(
        &canonical,
        &registry,
        &stores,
        warr_guid,
        warr_handle,
        "Warrior",
    );

    // 1. Entering Battle Stance (STANCE flag) does NOT strip `Shapeshifting`-interruptible auras.
    insert_aura(
        &canonical,
        warr_guid,
        0,
        SPELL_SHIFT_BREAKABLE_BUFF,
        true,
        None,
        SpellAuraInterruptFlags::SHAPESHIFTING.bits(),
        0,
    );
    cast_triggered(&mut session, SPELL_BATTLE_STANCE, warr_guid).await;
    {
        let mut guard = canonical.lock().unwrap();
        let u = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(warr_guid)
            .unwrap()
            .unit_mut();
        assert_eq!(u.shapeshift_form_id_like_cpp(), FORM_BATTLE_STANCE as u8);
        assert!(
            u.subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_SHIFT_BREAKABLE_BUFF)
        );
        u.set_power(PowerType::Rage, 800); // 80 Rage
    }

    // 2. Switching to Defensive Stance with Stance Mastery (10) + Tactical Mastery R3 (15) caps Rage at 250 (25 Rage).
    insert_aura(
        &canonical,
        warr_guid,
        10,
        SPELL_STANCE_MASTERY,
        true,
        None,
        0,
        10,
    );
    insert_aura(
        &canonical,
        warr_guid,
        11,
        SPELL_TACTICAL_MASTERY_R3,
        true,
        None,
        0,
        15,
    );
    cast_triggered(&mut session, SPELL_DEFENSIVE_STANCE, warr_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let u = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(warr_guid)
            .unwrap()
            .unit();
        assert_eq!(u.shapeshift_form_id_like_cpp(), FORM_DEFENSIVE_STANCE as u8);
        assert!(
            !u.subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_BATTLE_STANCE)
        );
        assert_eq!(
            u.get_power(PowerType::Rage),
            250,
            "Stance Mastery (10) + Tactical Mastery (15) retains 25 Rage"
        );
    }

    // 3. Ghost Wolf with Glyph of Spectral Wolf (`58135`) uses model `60247`.
    insert_aura(
        &canonical,
        warr_guid,
        3,
        SPELL_GLYPH_SPECTRAL_WOLF,
        true,
        None,
        0,
        0,
    );
    cast_triggered(&mut session, SPELL_GHOST_WOLF, warr_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let u = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(warr_guid)
            .unwrap()
            .unit();
        assert_eq!(
            u.data().display_id,
            60_247,
            "Glyph of Spectral Wolf overrides display ID to 60247"
        );
    }
}
