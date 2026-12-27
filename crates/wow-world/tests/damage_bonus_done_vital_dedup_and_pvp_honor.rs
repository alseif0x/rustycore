// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.139 (`L4` / `#48`) integration tests:
//! 1. `Unit::SpellDamageBonusDone` (`SpellModOp::BonusCoefficient` `24` +
//!    `SpellModOp::HealingAndDamage` `0` via `107`/`108` + `SpellClassOptionsStore`)
//!    and `Unit::MeleeDamageBonusDone` on melee/ranged weapon spells (`EffectWeaponDmg`:
//!    `102`/`131`/`165` combined `APbonus`, non-physical school pct, `!is_spell` gate on
//!    `MOD_AUTOATTACK_DAMAGE`, `168`/`276`, and `SpellModOp::HealingAndDamage`).
//! 2. `SPELL_GROUP_STACK_RULE_EXCLUSIVE_SAME_EFFECT` deduplication in `PlayerStatAuraView`
//!    for vital auras (`34`/`133`/`35`/`132` max HP & Mana).
//! 3. Live PvP spell-kill caller for `HubRef::reward_honorable_kill_like_cpp`
//!    (`Player::RewardHonor`: `MOD_HONOR_GAIN_PCT` `212`, `SMSG_PVP_CREDIT` on
//!    `CONNECTION_TYPE_REALM`, `EarnHonorableKill` criteria, BG score tracking, and
//!    negative gates for Arena, `NO_PVP_CREDIT`, `PLAYER_INACTIVE`, same-faction, and gray level).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, PowerType, ServerOpcodes, SpellModOp};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::character_progression::ChrRacesStore;
use wow_data::map::{MAP_ARENA, MAP_BATTLEGROUND, MAP_COMMON, MapEntry, MapStore};
use wow_data::spell::attributes::SPELL_ATTR6_IGNORE_CASTER_DAMAGE_MODIFIERS;
use wow_data::spell::aura_types::{
    SPELL_AURA_ADD_FLAT_MODIFIER, SPELL_AURA_ADD_PCT_MODIFIER,
    SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS, SPELL_AURA_MOD_AUTOATTACK_DAMAGE,
    SPELL_AURA_MOD_DAMAGE_DONE_CREATURE, SPELL_AURA_MOD_DAMAGE_DONE_FOR_MECHANIC,
    SPELL_AURA_MOD_DAMAGE_DONE_VERSUS, SPELL_AURA_MOD_HONOR_GAIN_PCT,
    SPELL_AURA_MOD_INCREASE_ENERGY, SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT,
    SPELL_AURA_MOD_INCREASE_HEALTH, SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT,
    SPELL_AURA_MOD_MELEE_ATTACK_POWER_VERSUS, SPELL_AURA_NO_PVP_CREDIT,
};
use wow_data::spell::spell_effect_types::{SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_SCHOOL_DAMAGE};
use wow_data::{
    CreatureTemplateLifecycleRecordLikeCpp, CreatureTemplateLifecycleStoreLikeCpp, DifficultyStore,
    EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesEntry, SpellCategoriesStore, SpellChainStoreLikeCpp, SpellClassOptionsEntry,
    SpellClassOptionsStore, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store,
    SpellEffectInfo, SpellGroupStackRuleLikeCpp, SpellGroupStackRuleStoreLikeCpp,
    SpellGroupStoreLikeCpp, SpellInfo, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, Creature, MapObjectRecord, Player,
    PlayerEffectiveCombatStatsLikeCpp, RepresentedAuraEffectAmountLikeCpp,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_core::session::{
    PlayerStatAuraCatalogs, PlayerStatAuraView, SessionHubHostLikeCpp, SessionState,
    calculate_honorable_kill_honor_like_cpp,
};
use wow_world_spell::{
    SpellEffectHostLikeCpp, represented_melee_damage_bonus_done_like_cpp,
    represented_spell_damage_bonus_done_like_cpp,
};

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn spell_info_with_aura(
    spell_id: i32,
    effect: u32,
    aura_type: i32,
    base_points: i32,
    misc1: i32,
    class_mask: [u32; 4],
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
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect,
            effect_aura: aura_type,
            effect_base_points: base_points,
            effect_misc_value_1: misc1,
            effect_spell_class_mask: class_mask,
            ..Default::default()
        }],
    }
}

fn db2_eff(
    id: u32,
    spell_id: u32,
    effect: u32,
    aura_type: i32,
    base_points: i32,
    misc1: i32,
    class_mask: [u32; 4],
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
        effect_misc_value: [misc1, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: class_mask,
        implicit_target: [6, 0],
    }
}

fn aura_app(
    slot: u8,
    spell_id: i32,
    caster_guid: ObjectGuid,
    amount: i32,
) -> AuraApplicationLikeCpp {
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
        represented_amount: amount,
        represented_effect_amounts: vec![RepresentedAuraEffectAmountLikeCpp {
            effect_index: 0,
            amount,
        }],
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    }
}

fn hydrate_store(
    base: SpellStore,
    categories: Vec<SpellCategoriesEntry>,
    misc_entries: Vec<SpellMiscEntry>,
    effects: Vec<SpellEffectDb2Entry>,
) -> (Arc<SpellStore>, Arc<SpellMiscStore>) {
    let misc_store = Arc::new(SpellMiscStore::from_entries(misc_entries.clone()));
    let hydrated = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(misc_entries),
            SpellEffectDb2Store::from_entries(effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    (hydrated, misc_store)
}

fn make_session_with_player(
    manager: &Arc<Mutex<MapManager>>,
    guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    race: u8,
    level: u8,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut player = Player::new(Some(guid.counter() as u64), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_race(race);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(level);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(10_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        entry
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let (inst_tx, inst_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        guid.counter() as u32,
        format!("P{}", guid.counter()),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        inst_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
        core.install_realm_send_channel_for_test(realm_tx);
    }
    session.set_state(SessionState::LoggedIn);
    (session, inst_rx, realm_rx)
}

#[test]
fn spell_damage_and_melee_damage_bonus_done_apply_spell_mods_and_weapon_rules_like_cpp() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let p_guid = ObjectGuid::create_player(1, 139_101);
    let c_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 50_139, 1);

    let (mut session, _inst_rx, _realm_rx) =
        make_session_with_player(&manager, p_guid, 0, 0, 1, 80);

    const SPELL_FIRE_NUKE: u32 = 90_001;
    const SPELL_HOLY_STRIKE: u32 = 90_002;
    const SPELL_HOLY_STRIKE_IGNORED: u32 = 90_003;
    const AURA_VICTIM_AP_BONUS: u32 = 90_006;
    const AURA_FLAT_DMG_MOD: u32 = 90_010;
    const AURA_PCT_DMG_MOD: u32 = 90_011;
    const AURA_COEFF_PCT_MOD: u32 = 90_012;
    const AURA_OTHER_FAMILY_MOD: u32 = 90_013;
    const AURA_AUTOATTACK_MOD: u32 = 90_014;
    const AURA_VERSUS_UNDEAD_FLAT: u32 = 90_015;
    const AURA_VERSUS_UNDEAD_AP: u32 = 90_016;
    const AURA_VERSUS_UNDEAD_PCT: u32 = 90_017;
    const AURA_MECH_DMG_PCT: u32 = 90_018;

    // Spawn Undead creature target (`creature_type = 6` -> mask `1 << 5 = 32`) with victim AP attacker bonus (`165`, +7).
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(c_guid);
        c.unit_mut().world_mut().object_mut().set_entry(50_139);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut()
            .world_mut()
            .relocate(Position::new(12.0, 10.0, 0.0, 0.0));
        c.unit_mut().world_mut().object_mut().add_to_world();
        c.unit_mut().set_death_state(DeathState::Alive);
        c.unit_mut().set_level(80);
        c.unit_mut().set_max_health(5_000);
        c.unit_mut().set_health(5_000);
        c.set_ai_identity_runtime(50_139, 14, 0, 0);
        c.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(aura_app(
                0,
                AURA_VICTIM_AP_BONUS as i32,
                p_guid,
                7,
            ));
        map.insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }

    let specs: &[(u32, u32, i32, i32, i32, [u32; 4])] = &[
        (
            SPELL_FIRE_NUKE,
            SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            100,
            0,
            [0; 4],
        ),
        (
            SPELL_HOLY_STRIKE,
            SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            100,
            0,
            [0; 4],
        ),
        (
            SPELL_HOLY_STRIKE_IGNORED,
            SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            100,
            0,
            [0; 4],
        ),
        (
            AURA_VICTIM_AP_BONUS,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS,
            7,
            0,
            [0; 4],
        ),
        (
            AURA_FLAT_DMG_MOD,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_ADD_FLAT_MODIFIER,
            20,
            SpellModOp::HealingAndDamage as i32,
            [0x01, 0, 0, 0],
        ),
        (
            AURA_PCT_DMG_MOD,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_ADD_PCT_MODIFIER,
            25,
            SpellModOp::HealingAndDamage as i32,
            [0x01, 0, 0, 0],
        ),
        (
            AURA_COEFF_PCT_MOD,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_ADD_PCT_MODIFIER,
            50,
            SpellModOp::BonusCoefficient as i32,
            [0x01, 0, 0, 0],
        ),
        (
            AURA_OTHER_FAMILY_MOD,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_ADD_PCT_MODIFIER,
            500,
            SpellModOp::HealingAndDamage as i32,
            [0x01, 0, 0, 0],
        ),
        (
            AURA_AUTOATTACK_MOD,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_AUTOATTACK_DAMAGE,
            100,
            0,
            [0; 4],
        ),
        (
            AURA_VERSUS_UNDEAD_FLAT,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_DAMAGE_DONE_CREATURE,
            10,
            32,
            [0; 4],
        ),
        (
            AURA_VERSUS_UNDEAD_AP,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_MELEE_ATTACK_POWER_VERSUS,
            7,
            32,
            [0; 4],
        ),
        (
            AURA_VERSUS_UNDEAD_PCT,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_DAMAGE_DONE_VERSUS,
            10,
            32,
            [0; 4],
        ),
        (
            AURA_MECH_DMG_PCT,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_DAMAGE_DONE_FOR_MECHANIC,
            20,
            15,
            [0; 4],
        ),
    ];

    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|&(id, ..)| (id, 0)),
    );
    let mut effects = Vec::with_capacity(specs.len());
    for (idx, &(id, eff, aura, bp, misc1, mask)) in specs.iter().enumerate() {
        base.insert(
            id as i32,
            spell_info_with_aura(id as i32, eff, aura, bp, misc1, mask),
        );
        effects.push(db2_eff((idx + 1) as u32, id, eff, aura, bp, misc1, mask));
    }

    let categories = vec![SpellCategoriesEntry {
        id: 1,
        spell_id: SPELL_HOLY_STRIKE,
        difficulty_id: 0,
        category: 0,
        defense_type: 2,
        dispel_type: 0,
        mechanic: 15, // Bleed mechanic
        prevention_type: 0,
        start_recovery_category: 0,
        charge_category: 0,
    }];
    let mut ignored_attrs = [0i32; 15];
    ignored_attrs[6] = SPELL_ATTR6_IGNORE_CASTER_DAMAGE_MODIFIERS as i32;
    let misc_entries = vec![
        SpellMiscEntry {
            id: 1,
            spell_id: SPELL_FIRE_NUKE,
            school_mask: 0x04,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 2,
            spell_id: SPELL_HOLY_STRIKE,
            school_mask: 0x02,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 3,
            spell_id: SPELL_HOLY_STRIKE_IGNORED,
            attributes: ignored_attrs,
            school_mask: 0x02,
            ..Default::default()
        },
    ];
    let (spell_store, spell_misc_store) = hydrate_store(base, categories, misc_entries, effects);

    let class_opts = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_FIRE_NUKE as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_HOLY_STRIKE as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: AURA_FLAT_DMG_MOD as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 4,
            spell_id: AURA_PCT_DMG_MOD as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 5,
            spell_id: AURA_COEFF_PCT_MOD as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 6,
            spell_id: AURA_OTHER_FAMILY_MOD as i32,
            modal_next_spell: 0,
            spell_class_set: 8,
            spell_class_mask: [0; 4],
        },
    ]));

    let mut undead_tpl = CreatureTemplateLifecycleRecordLikeCpp::default();
    undead_tpl.entry = 50_139;
    undead_tpl.creature_type = 6; // Undead -> mask 1 << 5 = 32
    let lifecycle_store = Arc::new(CreatureTemplateLifecycleStoreLikeCpp::from_templates([
        undead_tpl,
    ]));

    session.set_spell_store(spell_store);
    session.set_spell_misc_store(spell_misc_store);
    session.set_spell_class_options_store(class_opts);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_ids([])));
    session.set_creature_template_lifecycle_store_like_cpp(lifecycle_store);
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);

    // Seed player effective combat stats (SP = 100, Holy ModDamageDonePercent[1] = 1.5, Fire [2] = 1.0) + active auras.
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(p_guid)
            .unwrap();
        p.set_player_aura_authority_complete_like_cpp(true);
        let mut stats = PlayerEffectiveCombatStatsLikeCpp::default();
        stats.spell_power = 100;
        stats.mod_damage_done_percent = [1.0, 1.5, 1.0, 1.0, 1.0, 1.0, 1.0];
        p.replace_effective_combat_stats_like_cpp(stats);
        let auras = &mut p.unit_mut().subsystems_mut().auras;
        for (slot, (id, amt)) in [
            (AURA_FLAT_DMG_MOD, 20),
            (AURA_PCT_DMG_MOD, 25),
            (AURA_COEFF_PCT_MOD, 50),
            (AURA_OTHER_FAMILY_MOD, 500), // wrong family -> ignored!
            (AURA_AUTOATTACK_MOD, 100),   // white swing only!
            (AURA_VERSUS_UNDEAD_FLAT, 10),
            (AURA_VERSUS_UNDEAD_AP, 7),
            (AURA_VERSUS_UNDEAD_PCT, 10),
            (AURA_MECH_DMG_PCT, 20),
        ]
        .into_iter()
        .enumerate()
        {
            auras.insert_runtime_application_like_cpp(aura_app(slot as u8, id as i32, p_guid, amt));
        }
    }

    // 1. SpellDamageBonusDone on SPELL_FIRE_NUKE:
    //    base=100, coeff=0.50 boosted +50% by SpellModOp::BonusCoefficient -> 0.75 -> SP bonus = 75 -> 175
    //    DoneTotalMod: Fire=1.0 * versus_undead(1.10) = 1.10 -> tmpDamage = 192.5
    //    SpellModOp::HealingAndDamage: (192.5 + 20) * 1.25 = 265.625 -> 265
    let spell_dmg = represented_spell_damage_bonus_done_like_cpp(
        &session,
        SPELL_FIRE_NUKE as i32,
        0,
        p_guid,
        c_guid,
        0.5,
        0.0,
        100,
    );
    assert_eq!(spell_dmg, 265);

    // 2. MeleeDamageBonusDone on SPELL_HOLY_STRIKE (non-physical Holy school = 0x02, mechanic = 15, ap_mult = 2.0):
    //    flat = 10 (102) + int32((7 + 7) / 3.5 * 2.0) = 10 + 8 = 18
    //    pct = 1.5 (Holy ModDamageDonePercent) * 1.10 (168) * 1.20 (276 mechanic 15) = 1.98 (NO 100% autoattack!)
    //    damage_f = (100 + 18) * 1.98 = 233.64
    //    SpellModOp::HealingAndDamage: (233.64 + 20) * 1.25 = 317.05 -> 317
    let holy_melee = represented_melee_damage_bonus_done_like_cpp(
        &session,
        SPELL_HOLY_STRIKE as i32,
        0,
        p_guid,
        c_guid,
        false,
        2.0,
        100,
    );
    assert_eq!(holy_melee, 317);

    // 3. SPELL_ATTR6_IGNORE_CASTER_DAMAGE_MODIFIERS skips non-physical school 1.5x (and no class options -> no spellmod):
    //    flat = 18, pct = 1.10 (168 only) -> (100 + 18) * 1.10 = 129.8 -> 129
    let ignored_holy = represented_melee_damage_bonus_done_like_cpp(
        &session,
        SPELL_HOLY_STRIKE_IGNORED as i32,
        0,
        p_guid,
        c_guid,
        false,
        2.0,
        100,
    );
    assert_eq!(ignored_holy, 129);
}

#[test]
fn vital_and_stat_auras_deduplicate_exclusive_same_effect_stack_groups_like_cpp() {
    let p_guid = ObjectGuid::create_player(1, 139_201);
    const HP_FLAT_WEAK: i32 = 91_001;
    const HP_FLAT_STRONG: i32 = 91_002;
    const HP_FLAT_UNGROUPED: i32 = 91_003;
    const HP_PCT_WEAK: i32 = 91_004;
    const HP_PCT_STRONG: i32 = 91_005;
    const MANA_FLAT_WEAK: i32 = 91_006;
    const MANA_FLAT_STRONG: i32 = 91_007;
    const MANA_PCT_WEAK: i32 = 91_008;
    const MANA_PCT_STRONG: i32 = 91_009;

    let defs = [
        (HP_FLAT_WEAK, SPELL_AURA_MOD_INCREASE_HEALTH, 500, 0),
        (HP_FLAT_STRONG, SPELL_AURA_MOD_INCREASE_HEALTH, 800, 0),
        (HP_FLAT_UNGROUPED, SPELL_AURA_MOD_INCREASE_HEALTH, 200, 0),
        (HP_PCT_WEAK, SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT, 10, 0),
        (HP_PCT_STRONG, SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT, 20, 0),
        (
            MANA_FLAT_WEAK,
            SPELL_AURA_MOD_INCREASE_ENERGY,
            300,
            PowerType::Mana as i32,
        ),
        (
            MANA_FLAT_STRONG,
            SPELL_AURA_MOD_INCREASE_ENERGY,
            600,
            PowerType::Mana as i32,
        ),
        (
            MANA_PCT_WEAK,
            SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT,
            15,
            PowerType::Mana as i32,
        ),
        (
            MANA_PCT_STRONG,
            SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT,
            25,
            PowerType::Mana as i32,
        ),
    ];
    let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store(
        defs.iter().map(|&(id, ..)| (id as u32, 0)),
    );
    let mut auras = HashMap::new();
    for (slot, &(id, aura_type, amt, misc1)) in defs.iter().enumerate() {
        spell_store.insert(
            id,
            spell_info_with_aura(id, SPELL_EFFECT_APPLY_AURA, aura_type, amt, misc1, [0; 4]),
        );
        auras.insert(slot as u8, aura_app(slot as u8, id, p_guid, amt));
    }

    let group_store = SpellGroupStoreLikeCpp {
        spell_entries_by_group_id: BTreeMap::from([
            (1001, vec![HP_FLAT_WEAK, HP_FLAT_STRONG]),
            (1002, vec![HP_PCT_WEAK, HP_PCT_STRONG]),
            (1003, vec![MANA_FLAT_WEAK, MANA_FLAT_STRONG]),
            (1004, vec![MANA_PCT_WEAK, MANA_PCT_STRONG]),
        ]),
        group_ids_by_spell_id: BTreeMap::from([
            (HP_FLAT_WEAK as u32, vec![1001]),
            (HP_FLAT_STRONG as u32, vec![1001]),
            (HP_PCT_WEAK as u32, vec![1002]),
            (HP_PCT_STRONG as u32, vec![1002]),
            (MANA_FLAT_WEAK as u32, vec![1003]),
            (MANA_FLAT_STRONG as u32, vec![1003]),
            (MANA_PCT_WEAK as u32, vec![1004]),
            (MANA_PCT_STRONG as u32, vec![1004]),
        ]),
    };
    let chain_store = SpellChainStoreLikeCpp::default();
    let stack_rules = SpellGroupStackRuleStoreLikeCpp {
        stack_rule_by_group_id: BTreeMap::from([
            (1001, SpellGroupStackRuleLikeCpp::ExclusiveSameEffect),
            (1002, SpellGroupStackRuleLikeCpp::ExclusiveSameEffect),
            (1003, SpellGroupStackRuleLikeCpp::ExclusiveSameEffect),
            (1004, SpellGroupStackRuleLikeCpp::ExclusiveSameEffect),
        ]),
        same_effect_stack_by_group_id: BTreeMap::from([
            (1001, BTreeSet::from([SPELL_AURA_MOD_INCREASE_HEALTH])),
            (
                1002,
                BTreeSet::from([SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT]),
            ),
            (1003, BTreeSet::from([SPELL_AURA_MOD_INCREASE_ENERGY])),
            (
                1004,
                BTreeSet::from([SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT]),
            ),
        ]),
    };
    let races = ChrRacesStore::from_entries([]);
    let catalogs = PlayerStatAuraCatalogs::new(
        &spell_store,
        None,
        Some(&races),
        Some(&group_store),
        Some(&chain_store),
        Some(&stack_rules),
    );
    let view = PlayerStatAuraView::new(&auras, catalogs).unwrap();

    // Only strongest in group 1001 (800) + ungrouped (200) = 1000.
    assert_eq!(
        view.total_aura_modifier(SPELL_AURA_MOD_INCREASE_HEALTH),
        1000.0
    );
    // Only strongest in group 1002 (20%) = 1.20.
    assert!(
        (view.total_aura_multiplier(SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT) - 1.20).abs() < 1e-5
    );
    // Only strongest in group 1003 (600) for Mana.
    assert_eq!(
        view.total_aura_modifier_by_type_and_misc_value(
            SPELL_AURA_MOD_INCREASE_ENERGY,
            PowerType::Mana as i32
        ),
        600
    );
    // Only strongest in group 1004 (25%) for Mana = 1.25.
    assert!(
        (view.total_aura_multiplier_by_type_and_misc_value(
            SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT,
            PowerType::Mana as i32
        ) - 1.25)
            .abs()
            < 1e-5
    );
}

#[tokio::test]
async fn live_pvp_spell_kill_rewards_honor_with_aura_212_emits_pvp_credit_on_realm_and_enforces_gates()
 {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let killer_guid = ObjectGuid::create_player(1, 139_301);
    let victim_horde = ObjectGuid::create_player(1, 139_302);
    let victim_no_pvp = ObjectGuid::create_player(1, 139_303);
    let victim_ally = ObjectGuid::create_player(1, 139_304);
    let victim_gray = ObjectGuid::create_player(1, 139_305);
    let victim_inactive_case = ObjectGuid::create_player(1, 139_306);
    let map_wsg: u16 = 489; // Warsong Gulch (non-arena BG)
    let instance_id: u32 = 139_489;

    let (mut killer_session, inst_rx, realm_rx) =
        make_session_with_player(&manager, killer_guid, map_wsg, instance_id, 1, 80); // Alliance Human 80
    let _ = make_session_with_player(&manager, victim_horde, map_wsg, instance_id, 2, 80); // Horde Orc 80
    let _ = make_session_with_player(&manager, victim_no_pvp, map_wsg, instance_id, 2, 80);
    let _ = make_session_with_player(&manager, victim_ally, map_wsg, instance_id, 1, 80);
    let _ = make_session_with_player(&manager, victim_gray, map_wsg, instance_id, 2, 50); // Gray to 80
    let _ = make_session_with_player(&manager, victim_inactive_case, map_wsg, instance_id, 2, 80);

    const AURA_HONOR_20: u32 = 92_001;
    const AURA_HONOR_50: u32 = 92_002;
    const AURA_RES_SICK: u32 = 92_003;
    const SPELL_KILL_BLAST: u32 = 92_010;

    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store([
        (AURA_HONOR_20, 0),
        (AURA_HONOR_50, 0),
        (AURA_RES_SICK, 0),
        (SPELL_KILL_BLAST, 0),
    ]);
    base.insert(
        AURA_HONOR_20 as i32,
        spell_info_with_aura(
            AURA_HONOR_20 as i32,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_HONOR_GAIN_PCT,
            20,
            0,
            [0; 4],
        ),
    );
    base.insert(
        AURA_HONOR_50 as i32,
        spell_info_with_aura(
            AURA_HONOR_50 as i32,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_HONOR_GAIN_PCT,
            50,
            0,
            [0; 4],
        ),
    );
    base.insert(
        AURA_RES_SICK as i32,
        spell_info_with_aura(
            AURA_RES_SICK as i32,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_NO_PVP_CREDIT,
            0,
            0,
            [0; 4],
        ),
    );
    base.insert(
        SPELL_KILL_BLAST as i32,
        spell_info_with_aura(
            SPELL_KILL_BLAST as i32,
            SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            15_000,
            0,
            [0; 4],
        ),
    );
    let spell_store = Arc::new(base);

    let map_store = Arc::new(MapStore::from_entries([
        MapEntry {
            id: 0,
            instance_type: MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 489,
            instance_type: MAP_BATTLEGROUND,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 559,
            instance_type: MAP_ARENA,
            expansion_id: 1,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]));
    killer_session.set_spell_store(Arc::clone(&spell_store));
    killer_session.set_map_store(Arc::clone(&map_store));
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut killer_session, true);

    // Apply two MOD_HONOR_GAIN_PCT auras (+20% and +50% -> non-stacking max positive = +50%) on killer,
    // title 5 (rank 9) on victim_horde, and NO_PVP_CREDIT on victim_no_pvp.
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr
            .find_map_mut(u32::from(map_wsg), instance_id)
            .unwrap()
            .map_mut();
        let k = map.get_typed_player_mut(killer_guid).unwrap();
        k.set_player_aura_authority_complete_like_cpp(true);
        for (slot, id, amt) in [(0u8, AURA_HONOR_20, 20), (1u8, AURA_HONOR_50, 50)] {
            k.unit_mut()
                .subsystems_mut()
                .auras
                .insert_runtime_application_like_cpp(aura_app(slot, id as i32, killer_guid, amt));
            k.unit_mut()
                .subsystems_mut()
                .auras
                .applied_aura_types
                .entry(SPELL_AURA_MOD_HONOR_GAIN_PCT)
                .or_default()
                .push(AppliedAuraRef::new(id, killer_guid, slot, 1));
        }
        let v = map.get_typed_player_mut(victim_horde).unwrap();
        v.set_chosen_title_like_cpp(5); // rank = 5 + 4 = 9
        let v_np = map.get_typed_player_mut(victim_no_pvp).unwrap();
        v_np.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(aura_app(
                0,
                AURA_RES_SICK as i32,
                victim_no_pvp,
                0,
            ));
    }

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let base_honor = calculate_honorable_kill_honor_like_cpp(80, 80, 1).unwrap();
    assert_eq!(base_honor, 124);
    let expected_honor = ((base_honor as f32) * 1.5_f32) as u32;
    assert_eq!(expected_honor, 186);

    // 1. Valid enemy PvP kill in WSG -> grants boosted honor, emits SMSG_PVP_CREDIT on realm, records BG kill.
    killer_session
        .apply_damage_from_caster_like_cpp(
            &item_gen,
            Some(SPELL_KILL_BLAST as i32),
            killer_guid,
            victim_horde,
            15_000,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();

    let inst_pkts = drain_opcodes(&inst_rx);
    assert!(
        inst_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellNonMeleeDamageLog as u16)
    );
    assert!(
        !inst_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PvpCredit as u16),
        "SMSG_PVP_CREDIT must NOT route on instance channel"
    );
    assert!(
        inst_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CriteriaUpdate as u16),
        "EarnHonorableKill criteria update must be emitted by reward_honorable_kill_like_cpp"
    );

    let realm_pkts = drain_opcodes(&realm_rx);
    let (_, credit_bytes) = realm_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PvpCredit as u16)
        .expect("honorable PvP kill must emit SMSG_PVP_CREDIT on CONNECTION_TYPE_REALM");
    let mut pkt = WorldPacket::from_bytes(credit_bytes);
    assert_eq!(pkt.read_int32().unwrap(), expected_honor as i32);
    assert_eq!(pkt.read_int32().unwrap(), expected_honor as i32);
    assert_eq!(pkt.read_packed_guid().unwrap(), victim_horde);
    assert_eq!(pkt.read_int32().unwrap(), 9);

    let bg_score = wow_world_instances::bg_match_player_score_snapshot_like_cpp(
        map_wsg,
        instance_id,
        killer_guid,
    );
    assert_eq!(bg_score.killing_blows, 1);
    assert_eq!(bg_score.honorable_kills, 1);
    assert_eq!(bg_score.bonus_honor, expected_honor);

    // 2. Negative gates: NO_PVP_CREDIT, same-faction, and gray-level kills emit NO SMSG_PVP_CREDIT.
    for victim in [victim_no_pvp, victim_ally, victim_gray] {
        killer_session
            .apply_damage_from_caster_like_cpp(
                &item_gen,
                Some(SPELL_KILL_BLAST as i32),
                killer_guid,
                victim,
                15_000,
                ObjectGuid::EMPTY,
                0,
            )
            .await
            .unwrap();
    }
    let _ = drain_opcodes(&inst_rx);
    let denied_realm = drain_opcodes(&realm_rx);
    assert!(
        !denied_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PvpCredit as u16),
        "NO_PVP_CREDIT, same-faction, and gray kills must not emit SMSG_PVP_CREDIT"
    );

    // 3. SPELL_AURA_PLAYER_INACTIVE (43681) on killer denies PvP credit.
    {
        let mut mgr = manager.lock().unwrap();
        let k = mgr
            .find_map_mut(u32::from(map_wsg), instance_id)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(killer_guid)
            .unwrap();
        k.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(aura_app(
                2,
                43_681, // SPELL_AURA_PLAYER_INACTIVE
                killer_guid,
                0,
            ));
    }
    killer_session
        .apply_damage_from_caster_like_cpp(
            &item_gen,
            Some(SPELL_KILL_BLAST as i32),
            killer_guid,
            victim_inactive_case,
            15_000,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    let _ = drain_opcodes(&inst_rx);
    assert!(
        !drain_opcodes(&realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PvpCredit as u16),
        "SPELL_AURA_PLAYER_INACTIVE killer must not receive SMSG_PVP_CREDIT"
    );

    // 4. Arena map (559, MAP_ARENA) denies PvP credit.
    let arena_killer = ObjectGuid::create_player(1, 139_311);
    let arena_victim = ObjectGuid::create_player(1, 139_312);
    let (mut arena_session, _a_inst, arena_realm_rx) =
        make_session_with_player(&manager, arena_killer, 559, 139_559, 1, 80);
    let _ = make_session_with_player(&manager, arena_victim, 559, 139_559, 2, 80);
    arena_session.set_spell_store(spell_store);
    arena_session.set_map_store(map_store);
    arena_session
        .apply_damage_from_caster_like_cpp(
            &item_gen,
            Some(SPELL_KILL_BLAST as i32),
            arena_killer,
            arena_victim,
            15_000,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    assert!(
        !drain_opcodes(&arena_realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PvpCredit as u16),
        "Arena kills must not emit SMSG_PVP_CREDIT"
    );
}
