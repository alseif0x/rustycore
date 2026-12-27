// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.193 integration tests:
//! - Live `SPELL_EFFECT_DISPEL` (`38`): friendly vs hostile positivity filter,
//!   reflected dispel inversion (`Unit.cpp:4590`), remote PvP/party players, and
//!   canonical creatures.
//! - `Aura::CalcDispelChance` (`SpellModOp::DispelResistance = 28`): 100% resist
//!   pre-skip (no `SMSG_DISPEL_FAILED`), partial resist emitting `SMSG_DISPEL_FAILED`
//!   (`0x2C2D`), single stack/charge decrement vs `SPELL_ATTR1_DISPEL_ALL_STACKS`
//!   (`0x4000_0000`) & `SPELL_ATTR7_DISPEL_REMOVES_CHARGES` (`0x0000_0400`).
//! - Live `SPELL_EFFECT_STEAL_BENEFICIAL_BUFF` (`126`): creature self-buffs and
//!   hostile remote players, `SPELL_ATTR4_CANNOT_BE_STOLEN`, 2-minute duration cap,
//!   and `AFLAG_POSITIVE` wire flag fix.
//! - `AfterDispel` backlash: Warlock *Unstable Affliction* (`30108` -> `31117`,
//!   `9x` Shadow damage + 5s Silence onto **dispeller**) and Priest *Vampiric Touch*
//!   (`34914` -> `64085`, `8x` Shadow damage onto **aura owner**).
//! - `SPELL_EFFECT_DISPEL_MECHANIC` (`108`) on remote targets and creature/boss-cast
//!   `SPELL_EFFECT_DISPEL` (`38`) via `execute_creature_spell_effects_on_map_like_cpp`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, PowerType, ServerOpcodes, SpellModOp, UnitFlags};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{attributes, aura_types, dispel_types, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, SpellAuraOptionsEntry, SpellAuraOptionsStore,
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellClassOptionsEntry, SpellClassOptionsStore, SpellCooldownsStore, SpellDurationEntry,
    SpellDurationStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellEffectInfo, SpellInfo,
    SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
    SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraRef, Creature, MapObjectRecord, Player,
    RepresentedAuraEffectAmountLikeCpp, SpellCastMetadata, TRIGGERED_FULL_MASK_LIKE_CPP,
};
use wow_map::{ManagedMapKind, MapKey};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, SharedCanonicalMapManager, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::runtime_plan::RuntimePlan;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{DurableCreatureRuntimeCommandsLikeCpp, SessionCommand};
use wow_world_core::session::{CreatureAggroConfigLikeCpp, SessionHubHostLikeCpp};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_entities::creature_aggro_contracts::CreatureSpellTargetHitResultLikeCpp;
use wow_world_spell::{
    SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL_LIKE_CPP, SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL_LIKE_CPP,
    apply_dispel_effect_like_cpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const SPELL_DISPEL_MAGIC: i32 = 527;
const SPELL_DISPEL_ONE: i32 = 91_527;
const SPELL_SPELLSTEAL: i32 = 30_449;
const SPELL_DISPEL_ROOT_MECH: i32 = 91_528;
const SPELL_ARCANE_INTELLECT: i32 = 1_459;
const SPELL_UNSTEALABLE_BUFF: i32 = 91_529;
const SPELL_MAGIC_DEBUFF: i32 = 172;
const SPELL_STACKING_MAGIC_DEBUFF: i32 = 91_530;
const SPELL_ALL_STACKS_DEBUFF: i32 = 91_531;
const SPELL_CHARGE_MAGIC_BUFF: i32 = 91_532;
const SPELL_RESIST_100_TALENT: i32 = 91_533;
const SPELL_RESIST_99_TALENT: i32 = 91_534;
const SPELL_ROOT_DEBUFF: i32 = 339;
const SPELL_UNSTABLE_AFFLICTION: i32 = 30_108;
const SPELL_VAMPIRIC_TOUCH: i32 = 34_914;
const SPELL_CREATURE_DISPEL: i32 = 91_535;
const MECHANIC_ROOT: i32 = 7;

const AFLAG_POSITIVE: u32 = 0x0100;
const AFLAG_NEGATIVE: u32 = 0x0010;
const AFLAG_DURATION: u32 = 0x0004;

struct P2193Stores {
    spell: Arc<SpellStore>,
    misc: Arc<SpellMiscStore>,
    duration: Arc<SpellDurationStore>,
    class_opts: Arc<SpellClassOptionsStore>,
    aura_opts: Arc<SpellAuraOptionsStore>,
}

fn spawn_player(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    pos: Position,
    faction: u32,
) -> wow_map::PlayerHandle {
    let mut player = Player::new(Some(1), false);
    let u = player.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(80);
    u.set_max_health(10_000);
    u.set_health(10_000);
    u.set_max_power(PowerType::Mana, 5_000);
    u.set_power(PowerType::Mana, 5_000);
    u.set_death_state(DeathState::Alive);
    u.set_faction(faction);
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

fn spawn_creature(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    entry: u32,
    pos: Position,
    faction: u32,
) {
    let mut creature = Creature::new(false);
    let u = creature.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().object_mut().set_entry(entry);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(80);
    u.set_max_health(10_000);
    u.set_health(10_000);
    u.set_death_state(DeathState::Alive);
    u.set_faction(faction);
    u.world_mut().object_mut().add_to_world();
    let mut guard = canonical.lock().unwrap();
    guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

#[allow(clippy::too_many_arguments)]
fn insert_unit_aura(
    canonical: &SharedCanonicalMapManager,
    target_guid: ObjectGuid,
    slot: u8,
    spell_id: i32,
    caster_guid: ObjectGuid,
    is_positive: bool,
    duration_ms: i32,
    stacks: u8,
    aura_type: Option<i32>,
    effect_idx: u8,
    amount: i32,
) {
    let mut guard = canonical.lock().unwrap();
    let map = guard.find_map_mut(0, 0).unwrap().map_mut();
    let unit = if target_guid.is_player() {
        map.get_typed_player_mut(target_guid).unwrap().unit_mut()
    } else {
        map.get_typed_creature_mut(target_guid).unwrap().unit_mut()
    };
    let flags = if is_positive {
        AFLAG_POSITIVE
    } else {
        AFLAG_NEGATIVE
    } | if duration_ms >= 0 { AFLAG_DURATION } else { 0 };
    let eff_mask = 1u32 << effect_idx;
    let auras = &mut unit.subsystems_mut().auras;
    auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid,
        slot,
        duration_total: duration_ms,
        duration_remaining: duration_ms,
        stack_count: stacks,
        aura_flags: flags,
        effect_mask: eff_mask,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: amount,
        represented_effect_amounts: vec![RepresentedAuraEffectAmountLikeCpp {
            effect_index: effect_idx,
            amount,
        }],
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    });
    if let Some(at) = aura_type {
        let applied = AppliedAuraRef::new(spell_id as u32, caster_guid, slot, eff_mask);
        auras.register_applied_aura(applied, None, 0, 0);
        auras
            .applied_aura_types
            .entry(at)
            .or_default()
            .push(applied);
        auras.applied_aura_amounts.insert(applied, amount);
    }
    auras.set_visible(slot, AuraRef::new(spell_id as u32, caster_guid));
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
        effect_aura_period: 3_000,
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

fn build_stores() -> P2193Stores {
    let spells = vec![
        mk_spell(
            SPELL_DISPEL_MAGIC,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_DISPEL,
                0,
                2,
                dispel_types::DISPEL_MAGIC as i32,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_DISPEL_ONE,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_DISPEL,
                0,
                1,
                dispel_types::DISPEL_MAGIC as i32,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_CREATURE_DISPEL,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_DISPEL,
                0,
                2,
                dispel_types::DISPEL_MAGIC as i32,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_SPELLSTEAL,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_STEAL_BENEFICIAL_BUFF,
                0,
                1,
                dispel_types::DISPEL_MAGIC as i32,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_DISPEL_ROOT_MECH,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_DISPEL_MECHANIC,
                0,
                0,
                MECHANIC_ROOT,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_ARCANE_INTELLECT,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_STAT,
                40,
                3,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_UNSTEALABLE_BUFF,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_STAT,
                25,
                3,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_MAGIC_DEBUFF,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_PERIODIC_DAMAGE,
                50,
                0,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_STACKING_MAGIC_DEBUFF,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_PERIODIC_DAMAGE,
                20,
                0,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_ALL_STACKS_DEBUFF,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_PERIODIC_DAMAGE,
                10,
                0,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_CHARGE_MAGIC_BUFF,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_MOD_STAT,
                10,
                3,
                0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_RESIST_100_TALENT,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_ADD_FLAT_MODIFIER,
                100,
                SpellModOp::DispelResistance as i32,
                0,
                [0x01, 0, 0, 0],
            )],
        ),
        mk_spell(
            SPELL_RESIST_99_TALENT,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                aura_types::SPELL_AURA_ADD_FLAT_MODIFIER,
                99,
                SpellModOp::DispelResistance as i32,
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
            SPELL_UNSTABLE_AFFLICTION,
            vec![
                mk_eff(
                    0,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_DUMMY,
                    0,
                    0,
                    0,
                    [0; 4],
                ),
                mk_eff(
                    1,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_PERIODIC_DAMAGE,
                    100,
                    0,
                    0,
                    [0; 4],
                ),
            ],
        ),
        mk_spell(
            SPELL_VAMPIRIC_TOUCH,
            vec![
                mk_eff(
                    0,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_DUMMY,
                    0,
                    0,
                    0,
                    [0; 4],
                ),
                mk_eff(
                    1,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_PERIODIC_DAMAGE,
                    100,
                    0,
                    0,
                    [0; 4],
                ),
            ],
        ),
        mk_spell(
            SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL_LIKE_CPP,
            vec![
                mk_eff(
                    0,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    0,
                    0,
                    0,
                    0,
                    [0; 4],
                ),
                mk_eff(
                    1,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_MOD_SILENCE,
                    0,
                    0,
                    0,
                    [0; 4],
                ),
            ],
        ),
        mk_spell(
            SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL_LIKE_CPP,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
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

    let mk_cat = |id: u32, sid: i32, dispel: i8| SpellCategoriesEntry {
        id,
        spell_id: sid as u32,
        difficulty_id: 0,
        category: 0,
        defense_type: 0,
        dispel_type: dispel,
        mechanic: 0,
        prevention_type: 0,
        start_recovery_category: 0,
        charge_category: 0,
    };
    let categories = SpellCategoriesStore::from_entries([
        mk_cat(1, SPELL_ARCANE_INTELLECT, dispel_types::DISPEL_MAGIC as i8),
        mk_cat(2, SPELL_UNSTEALABLE_BUFF, dispel_types::DISPEL_MAGIC as i8),
        mk_cat(3, SPELL_MAGIC_DEBUFF, dispel_types::DISPEL_MAGIC as i8),
        mk_cat(
            4,
            SPELL_STACKING_MAGIC_DEBUFF,
            dispel_types::DISPEL_MAGIC as i8,
        ),
        mk_cat(5, SPELL_ALL_STACKS_DEBUFF, dispel_types::DISPEL_MAGIC as i8),
        mk_cat(6, SPELL_CHARGE_MAGIC_BUFF, dispel_types::DISPEL_MAGIC as i8),
        mk_cat(
            7,
            SPELL_UNSTABLE_AFFLICTION,
            dispel_types::DISPEL_MAGIC as i8,
        ),
        mk_cat(8, SPELL_VAMPIRIC_TOUCH, dispel_types::DISPEL_MAGIC as i8),
    ]);

    let mk_misc = |id: u32, sid: i32, attrs: [i32; 15], dur_idx: u16| SpellMiscEntry {
        id,
        spell_id: sid as u32,
        attributes: attrs,
        duration_index: dur_idx,
        school_mask: 0x20,
        ..Default::default()
    };
    let mut unstealable_attrs = [0i32; 15];
    unstealable_attrs[4] = attributes::SPELL_ATTR4_CANNOT_BE_STOLEN as i32;
    let mut all_stacks_attrs = [0i32; 15];
    all_stacks_attrs[1] = attributes::SPELL_ATTR1_DISPEL_ALL_STACKS as i32;
    let mut charge_attrs = [0i32; 15];
    charge_attrs[7] = attributes::SPELL_ATTR7_DISPEL_REMOVES_CHARGES as i32;
    let misc_entries = vec![
        mk_misc(1, SPELL_UNSTEALABLE_BUFF, unstealable_attrs, 0),
        mk_misc(2, SPELL_ALL_STACKS_DEBUFF, all_stacks_attrs, 0),
        mk_misc(3, SPELL_CHARGE_MAGIC_BUFF, charge_attrs, 0),
        mk_misc(
            4,
            SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL_LIKE_CPP,
            [0; 15],
            1,
        ),
    ];

    let spell = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            categories,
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
        duration: 5_000,
        duration_per_level: 0,
        max_duration: 5_000,
    }]));
    let class_opts = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_MAGIC_DEBUFF,
            modal_next_spell: 0,
            spell_class_set: 5,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_RESIST_100_TALENT,
            modal_next_spell: 0,
            spell_class_set: 5,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: SPELL_RESIST_99_TALENT,
            modal_next_spell: 0,
            spell_class_set: 5,
            spell_class_mask: [0x01, 0, 0, 0],
        },
    ]));
    let aura_opts = Arc::new(SpellAuraOptionsStore::from_entries([
        SpellAuraOptionsEntry {
            id: 1,
            spell_id: SPELL_CHARGE_MAGIC_BUFF as u32,
            difficulty_id: 0,
            cumulative_aura: 0,
            proc_category_recovery: 0,
            proc_chance: 100,
            proc_charges: 3,
            spell_procs_per_minute_id: 0,
            proc_type_mask: [0, 0],
        },
    ]));
    P2193Stores {
        spell,
        misc: Arc::new(SpellMiscStore::from_entries(misc_entries)),
        duration,
        class_opts,
        aura_opts,
    }
}

fn register_remote_player(
    registry: &Arc<PlayerRegistry>,
    guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
    pos: Position,
    name: &str,
) -> flume::Receiver<SessionCommand> {
    let (send_tx, _send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, cmd_rx) = flume::unbounded();
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                1,
                5,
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

fn build_session(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    stores: &P2193Stores,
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
    cat.spell_catalogs.spell_misc_store = Some(Arc::clone(&stores.misc));
    cat.spell_catalogs.spell_duration_store = Some(Arc::clone(&stores.duration));
    cat.spell_catalogs
        .set_spell_class_options_store(Arc::clone(&stores.class_opts));
    cat.spell_catalogs
        .set_spell_aura_options_store(Arc::clone(&stores.aura_opts));
    (session, send_rx)
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            out.push((u16::from_le_bytes([bytes[0], bytes[1]]), bytes));
        }
    }
    out
}

async fn cast_on(session: &mut WorldSession, spell_id: i32, target_guid: ObjectGuid) {
    let catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        &item_gen,
        &catalogs,
        spell_id,
        target_guid,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: target_guid,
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
async fn dispel_positivity_reflect_resistance_stacks_and_charges_p2_193() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let pos = Position::new(10.0, 20.0, 0.0, 0.0);

    let self_guid = ObjectGuid::create_player(0, 100);
    let enemy_guid = ObjectGuid::create_player(0, 200);
    let self_handle = spawn_player(&canonical, self_guid, pos, 1);
    let enemy_handle = spawn_player(&canonical, enemy_guid, pos, 2);
    let (mut session, self_rx) = build_session(
        &canonical,
        &registry,
        &stores,
        self_guid,
        self_handle,
        "Priest",
    );
    let enemy_rx = register_remote_player(&registry, enemy_guid, enemy_handle, pos, "Enemy");

    // 1. Self-dispel strips negative Magic debuff, preserves positive Magic buff.
    insert_unit_aura(
        &canonical,
        self_guid,
        0,
        SPELL_ARCANE_INTELLECT,
        self_guid,
        true,
        60_000,
        1,
        None,
        0,
        40,
    );
    insert_unit_aura(
        &canonical,
        self_guid,
        1,
        SPELL_MAGIC_DEBUFF,
        enemy_guid,
        false,
        60_000,
        1,
        None,
        0,
        50,
    );
    cast_on(&mut session, SPELL_DISPEL_MAGIC, self_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let auras = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(self_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp();
        assert!(auras.values().any(|a| a.spell_id == SPELL_ARCANE_INTELLECT));
        assert!(!auras.values().any(|a| a.spell_id == SPELL_MAGIC_DEBUFF));
    }
    assert!(
        drain_opcodes(&self_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellDispellLog as u16)
    );

    // 2. Hostile Purge on enemy player strips ONLY positive buff, delivers AuraUpdate to enemy.
    insert_unit_aura(
        &canonical,
        enemy_guid,
        0,
        SPELL_ARCANE_INTELLECT,
        enemy_guid,
        true,
        60_000,
        1,
        None,
        0,
        40,
    );
    insert_unit_aura(
        &canonical,
        enemy_guid,
        1,
        SPELL_MAGIC_DEBUFF,
        self_guid,
        false,
        60_000,
        1,
        None,
        0,
        50,
    );
    cast_on(&mut session, SPELL_DISPEL_MAGIC, enemy_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let auras = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(enemy_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp();
        assert!(!auras.values().any(|a| a.spell_id == SPELL_ARCANE_INTELLECT));
        assert!(auras.values().any(|a| a.spell_id == SPELL_MAGIC_DEBUFF));
    }
    let mut saw_remote_aura_update = false;
    while let Ok(cmd) = enemy_rx.try_recv() {
        if let SessionCommand::SendIfVisibleLikeCpp(pkt) = cmd
            && pkt.packet_bytes.len() >= 2
            && u16::from_le_bytes([pkt.packet_bytes[0], pkt.packet_bytes[1]])
                == ServerOpcodes::AuraUpdate as u16
        {
            saw_remote_aura_update = true;
        }
    }
    assert!(
        saw_remote_aura_update,
        "remote player must receive AuraUpdate over SendIfVisibleLikeCpp"
    );

    // 3. Reflected dispel onto self inverts positivity: strips own positive buff, preserves debuff.
    insert_unit_aura(
        &canonical,
        self_guid,
        2,
        SPELL_MAGIC_DEBUFF,
        enemy_guid,
        false,
        60_000,
        1,
        None,
        0,
        50,
    );
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    let n = apply_dispel_effect_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        SPELL_DISPEL_MAGIC,
        self_guid,
        self_guid,
        dispel_types::DISPEL_MAGIC,
        1,
        0,
        true,
    )
    .await;
    assert_eq!(n, 1);
    {
        let guard = canonical.lock().unwrap();
        let auras = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(self_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp();
        assert!(!auras.values().any(|a| a.spell_id == SPELL_ARCANE_INTELLECT));
        assert!(auras.values().any(|a| a.spell_id == SPELL_MAGIC_DEBUFF));
    }

    // 4. 100% DispelResistance pre-skips aura (0 removed, 0 DispelFailed packets).
    let _ = drain_opcodes(&self_rx);
    insert_unit_aura(
        &canonical,
        enemy_guid,
        5,
        SPELL_RESIST_100_TALENT,
        enemy_guid,
        true,
        -1,
        1,
        Some(aura_types::SPELL_AURA_ADD_FLAT_MODIFIER),
        0,
        100,
    );
    cast_on(&mut session, SPELL_DISPEL_MAGIC, self_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let auras = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(self_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp();
        assert!(auras.values().any(|a| a.spell_id == SPELL_MAGIC_DEBUFF));
    }
    assert!(
        !drain_opcodes(&self_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DispelFailed as u16)
    );

    // 5. Partial 99% DispelResistance rolls & emits `SMSG_DISPEL_FAILED` (`0x2C2D`).
    {
        let mut guard = canonical.lock().unwrap();
        let _ = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(enemy_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(5);
    }
    insert_unit_aura(
        &canonical,
        enemy_guid,
        5,
        SPELL_RESIST_99_TALENT,
        enemy_guid,
        true,
        -1,
        1,
        Some(aura_types::SPELL_AURA_ADD_FLAT_MODIFIER),
        0,
        99,
    );
    let mut saw_failed = false;
    for _ in 0..10 {
        let _ = drain_opcodes(&self_rx);
        cast_on(&mut session, SPELL_DISPEL_MAGIC, self_guid).await;
        if drain_opcodes(&self_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DispelFailed as u16)
        {
            saw_failed = true;
            break;
        }
        insert_unit_aura(
            &canonical,
            self_guid,
            2,
            SPELL_MAGIC_DEBUFF,
            enemy_guid,
            false,
            60_000,
            1,
            None,
            0,
            50,
        );
    }
    assert!(
        saw_failed,
        "99% dispel resistance must emit SMSG_DISPEL_FAILED"
    );

    // 6. Single-stack decrement vs `SPELL_ATTR1_DISPEL_ALL_STACKS` vs `SPELL_ATTR7_DISPEL_REMOVES_CHARGES`.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_player_mut(self_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .clear_runtime_applications_like_cpp();
        map.get_typed_player_mut(enemy_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .clear_runtime_applications_like_cpp();
    }
    insert_unit_aura(
        &canonical,
        self_guid,
        10,
        SPELL_STACKING_MAGIC_DEBUFF,
        enemy_guid,
        false,
        60_000,
        3,
        None,
        0,
        20,
    );
    cast_on(&mut session, SPELL_DISPEL_ONE, self_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let app = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(self_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .get(&10)
            .unwrap();
        assert_eq!(app.stack_count, 2);
    }
    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(self_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .clear_runtime_applications_like_cpp();
    }
    insert_unit_aura(
        &canonical,
        self_guid,
        11,
        SPELL_ALL_STACKS_DEBUFF,
        enemy_guid,
        false,
        60_000,
        5,
        None,
        0,
        10,
    );
    cast_on(&mut session, SPELL_DISPEL_ONE, self_guid).await;
    {
        let guard = canonical.lock().unwrap();
        assert!(
            !guard
                .find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_player(self_guid)
                .unwrap()
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .contains_key(&11)
        );
    }
    insert_unit_aura(
        &canonical,
        enemy_guid,
        12,
        SPELL_CHARGE_MAGIC_BUFF,
        enemy_guid,
        true,
        60_000,
        1,
        None,
        0,
        10,
    );
    cast_on(&mut session, SPELL_DISPEL_ONE, enemy_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let auras = &guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(enemy_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras;
        assert!(auras.runtime_applications_like_cpp().contains_key(&12));
        assert_eq!(
            auras.aura_proc_state_like_cpp(12).unwrap().remain_charges,
            2
        );
    }
}

#[tokio::test]
async fn spellsteal_on_creature_self_buffs_and_pvp_player_p2_193() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let pos = Position::new(10.0, 20.0, 0.0, 0.0);

    let mage_guid = ObjectGuid::create_player(0, 300);
    let enemy_guid = ObjectGuid::create_player(0, 301);
    let boss_guid = ObjectGuid::create_creature_like_cpp(0, 0, 1234, 9001);
    let mage_handle = spawn_player(&canonical, mage_guid, pos, 1);
    let _enemy_handle = spawn_player(&canonical, enemy_guid, pos, 2);
    spawn_creature(&canonical, boss_guid, 1234, pos, 14);
    let (mut session, rx) = build_session(
        &canonical,
        &registry,
        &stores,
        mage_guid,
        mage_handle,
        "Mage",
    );

    insert_unit_aura(
        &canonical,
        boss_guid,
        0,
        SPELL_ARCANE_INTELLECT,
        boss_guid,
        true,
        -1,
        1,
        None,
        0,
        40,
    );
    insert_unit_aura(
        &canonical,
        boss_guid,
        1,
        SPELL_UNSTEALABLE_BUFF,
        boss_guid,
        true,
        60_000,
        1,
        None,
        0,
        25,
    );
    cast_on(&mut session, SPELL_SPELLSTEAL, boss_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let boss_auras = map
            .get_typed_creature(boss_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp();
        assert!(
            !boss_auras
                .values()
                .any(|a| a.spell_id == SPELL_ARCANE_INTELLECT)
        );
        assert!(
            boss_auras
                .values()
                .any(|a| a.spell_id == SPELL_UNSTEALABLE_BUFF)
        );
        let mage_app = map
            .get_typed_player(mage_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .find(|a| a.spell_id == SPELL_ARCANE_INTELLECT)
            .unwrap();
        assert_eq!(mage_app.duration_total, 120_000);
        assert_ne!(mage_app.aura_flags & AFLAG_POSITIVE, 0);
        assert_eq!(mage_app.aura_flags & AFLAG_NEGATIVE, 0);
    }
    assert!(
        drain_opcodes(&rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellDispellLog as u16)
    );

    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(mage_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .clear_runtime_applications_like_cpp();
    }
    insert_unit_aura(
        &canonical,
        enemy_guid,
        0,
        SPELL_ARCANE_INTELLECT,
        enemy_guid,
        true,
        1_800_000,
        1,
        None,
        0,
        40,
    );
    cast_on(&mut session, SPELL_SPELLSTEAL, enemy_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert!(
            !map.get_typed_player(enemy_guid)
                .unwrap()
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_ARCANE_INTELLECT)
        );
        let mage_app = map
            .get_typed_player(mage_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .find(|a| a.spell_id == SPELL_ARCANE_INTELLECT)
            .unwrap();
        assert!(mage_app.duration_total <= 120_000);
    }
}

#[tokio::test]
async fn backlash_ua_vt_dispel_mechanic_and_creature_dispel_p2_193() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let pos = Position::new(10.0, 20.0, 0.0, 0.0);

    let healer_guid = ObjectGuid::create_player(0, 400);
    let ally_guid = ObjectGuid::create_player(0, 401);
    let lock_guid = ObjectGuid::create_player(0, 402);
    let boss_guid = ObjectGuid::create_creature_like_cpp(0, 0, 5000, 9002);
    let ally_mob_guid = ObjectGuid::create_creature_like_cpp(0, 0, 5001, 9003);
    let healer_handle = spawn_player(&canonical, healer_guid, pos, 1);
    let _ally_handle = spawn_player(&canonical, ally_guid, pos, 1);
    let _lock_handle = spawn_player(&canonical, lock_guid, pos, 2);
    spawn_creature(&canonical, boss_guid, 5000, pos, 14);
    spawn_creature(&canonical, ally_mob_guid, 5001, pos, 14);
    let (mut session, rx) = build_session(
        &canonical,
        &registry,
        &stores,
        healer_guid,
        healer_handle,
        "Healer",
    );

    // 1. Unstable Affliction (`30108`, DoT=100) -> DISPELLER takes 900 dmg + Silence (`31117`).
    insert_unit_aura(
        &canonical,
        ally_guid,
        0,
        SPELL_UNSTABLE_AFFLICTION,
        lock_guid,
        false,
        15_000,
        1,
        Some(aura_types::SPELL_AURA_PERIODIC_DAMAGE),
        1,
        100,
    );
    cast_on(&mut session, SPELL_DISPEL_MAGIC, ally_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let healer = map.get_typed_player(healer_guid).unwrap().unit();
        let ally = map.get_typed_player(ally_guid).unwrap().unit();
        assert_eq!(ally.data().health, 10_000);
        assert_eq!(healer.data().health, 9_100);
        assert!(healer.unit_flags_like_cpp().contains(UnitFlags::SILENCED));
    }
    assert!(
        drain_opcodes(&rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellNonMeleeDamageLog as u16)
    );

    // 2. Vampiric Touch (`34914`, DoT=100) -> AURA OWNER (ally) takes 800 dmg (`64085`).
    insert_unit_aura(
        &canonical,
        ally_guid,
        1,
        SPELL_VAMPIRIC_TOUCH,
        lock_guid,
        false,
        15_000,
        1,
        Some(aura_types::SPELL_AURA_PERIODIC_DAMAGE),
        1,
        100,
    );
    cast_on(&mut session, SPELL_DISPEL_MAGIC, ally_guid).await;
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert_eq!(
            map.get_typed_player(healer_guid)
                .unwrap()
                .unit()
                .data()
                .health,
            9_100
        );
        assert_eq!(
            map.get_typed_player(ally_guid)
                .unwrap()
                .unit()
                .data()
                .health,
            9_200
        );
    }

    // 3. `SPELL_EFFECT_DISPEL_MECHANIC` (`108`) strips Root off remote ally.
    insert_unit_aura(
        &canonical,
        ally_guid,
        2,
        SPELL_ROOT_DEBUFF,
        lock_guid,
        false,
        10_000,
        1,
        Some(aura_types::SPELL_AURA_MOD_ROOT),
        0,
        0,
    );
    cast_on(&mut session, SPELL_DISPEL_ROOT_MECH, ally_guid).await;
    {
        let guard = canonical.lock().unwrap();
        assert!(
            !guard
                .find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_player(ally_guid)
                .unwrap()
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_ROOT_DEBUFF)
        );
    }

    // 4. Creature/boss-cast `SPELL_EFFECT_DISPEL` (`38`): purges enemy player buff + triggers UA backlash on boss cleansing ally mob.
    insert_unit_aura(
        &canonical,
        ally_guid,
        3,
        SPELL_ARCANE_INTELLECT,
        ally_guid,
        true,
        60_000,
        1,
        None,
        0,
        40,
    );
    insert_unit_aura(
        &canonical,
        ally_guid,
        4,
        SPELL_MAGIC_DEBUFF,
        boss_guid,
        false,
        60_000,
        1,
        None,
        0,
        50,
    );
    insert_unit_aura(
        &canonical,
        ally_mob_guid,
        0,
        SPELL_UNSTABLE_AFFLICTION,
        lock_guid,
        false,
        15_000,
        1,
        Some(aura_types::SPELL_AURA_PERIODIC_DAMAGE),
        1,
        100,
    );
    let aggro_cfg = CreatureAggroConfigLikeCpp {
        spell_store: Some(Arc::clone(&stores.spell)),
        spell_duration_store: Some(Arc::clone(&stores.duration)),
        ..Default::default()
    };
    let mut plan = RuntimePlan::default();
    let mut damaged = Vec::new();
    {
        let mut guard = canonical.lock().unwrap();
        wow_world_creature::execute_creature_spell_effects_on_map_like_cpp(
            &mut guard,
            0,
            0,
            boss_guid,
            ally_guid,
            SPELL_CREATURE_DISPEL,
            0,
            0,
            ObjectGuid::EMPTY,
            CreatureSpellTargetHitResultLikeCpp::Hit,
            pos,
            90.0,
            &aggro_cfg,
            &mut plan,
            &mut damaged,
            None,
        );
        wow_world_creature::execute_creature_spell_effects_on_map_like_cpp(
            &mut guard,
            0,
            0,
            boss_guid,
            ally_mob_guid,
            SPELL_CREATURE_DISPEL,
            0,
            0,
            ObjectGuid::EMPTY,
            CreatureSpellTargetHitResultLikeCpp::Hit,
            pos,
            90.0,
            &aggro_cfg,
            &mut plan,
            &mut damaged,
            None,
        );
        let map = guard.find_map(0, 0).unwrap().map();
        let ally_auras = map
            .get_typed_player(ally_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp();
        assert!(
            !ally_auras
                .values()
                .any(|a| a.spell_id == SPELL_ARCANE_INTELLECT)
        );
        assert!(
            ally_auras
                .values()
                .any(|a| a.spell_id == SPELL_MAGIC_DEBUFF)
        );
        let boss = map.get_typed_creature(boss_guid).unwrap().unit();
        assert_eq!(boss.data().health, 9_100);
        assert!(boss.unit_flags_like_cpp().contains(UnitFlags::SILENCED));
    }
    assert!(plan.events.iter().any(|ev| {
        ev.packet_bytes.len() >= 2
            && u16::from_le_bytes([ev.packet_bytes[0], ev.packet_bytes[1]])
                == ServerOpcodes::SpellDispellLog as u16
    }));
}
