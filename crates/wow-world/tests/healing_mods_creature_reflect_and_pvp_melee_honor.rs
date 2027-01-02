// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.143 end-to-end integration tests (`L4` / `#48`):
//! 1. `Unit::SpellHealingBonusDone`: `SPELLFAMILY_POTION (13)` early return,
//!    `SpellModOp::BonusCoefficient (24)` (`107`/`108`), `SpellModOp::HealingAndDamage (0)`,
//!    and `IsAffectingSpell`-filtered `SPELL_AURA_MOD_HEALING_DONE_PCT_VERSUS_TARGET_HEALTH (405)`.
//! 2. Creature-side `SpellReflect` (`28`/`74` DB2 runtime), `SPELL_ATTR1_NO_REFLECTION`,
//!    `SPELL_ATTR7_REFLECTION_ONLY_DEFENDS`, `SMSG_SPELL_MISS_LOG(Reflect = 11 / Deflect = 9)`,
//!    `DeflectSpells (287)` front-arc `HasInArc(M_PI)` + `SPELL_AURA_IGNORE_HIT_DIRECTION (288)`,
//!    and `MagicSpellHitResult` mechanic resist (`117` -> `Resist = 2`).
//! 3. Live PvP melee `CMSG_ATTACK_SWING` on player target + `ApplyPlayerMeleeResultLikeCpp`
//!    lethal hit awarding `Player::RewardHonor` (`+212` aura), `SMSG_PVP_CREDIT` (REALM),
//!    `SMSG_ATTACK_STOP`, and BG scoreboard damage/kill credit (with same-faction negative gate).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes, SpellModOp};
use wow_core::{ObjectGuid, Position};
use wow_data::map::{MAP_BATTLEGROUND, MAP_COMMON};
use wow_data::spell::attributes::{SPELL_ATTR1_NO_REFLECTION, SPELL_ATTR7_REFLECTION_ONLY_DEFENDS};
use wow_data::spell::aura_types::{
    SPELL_AURA_ADD_FLAT_MODIFIER, SPELL_AURA_ADD_PCT_MODIFIER, SPELL_AURA_DEFLECT_SPELLS,
    SPELL_AURA_IGNORE_HIT_DIRECTION, SPELL_AURA_MOD_HEALING_DONE_PCT_VERSUS_TARGET_HEALTH,
    SPELL_AURA_MOD_HONOR_GAIN_PCT, SPELL_AURA_MOD_MECHANIC_RESISTANCE,
    SPELL_AURA_REFLECT_SPELLS_SCHOOL,
};
use wow_data::spell::spell_effect_types::{SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_SCHOOL_DAMAGE};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, MapEntry, MapStore, SpellCategoryStore,
    SpellClassOptionsEntry, SpellClassOptionsStore, SpellEffectInfo, SpellInfo,
    SpellXSpellVisualStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, Creature, MapObjectRecord, Player,
    PlayerEffectiveCombatStatsLikeCpp, RepresentedAuraEffectAmountLikeCpp,
};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::session::mailbox::{
    ApplyPlayerMeleeResultLikeCppCommand, PlayerMeleeSwingLikeCpp, SessionCommand,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_instances::{
    BG_MAP_WARSONG_GULCH_LIKE_CPP, bg_match_clear_instance_like_cpp,
    bg_match_player_score_snapshot_like_cpp,
};
use wow_world_spell::represented_spell_healing_bonus_done_like_cpp;
use wow_world_spell::spell_crit_and_resist::{
    SPELL_MISS_DEFLECT_LIKE_CPP, SPELL_MISS_REFLECT_LIKE_CPP, SPELL_MISS_RESIST_LIKE_CPP,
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

fn spell_miss_reasons(pkts: &[(u16, Vec<u8>)], expected_spell: i32) -> Vec<u8> {
    let mut out = Vec::new();
    for (op, body) in pkts {
        if *op != ServerOpcodes::SpellMissLog as u16 {
            continue;
        }
        let mut pkt = WorldPacket::from_bytes(body);
        if pkt.read_int32().ok() != Some(expected_spell) {
            continue;
        }
        let _ = pkt.read_packed_guid();
        if let Ok(count) = pkt.read_uint32() {
            for _ in 0..count {
                let _ = pkt.read_packed_guid();
                if let Ok(reason) = pkt.read_uint8() {
                    let _ = pkt.read_bit();
                    out.push(reason);
                }
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn db2_effect(
    id: u32,
    spell_id: i32,
    effect: u32,
    aura: i32,
    bp: i32,
    m1: i32,
    mech: i32,
    class_mask: [u32; 4],
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: aura as i16,
        effect_aura_period: 0,
        effect_attributes: 0,
        effect_amplitude: 0.0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_item_type: 0,
        effect_mechanic: mech,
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
        effect_radius_index: [0; 2],
        effect_spell_class_mask: class_mask,
        implicit_target: [1, 0],
    }
}

fn build_store(
    specs: Vec<(i32, u8, [i32; 15], SpellEffectDb2Entry)>,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|(id, _, _, _)| (*id as u32, 0u8)),
    );
    let (mut cats, mut miscs, mut effs) = (Vec::new(), Vec::new(), Vec::new());
    for (idx, (sid, school, attrs, eff)) in specs.into_iter().enumerate() {
        store.insert(
            sid,
            SpellInfo {
                spell_id: sid,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: eff.effect,
                effect_base_points: eff.effect_base_points,
                effect_bonus_coefficient: 0.0,
                aura_type: (eff.effect_aura != 0).then_some(i32::from(eff.effect_aura)),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: eff.effect,
                    effect_aura: i32::from(eff.effect_aura),
                    effect_base_points: eff.effect_base_points,
                    effect_misc_value_1: eff.effect_misc_value[0],
                    effect_spell_class_mask: eff.effect_spell_class_mask,
                    ..Default::default()
                }],
            },
        );
        effs.push(eff);
        cats.push(SpellCategoriesEntry {
            id: (idx + 1) as u32,
            spell_id: sid as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 1, // SPELL_DAMAGE_CLASS_MAGIC
            dispel_type: 0,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
        });
        miscs.push(SpellMiscEntry {
            id: (idx + 1) as u32,
            attributes: attrs,
            difficulty_id: 0,
            casting_time_index: 0,
            duration_index: 0,
            range_index: 0,
            school_mask: school,
            speed: 0.0,
            launch_delay: 0.0,
            min_duration: 0.0,
            spell_icon_file_data_id: 0,
            active_icon_file_data_id: 0,
            content_tuning_id: 0,
            show_future_spell_player_condition_id: 0,
            spell_id: sid as u32,
        });
    }
    let misc_store = Arc::new(SpellMiscStore::from_entries(miscs.clone()));
    let hydrated = Arc::new(store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(cats),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries(effs),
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

fn aura_app(slot: u8, spell_id: i32, caster: ObjectGuid, amount: i32) -> AuraApplicationLikeCpp {
    AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid: caster,
        slot,
        duration_total: 60_000,
        duration_remaining: 60_000,
        stack_count: 1,
        aura_flags: 0,
        effect_mask: 0x01,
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

#[allow(clippy::too_many_arguments)]
fn make_session(
    account_id: u32,
    player_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    race: u8,
    spell_store: Arc<wow_data::SpellStore>,
    spell_misc_store: Arc<SpellMiscStore>,
    class_options: Arc<SpellClassOptionsStore>,
) -> (
    WorldSession,
    Arc<Mutex<MapManager>>,
    wow_map::PlayerHandle,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(u32::from(map_id), instance_id);
        let mut player = Box::new(Player::new(Some(1), false));
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().set_race(race);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(5_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(
            h,
            MapKey::new(u32::from(map_id), instance_id),
            Position::new(10.0, 10.0, 0.0, 0.0),
        )
        .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let (rtx, rrx) = flume::unbounded();
    let mut session = WorldSession::new(
        account_id,
        format!("P2143_{account_id}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
        core.install_realm_send_channel_for_test(rtx);
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.spell_catalogs.spell_misc_store = Some(spell_misc_store);
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
        cat.maps.store = Some(Arc::new(MapStore::from_entries([MapEntry {
            id: u32::from(map_id),
            instance_type: if map_id == BG_MAP_WARSONG_GULCH_LIKE_CPP {
                MAP_BATTLEGROUND
            } else {
                MAP_COMMON
            },
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }])));
    }
    session.set_spell_category_store(Arc::new(SpellCategoryStore::from_entries([])));
    session.set_spell_class_options_store(class_options);
    wow_world::session::install_serverside_spell_catalog(
        &mut session,
        Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
    );
    session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
        spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
        ..Default::default()
    });
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_state(SessionState::LoggedIn);
    (session, manager, handle, srx, rrx)
}

#[test]
fn p2_143_spell_healing_bonus_done_applies_spell_mods_potion_gate_and_405_filter() {
    const SPELL_HEAL_A: i32 = 143_001;
    const SPELL_HEAL_B: i32 = 143_002;
    const SPELL_POTION: i32 = 143_003;
    const AURA_MOD_COEFF: i32 = 143_010;
    const AURA_MOD_HEAL_PCT: i32 = 143_011;
    const AURA_VS_HP: i32 = 143_012;

    let (spell_store, spell_misc_store) = build_store(vec![
        (
            SPELL_HEAL_A,
            0x02,
            [0; 15],
            db2_effect(
                1,
                SPELL_HEAL_A,
                SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                100,
                0,
                0,
                [0; 4],
            ),
        ),
        (
            SPELL_HEAL_B,
            0x02,
            [0; 15],
            db2_effect(
                2,
                SPELL_HEAL_B,
                SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                100,
                0,
                0,
                [0; 4],
            ),
        ),
        (
            SPELL_POTION,
            0x02,
            [0; 15],
            db2_effect(
                3,
                SPELL_POTION,
                SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                100,
                0,
                0,
                [0; 4],
            ),
        ),
        (
            AURA_MOD_COEFF,
            0x02,
            [0; 15],
            db2_effect(
                4,
                AURA_MOD_COEFF,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_ADD_FLAT_MODIFIER,
                25,
                SpellModOp::BonusCoefficient as i32,
                0,
                [0x1, 0, 0, 0],
            ),
        ),
        (
            AURA_MOD_HEAL_PCT,
            0x02,
            [0; 15],
            db2_effect(
                5,
                AURA_MOD_HEAL_PCT,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_ADD_PCT_MODIFIER,
                20,
                SpellModOp::HealingAndDamage as i32,
                0,
                [0x1, 0, 0, 0],
            ),
        ),
        (
            AURA_VS_HP,
            0x02,
            [0; 15],
            db2_effect(
                6,
                AURA_VS_HP,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_HEALING_DONE_PCT_VERSUS_TARGET_HEALTH,
                50,
                0,
                0,
                [0x1, 0, 0, 0],
            ),
        ),
    ]);
    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_HEAL_A,
            modal_next_spell: 0,
            spell_class_set: 6,
            spell_class_mask: [0x1, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_HEAL_B,
            modal_next_spell: 0,
            spell_class_set: 6,
            spell_class_mask: [0x2, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: SPELL_POTION,
            modal_next_spell: 0,
            spell_class_set: 13,
            spell_class_mask: [0x1, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 4,
            spell_id: AURA_MOD_COEFF,
            modal_next_spell: 0,
            spell_class_set: 6,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 5,
            spell_id: AURA_MOD_HEAL_PCT,
            modal_next_spell: 0,
            spell_class_set: 6,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 6,
            spell_id: AURA_VS_HP,
            modal_next_spell: 0,
            spell_class_set: 6,
            spell_class_mask: [0; 4],
        },
    ]));

    let p_guid = ObjectGuid::create_player(1, 143_001);
    let (session, manager, handle, _srx, _rrx) = make_session(
        143_001,
        p_guid,
        0,
        0,
        1,
        spell_store,
        spell_misc_store,
        class_options,
    );
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.set_player_aura_authority_complete_like_cpp(true);
            let mut snap = PlayerEffectiveCombatStatsLikeCpp::default();
            snap.mod_healing_done_percent = 1.0;
            snap.spell_power = 200;
            p.replace_effective_combat_stats_like_cpp(snap);
            p.insert_player_visible_aura_like_cpp(aura_app(0, AURA_MOD_COEFF, p_guid, 25));
            p.insert_player_visible_aura_like_cpp(aura_app(1, AURA_MOD_HEAL_PCT, p_guid, 20));
            p.insert_player_visible_aura_like_cpp(aura_app(2, AURA_VS_HP, p_guid, 50));
        })
        .unwrap();

    // SPELL_HEAL_A (mask 0x1, target at 50% HP):
    // eff_coeff = (50 + 25) / 100 = 0.75 -> done_total = 200 * 0.75 = 150
    // 405 vs 50% missing HP -> 1 + (50 * 50 / 100) / 100 = 1.25
    // (100 + 150) * 1.25 = 312.5 -> * 1.20 (SpellModOp::HealingAndDamage) = 375
    assert_eq!(
        represented_spell_healing_bonus_done_like_cpp(
            &session,
            SPELL_HEAL_A,
            p_guid,
            p_guid,
            0.50,
            0.0,
            100
        ),
        375
    );
    // SPELL_HEAL_B (mask 0x2): none of the mask-0x1 mods or 405 apply -> 100 + 200 * 0.50 = 200.
    assert_eq!(
        represented_spell_healing_bonus_done_like_cpp(
            &session,
            SPELL_HEAL_B,
            p_guid,
            p_guid,
            0.50,
            0.0,
            100
        ),
        200
    );
    // SPELL_POTION (SPELLFAMILY_POTION = 13): skips ALL bonus healing -> raw 100.
    assert_eq!(
        represented_spell_healing_bonus_done_like_cpp(
            &session,
            SPELL_POTION,
            p_guid,
            p_guid,
            0.50,
            0.0,
            100
        ),
        100
    );
}

#[tokio::test]
async fn p2_143_creature_spell_reflect_deflect_facing_and_mechanic_resist() {
    const SPELL_FIRE: i32 = 143_101;
    const SPELL_FROST: i32 = 143_102;
    const SPELL_FIRE_NO_REFLECT: i32 = 143_103;
    const SPELL_FIRE_ONLY_DEFENDS: i32 = 143_104;
    const SPELL_SNARE_MAGIC: i32 = 143_105;
    const AURA_REFLECT_FIRE: i32 = 143_110;
    const AURA_DEFLECT_100: i32 = 143_111;
    const AURA_IGNORE_DIR: i32 = 143_112;
    const AURA_MECH_RESIST_SNARE: i32 = 143_113;

    let mut no_reflect = [0i32; 15];
    no_reflect[1] = SPELL_ATTR1_NO_REFLECTION as i32;
    let mut only_defends = [0i32; 15];
    only_defends[7] = SPELL_ATTR7_REFLECTION_ONLY_DEFENDS as i32;

    let (spell_store, spell_misc_store) = build_store(vec![
        (
            SPELL_FIRE,
            0x04,
            [0; 15],
            db2_effect(
                1,
                SPELL_FIRE,
                SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                200,
                0,
                0,
                [0; 4],
            ),
        ),
        (
            SPELL_FROST,
            0x10,
            [0; 15],
            db2_effect(
                2,
                SPELL_FROST,
                SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                200,
                0,
                0,
                [0; 4],
            ),
        ),
        (
            SPELL_FIRE_NO_REFLECT,
            0x04,
            no_reflect,
            db2_effect(
                3,
                SPELL_FIRE_NO_REFLECT,
                SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                200,
                0,
                0,
                [0; 4],
            ),
        ),
        (
            SPELL_FIRE_ONLY_DEFENDS,
            0x04,
            only_defends,
            db2_effect(
                4,
                SPELL_FIRE_ONLY_DEFENDS,
                SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                200,
                0,
                0,
                [0; 4],
            ),
        ),
        (
            SPELL_SNARE_MAGIC,
            0x10,
            [0; 15],
            db2_effect(
                5,
                SPELL_SNARE_MAGIC,
                SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                200,
                0,
                11,
                [0; 4],
            ),
        ),
        (
            AURA_REFLECT_FIRE,
            0x01,
            [0; 15],
            db2_effect(
                6,
                AURA_REFLECT_FIRE,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_REFLECT_SPELLS_SCHOOL,
                100,
                0x04,
                0,
                [0; 4],
            ),
        ),
        (
            AURA_DEFLECT_100,
            0x01,
            [0; 15],
            db2_effect(
                7,
                AURA_DEFLECT_100,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_DEFLECT_SPELLS,
                100,
                0,
                0,
                [0; 4],
            ),
        ),
        (
            AURA_IGNORE_DIR,
            0x01,
            [0; 15],
            db2_effect(
                8,
                AURA_IGNORE_DIR,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_IGNORE_HIT_DIRECTION,
                0,
                0,
                0,
                [0; 4],
            ),
        ),
        (
            AURA_MECH_RESIST_SNARE,
            0x01,
            [0; 15],
            db2_effect(
                9,
                AURA_MECH_RESIST_SNARE,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_MECHANIC_RESISTANCE,
                100,
                11,
                0,
                [0; 4],
            ),
        ),
    ]);

    let p_guid = ObjectGuid::create_player(1, 143_100);
    let c_guid = ObjectGuid::create_creature_like_cpp(0, 0, 94_301, 94_301);
    let (mut session, manager, handle, srx, _rrx) = make_session(
        143_100,
        p_guid,
        0,
        0,
        1,
        spell_store,
        spell_misc_store,
        Arc::new(SpellClassOptionsStore::from_entries([])),
    );
    {
        let mut mgr = manager.lock().unwrap();
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(c_guid);
        c.unit_mut().world_mut().object_mut().set_entry(94_301);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut()
            .world_mut()
            .relocate(Position::new(12.0, 10.0, 0.0, 0.0)); // facing AWAY from player at (10,10)
        c.unit_mut().set_death_state(DeathState::Alive);
        c.unit_mut().set_level(80);
        c.unit_mut().set_max_health(50_000);
        c.unit_mut().set_health(50_000);
        c.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(aura_app(0, AURA_REFLECT_FIRE, c_guid, 100));
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }

    let hc = SessionHandlerCatalogsLikeCpp::default();
    async fn cast_on_creature(
        sess: &mut WorldSession,
        hc: &SessionHandlerCatalogsLikeCpp,
        c_guid: ObjectGuid,
        sid: i32,
    ) -> Result<bool, &'static str> {
        wow_world_spell::try_cast_server_normal_player_spell_with_generator_like_cpp(
            sess,
            hc.id_generators.item.as_ref(),
            hc.creature_spawns.as_ref(),
            sid,
            c_guid,
            wow_entities::SpellCastMetadata {
                trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
                ..Default::default()
            },
        )
        .await
    }

    // 1. Fire reflects via DB2 runtime aura 74 -> SpellMissLog(Reflect=11) + reflected damage to player!
    let hp_before = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| p.unit().data().health)
        .unwrap();
    let _ = drain_opcodes(&srx);
    assert_eq!(
        cast_on_creature(&mut session, &hc, c_guid, SPELL_FIRE).await,
        Ok(true)
    );
    let pkts = drain_opcodes(&srx);
    assert_eq!(
        spell_miss_reasons(&pkts, SPELL_FIRE),
        vec![SPELL_MISS_REFLECT_LIKE_CPP]
    );
    let hp_after = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| p.unit().data().health)
        .unwrap();
    assert!(
        hp_after < hp_before,
        "reflected fire spell must damage caster"
    );

    // 2. SPELL_ATTR7_REFLECTION_ONLY_DEFENDS -> Deflect (9), NO damage to caster!
    let _ = drain_opcodes(&srx);
    assert_eq!(
        cast_on_creature(&mut session, &hc, c_guid, SPELL_FIRE_ONLY_DEFENDS).await,
        Ok(true)
    );
    assert_eq!(
        spell_miss_reasons(&drain_opcodes(&srx), SPELL_FIRE_ONLY_DEFENDS),
        vec![SPELL_MISS_DEFLECT_LIKE_CPP]
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .with_player_like_cpp(handle, |p| p.unit().data().health)
            .unwrap(),
        hp_after
    );

    // 3. SPELL_ATTR1_NO_REFLECTION bypasses 100% Fire reflect and damages creature.
    let c_hp_0 = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(c_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(
        cast_on_creature(&mut session, &hc, c_guid, SPELL_FIRE_NO_REFLECT).await,
        Ok(true)
    );
    let c_hp_1 = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(c_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert!(
        c_hp_1 < c_hp_0,
        "NO_REFLECTION must bypass reflect and hit creature"
    );

    // 4. Replace creature aura with DEFLECT_SPELLS (287) +100%; creature faces AWAY (0.0) -> hits!
    {
        let mut mgr = manager.lock().unwrap();
        let c = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(c_guid)
            .unwrap();
        c.unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(0);
        c.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(aura_app(0, AURA_DEFLECT_100, c_guid, 100));
    }
    let _ = drain_opcodes(&srx);
    assert_eq!(
        cast_on_creature(&mut session, &hc, c_guid, SPELL_FROST).await,
        Ok(true)
    );
    assert!(
        spell_miss_reasons(&drain_opcodes(&srx), SPELL_FROST).is_empty(),
        "DeflectSpells must not trigger from behind without aura 288"
    );

    // 5. Add SPELL_AURA_IGNORE_HIT_DIRECTION (288) -> Deflect (9) even from behind!
    {
        let mut mgr = manager.lock().unwrap();
        let c = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(c_guid)
            .unwrap();
        c.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(aura_app(1, AURA_IGNORE_DIR, c_guid, 0));
    }
    let _ = drain_opcodes(&srx);
    assert_eq!(
        cast_on_creature(&mut session, &hc, c_guid, SPELL_FROST).await,
        Ok(true)
    );
    assert_eq!(
        spell_miss_reasons(&drain_opcodes(&srx), SPELL_FROST),
        vec![SPELL_MISS_DEFLECT_LIKE_CPP]
    );

    // 6. Mechanic resist (117) on magic spell -> SpellMissLog(Resist=2)!
    {
        let mut mgr = manager.lock().unwrap();
        let c = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(c_guid)
            .unwrap();
        c.unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(0);
        c.unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(1);
        c.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(aura_app(0, AURA_MECH_RESIST_SNARE, c_guid, 100));
    }
    let _ = drain_opcodes(&srx);
    assert_eq!(
        cast_on_creature(&mut session, &hc, c_guid, SPELL_SNARE_MAGIC).await,
        Ok(true)
    );
    assert_eq!(
        spell_miss_reasons(&drain_opcodes(&srx), SPELL_SNARE_MAGIC),
        vec![SPELL_MISS_RESIST_LIKE_CPP]
    );
}

#[tokio::test]
async fn p2_143_pvp_melee_attack_swing_and_kill_awards_honor_pvp_credit_and_bg_score() {
    const AURA_HONOR_50: i32 = 143_201;
    let bg_inst = 43_143_u32;
    bg_match_clear_instance_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, bg_inst);

    let (spell_store, spell_misc_store) = build_store(vec![(
        AURA_HONOR_50,
        0x01,
        [0; 15],
        db2_effect(
            1,
            AURA_HONOR_50,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_HONOR_GAIN_PCT,
            50,
            0,
            0,
            [0; 4],
        ),
    )]);
    let ally_guid = ObjectGuid::create_player(1, 143_201);
    let horde_guid = ObjectGuid::create_player(1, 143_202);
    let ally2_guid = ObjectGuid::create_player(1, 143_203);
    let (mut session, manager, ally_h, srx, rrx) = make_session(
        143_201,
        ally_guid,
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        bg_inst,
        1,
        spell_store,
        spell_misc_store,
        Arc::new(SpellClassOptionsStore::from_entries([])),
    );
    {
        let mut mgr = manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(ally_h, |p| {
            p.set_player_aura_authority_complete_like_cpp(true);
            p.unit_mut().set_health(10_000);
            p.insert_player_visible_aura_like_cpp(aura_app(0, AURA_HONOR_50, ally_guid, 50));
            p.unit_mut()
                .subsystems_mut()
                .auras
                .applied_aura_types
                .entry(SPELL_AURA_MOD_HONOR_GAIN_PCT)
                .or_default()
                .push(AppliedAuraRef::new(AURA_HONOR_50 as u32, ally_guid, 0, 1));
        })
        .unwrap();
        for (guid, race, title) in [(horde_guid, 2u8, 10i32), (ally2_guid, 1u8, 10i32)] {
            let mut v = Box::new(Player::new(Some(2), false));
            v.unit_mut().world_mut().object_mut().create(guid);
            v.unit_mut().set_race(race);
            v.unit_mut().set_class(1);
            v.unit_mut().set_level(80);
            v.unit_mut().set_max_health(1_000);
            v.unit_mut().set_health(1_000);
            v.unit_mut().set_death_state(DeathState::Alive);
            v.set_chosen_title_like_cpp(title);
            let vh = mgr.install_detached_player_like_cpp(v).unwrap();
            mgr.attach_player_like_cpp(
                vh,
                MapKey::new(u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP), bg_inst),
                Position::new(11.0, 10.0, 0.0, 0.0),
            )
            .unwrap();
        }
    }

    // 1. CMSG_ATTACK_SWING against enemy Horde player is accepted (not rejected as missing creature!).
    let hc = SessionHandlerCatalogsLikeCpp::default();
    let _ = drain_opcodes(&srx);
    let mut swing_pkt = WorldPacket::new_empty();
    swing_pkt.write_packed_guid(&horde_guid);
    swing_pkt.reset_read();
    let swing_entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::AttackSwing)
        .unwrap();
    (swing_entry.handler)(&mut session, &hc, swing_pkt).await;
    let swing_out = drain_opcodes(&srx);
    assert!(
        swing_out
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::AttackStart as u16),
        "CMSG_ATTACK_SWING on hostile alive player must emit SMSG_ATTACK_START"
    );

    // 2. Lethal PvP melee result via ApplyPlayerMeleeResultLikeCpp -> SMSG_PVP_CREDIT (REALM) + BG score!
    let _ = drain_opcodes(&srx);
    let _ = drain_opcodes(&rrx);
    session
        .session_command_tx()
        .try_send(SessionCommand::ApplyPlayerMeleeResultLikeCpp(
            ApplyPlayerMeleeResultLikeCppCommand {
                attacker_guid: ally_guid,
                victim_guid: Some(horde_guid),
                map_id: BG_MAP_WARSONG_GULCH_LIKE_CPP,
                instance_id: bg_inst,
                swing_error_after: None,
                combat_target_after: None,
                in_combat_after: None,
                swings: vec![PlayerMeleeSwingLikeCpp {
                    damage: 1_200,
                    original_damage: 1_200,
                    over_damage: 200,
                    blocked: 0,
                    hit_info: 0x02,
                    victim_state: 1,
                }],
                target_level: 80,
                victim_values_update: None,
                killed_creature: None,
            },
        ))
        .unwrap();
    session
        .run_session_commands_and_kills_for_test_like_cpp(|_| {})
        .await;
    let realm_pkts = drain_opcodes(&rrx);
    let pvp_credit = realm_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PvpCredit as u16)
        .expect("lethal PvP melee kill must emit SMSG_PVP_CREDIT on REALM");
    let mut r = WorldPacket::from_bytes(&pvp_credit.1);
    let orig_honor = r.read_int32().unwrap();
    let honor = r.read_int32().unwrap();
    let target = r.read_packed_guid().unwrap();
    let rank = r.read_int32().unwrap();
    assert!(orig_honor > 0 && honor == orig_honor);
    assert_eq!(target, horde_guid);
    assert_eq!(rank, 14);
    let score =
        bg_match_player_score_snapshot_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, bg_inst, ally_guid);
    assert_eq!(score.damage_done, 1_200);
    assert_eq!(score.killing_blows, 1);
    assert_eq!(score.honorable_kills, 1);
    assert_eq!(score.bonus_honor, honor as u32);

    // 3. Negative gate: same-faction Alliance melee kill awards 0 SMSG_PVP_CREDIT!
    let _ = drain_opcodes(&rrx);
    session
        .session_command_tx()
        .try_send(SessionCommand::ApplyPlayerMeleeResultLikeCpp(
            ApplyPlayerMeleeResultLikeCppCommand {
                attacker_guid: ally_guid,
                victim_guid: Some(ally2_guid),
                map_id: BG_MAP_WARSONG_GULCH_LIKE_CPP,
                instance_id: bg_inst,
                swing_error_after: None,
                combat_target_after: None,
                in_combat_after: None,
                swings: vec![PlayerMeleeSwingLikeCpp {
                    damage: 1_200,
                    original_damage: 1_200,
                    over_damage: 200,
                    blocked: 0,
                    hit_info: 0x02,
                    victim_state: 1,
                }],
                target_level: 80,
                victim_values_update: None,
                killed_creature: None,
            },
        ))
        .unwrap();
    session
        .run_session_commands_and_kills_for_test_like_cpp(|_| {})
        .await;
    assert!(
        !drain_opcodes(&rrx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PvpCredit as u16),
        "same-faction melee kill must NOT emit SMSG_PVP_CREDIT"
    );
    bg_match_clear_instance_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, bg_inst);
}
