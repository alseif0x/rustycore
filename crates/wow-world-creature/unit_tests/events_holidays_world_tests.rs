// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Behavioral and registration unit tests for all `9` non-spell Event World
//! Scripts ported from `TrinityCore` 3.4.3 `darkmoon_faire.cpp`,
//! `fireworks_show.cpp`, `lunar_festival.cpp`, and `zalazane_fall.cpp`.

use std::collections::HashSet;

use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::events::{SCRIPT_NAMES_HOLIDAYS, register_holidays_world};
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp, get_world_script_state_like_cpp,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp as AtH, AreaTriggerScriptCtxLikeCpp, CreatureHookKindLikeCpp as CH,
    CreatureScriptCtxLikeCpp, GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp,
    WorldScriptUnitSnapLikeCpp,
};

const BIG_FIREWORKS: [u32; 12] = [
    180_707, 180_708, 180_722, 180_723, 180_725, 180_726, 180_729, 180_731, 180_737, 180_739,
    180_741, 180_733,
];
const ALL_FIREWORKS: [u32; 23] = [
    180_703, 180_704, 180_707, 180_708, 180_720, 180_721, 180_722, 180_723, 180_724, 180_725,
    180_726, 180_727, 180_728, 180_729, 180_730, 180_731, 180_736, 180_737, 180_738, 180_739,
    180_740, 180_741, 180_733,
];
const CHEER_SOUNDS: [u32; 4] = [8574, 8573, 8572, 8571];
const TROLL_MODELS: [u32; 40] = [
    11_665, 11_734, 11_750, 12_037, 12_038, 12_042, 12_049, 12_849, 13_529, 14_759, 15_570, 15_701,
    15_702, 1882, 1897, 1976, 2025, 27_286, 2734, 2735, 4084, 4085, 4087, 4089, 4231, 4357, 4358,
    4360, 4361, 4362, 4363, 4370, 4532, 4537, 4540, 4610, 6839, 7037, 9767, 9768,
];

fn reg() -> WorldScriptRegistryLikeCpp {
    let mut r = WorldScriptRegistryLikeCpp::new();
    register_holidays_world(&mut r);
    r
}

fn player_snap(low: i64, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    let mut s = WorldScriptUnitSnapLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    s.position = pos;
    s.health = 1000;
    s.max_health = 1000;
    s
}

fn creature_snap(entry: u32, low: i64, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, low);
    let mut s = WorldScriptUnitSnapLikeCpp::minimal_like_cpp(guid, 0);
    s.entry = entry;
    s.position = pos;
    s.health = 1000;
    s.max_health = 1000;
    s
}

fn go_snap(entry: u32, low: i64, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    let guid = ObjectGuid::create_gameobject_like_cpp(1, 0, entry, low);
    let mut s = WorldScriptUnitSnapLikeCpp::minimal_like_cpp(guid, 0);
    s.entry = entry;
    s.position = pos;
    s
}

fn cast_spells(actions: &[Act]) -> Vec<u32> {
    actions
        .iter()
        .filter_map(|a| match a {
            Act::CastSpell { spell_id, .. } => Some(*spell_id),
            _ => None,
        })
        .collect()
}

fn removed_auras(actions: &[Act]) -> Vec<u32> {
    actions
        .iter()
        .filter_map(|a| match a {
            Act::RemoveAura { spell_id, .. } => Some(*spell_id),
            _ => None,
        })
        .collect()
}

fn c_dispatch(
    r: &WorldScriptRegistryLikeCpp,
    name: &str,
    hook: CH,
    ctx: &mut CreatureScriptCtxLikeCpp,
) {
    assert!(r.dispatch_creature_hook(name, hook, ctx));
}

fn go_set_data(
    r: &WorldScriptRegistryLikeCpp,
    ctx: &mut GameObjectScriptCtxLikeCpp,
    id: u32,
    val: u32,
) {
    (ctx.data_id, ctx.data_value) = (id, val);
    assert!(r.dispatch_gameobject_hook("go_cheer_speaker", GH::SetData, ctx));
}

fn go_tick(r: &WorldScriptRegistryLikeCpp, ctx: &mut GameObjectScriptCtxLikeCpp, diff_ms: u32) {
    ctx.diff_ms = diff_ms;
    assert!(r.dispatch_gameobject_hook("go_cheer_speaker", GH::UpdateAi, ctx));
}

#[test]
fn holidays_world_registers_exact_nine_names_and_categories_without_duplicates() {
    let expected = [
        "npc_selina_dourman",
        "at_darkmoon_faire_entrance",
        "go_cheer_speaker",
        "npc_firework",
        "npc_omen",
        "npc_giant_spotlight",
        "npc_tiger_matriarch_credit",
        "npc_tiger_matriarch",
        "npc_troll_volunteer",
    ];
    assert_eq!(SCRIPT_NAMES_HOLIDAYS.len(), 9);
    assert_eq!(SCRIPT_NAMES_HOLIDAYS, &expected);
    let unique: HashSet<&str> = SCRIPT_NAMES_HOLIDAYS.iter().copied().collect();
    assert_eq!(unique.len(), 9);

    let r = reg();
    let counts = r.counts();
    assert_eq!(
        (
            counts.creatures,
            counts.gameobjects,
            counts.areatriggers,
            counts.total()
        ),
        (7, 1, 1, 9)
    );
    assert!(r.has_areatrigger_script("at_darkmoon_faire_entrance"));
    assert!(r.has_gameobject_script("go_cheer_speaker"));
    for &name in &[
        "npc_selina_dourman",
        "npc_firework",
        "npc_omen",
        "npc_giant_spotlight",
        "npc_tiger_matriarch_credit",
        "npc_tiger_matriarch",
        "npc_troll_volunteer",
    ] {
        assert!(r.has_creature_script(name), "missing creature {name}");
    }
}

#[test]
fn darkmoon_faire_selina_gossip_pois_guide_and_entrance_cooldown() {
    let r = reg();
    let selina = creature_snap(10_445, 91_001, Position::xyz(10.0, 0.0, 0.0));
    let player = player_snap(91_002, Position::xyz(20.0, 0.0, 0.0));

    for (opt, poi) in [
        (0, 2719),
        (1, 2717),
        (2, 2716),
        (3, 2721),
        (4, 2718),
        (5, 2720),
    ] {
        let mut ctx = CreatureScriptCtxLikeCpp::new(selina.clone());
        (ctx.actor, ctx.menu_id, ctx.gossip_list_id) = (Some(player.clone()), 13_076, opt);
        c_dispatch(&r, "npc_selina_dourman", CH::GossipSelect, &mut ctx);
        assert!(!ctx.handled);
        assert!(matches!(
            ctx.actions.as_slice(),
            [Act::CustomNote { tag: "send_poi", detail }] if detail.contains(&format!("poi={poi}"))
        ));
    }

    // Negative: invalid POI option emits nothing; guide menu casts 103413 and closes gossip.
    let mut bad = CreatureScriptCtxLikeCpp::new(selina.clone());
    (bad.actor, bad.menu_id, bad.gossip_list_id) = (Some(player.clone()), 13_076, 99);
    c_dispatch(&r, "npc_selina_dourman", CH::GossipSelect, &mut bad);
    assert!(bad.actions.is_empty());

    let mut item_ctx = CreatureScriptCtxLikeCpp::new(selina.clone());
    (item_ctx.actor, item_ctx.menu_id) = (Some(player.clone()), 13_113);
    c_dispatch(&r, "npc_selina_dourman", CH::GossipSelect, &mut item_ctx);
    assert_eq!(cast_spells(&item_ctx.actions), vec![103_413]);
    assert!(matches!(
        item_ctx.actions.last(),
        Some(Act::CloseGossipMenu { player: p }) if *p == player.guid
    ));

    // Negative AT: entered=false does nothing; far Selina (>50y) does not talk.
    let mut at = AreaTriggerScriptCtxLikeCpp::new(
        ObjectGuid::create_area_trigger_like_cpp(1, 0, 7016, 91_003),
        0,
        Position::ZERO,
        0,
    );
    at.trigger_id = 7016;
    at.unit = Some(player.clone());
    at.inside_units = vec![selina.clone()];
    at.entered = false;
    assert!(r.dispatch_areatrigger_hook("at_darkmoon_faire_entrance", AtH::OnTrigger, &mut at));
    assert!(!at.handled && at.actions.is_empty());

    let mut far_selina = selina.clone();
    far_selina.position = Position::xyz(200.0, 0.0, 0.0);
    at.entered = true;
    at.inside_units = vec![far_selina];
    assert!(r.dispatch_areatrigger_hook("at_darkmoon_faire_entrance", AtH::OnTrigger, &mut at));
    assert!(at.handled && at.actions.is_empty());

    // Positive AT: nearby Selina talks once, cooldown blocks repeat until 30s tick.
    at.inside_units = vec![selina.clone()];
    assert!(r.dispatch_areatrigger_hook("at_darkmoon_faire_entrance", AtH::OnTrigger, &mut at));
    assert!(matches!(
        at.actions.as_slice(),
        [Act::Talk { speaker, text_id: 0, target: Some(p) }]
            if *speaker == selina.guid && *p == player.guid
    ));
    at.actions.clear();
    assert!(r.dispatch_areatrigger_hook("at_darkmoon_faire_entrance", AtH::OnTrigger, &mut at));
    assert!(at.actions.is_empty());

    let mut upd = CreatureScriptCtxLikeCpp::new(selina.clone());
    upd.diff_ms = 30_000;
    assert!(r.dispatch_creature_hook("npc_selina_dourman", CH::UpdateAi, &mut upd));
    assert!(r.dispatch_areatrigger_hook("at_darkmoon_faire_entrance", AtH::OnTrigger, &mut at));
    assert_eq!(at.actions.len(), 1);
    let _ = cleanup_world_script_state_like_cpp(selina.guid);
}

#[test]
fn fireworks_show_cheer_speaker_schedule_stop_and_new_year_finale() {
    let r = reg();
    let go_guid = ObjectGuid::create_gameobject_like_cpp(1, 0, 180_751, 91_010);
    let mut ctx =
        GameObjectScriptCtxLikeCpp::new(go_guid, 180_751, Position::xyz(-8900.0, 560.0, 160.0), 0);

    // Negative: inactive holiday at 00:00:00 does nothing.
    go_set_data(&r, &mut ctx, 2, 0);
    go_set_data(&r, &mut ctx, 3, 0);
    go_tick(&r, &mut ctx, 1000);
    assert!(ctx.actions.is_empty());

    // Positive: Fireworks holiday active at 00:00:00 starts show (inferred Stormwind).
    go_set_data(&r, &mut ctx, 3, 1);
    go_tick(&r, &mut ctx, 100);
    assert!(ctx.actions.is_empty());

    go_set_data(&r, &mut ctx, 2, 1);
    go_tick(&r, &mut ctx, 1000);
    assert_eq!(ctx.actions.len(), 2);
    assert!(matches!(
        ctx.actions[0],
        Act::PlaySound { sound_id, .. } if CHEER_SOUNDS.contains(&sound_id)
    ));
    assert!(matches!(
        ctx.actions[1],
        Act::SpawnGameObject { entry, despawn_secs: 300, position, .. }
            if BIG_FIREWORKS.contains(&entry) && position.x < -8800.0 && position.x > -9000.0
    ));

    // Stop at 00:10:00 cancels pending EVENT_FIRE and schedules closing cheer.
    ctx.actions.clear();
    go_set_data(&r, &mut ctx, 2, 600);
    go_tick(&r, &mut ctx, 2000);
    assert!(ctx.actions.is_empty());
    go_set_data(&r, &mut ctx, 2, 601);
    go_tick(&r, &mut ctx, 1000);
    assert!(matches!(ctx.actions.as_slice(), [Act::PlaySound { .. }]));

    // New Year 00:10:30 launches 1 cheer + 10 fireworks from all 23 types once.
    ctx.actions.clear();
    go_set_data(&r, &mut ctx, 3, 2);
    go_set_data(&r, &mut ctx, 2, 630);
    go_tick(&r, &mut ctx, 100);
    assert!(ctx.actions.is_empty());
    go_set_data(&r, &mut ctx, 2, 631);
    go_tick(&r, &mut ctx, 1000);
    assert_eq!(ctx.actions.len(), 11);
    assert!(matches!(ctx.actions[0], Act::PlaySound { .. }));
    let spawns: Vec<u32> = ctx.actions[1..]
        .iter()
        .filter_map(|a| match a {
            Act::SpawnGameObject { entry, .. } => Some(*entry),
            _ => None,
        })
        .collect();
    assert_eq!(spawns.len(), 10);
    assert!(spawns.iter().all(|e| ALL_FIREWORKS.contains(e)));

    // Negative: second tick at 00:10:30 does not refire (_big already false).
    ctx.actions.clear();
    go_set_data(&r, &mut ctx, 2, 630);
    go_tick(&r, &mut ctx, 1000);
    assert!(ctx.actions.is_empty());

    // Negative: unmapped zone / ZERO position spawns 0; mid-show start with zone works.
    let go2 = ObjectGuid::create_gameobject_like_cpp(1, 0, 180_751, 91_011);
    let mut ctx2 = GameObjectScriptCtxLikeCpp::new(go2, 180_751, Position::ZERO, 0);
    go_set_data(&r, &mut ctx2, 3, 1);
    go_set_data(&r, &mut ctx2, 2, 195); // 00:03:15 mid-show
    go_tick(&r, &mut ctx2, 100);
    go_tick(&r, &mut ctx2, 1000);
    assert!(ctx2.actions.is_empty());
    go_set_data(&r, &mut ctx2, 1, 33); // Stranglethorn Vale (Booty Bay)
    go_tick(&r, &mut ctx2, 2000);
    assert!(matches!(
        ctx2.actions.as_slice(),
        [Act::SpawnGameObject { entry, position, .. }]
            if BIG_FIREWORKS.contains(entry) && position.x < -14_300.0
    ));

    let _ = cleanup_world_script_state_like_cpp(go_guid);
    let _ = cleanup_world_script_state_like_cpp(go2);
}

#[test]
fn lunar_festival_npc_firework_rockets_and_launcher_validation() {
    let r = reg();
    let base_pos = Position::new(7550.0, -2840.0, 450.0, 0.0);

    // Negative: rocket without launcher, wrong launcher type, or >0.5y emits nothing.
    let blue = creature_snap(15_879, 91_020, base_pos);
    let mut neg = CreatureScriptCtxLikeCpp::new(blue.clone());
    c_dispatch(&r, "npc_firework", CH::Reset, &mut neg);
    assert!(neg.actions.is_empty());
    neg.actor = Some(go_snap(180_772, 91_021, base_pos));
    c_dispatch(&r, "npc_firework", CH::Reset, &mut neg);
    assert!(neg.actions.is_empty());
    neg.actor = Some(go_snap(
        180_771,
        91_022,
        Position::xyz(7552.0, -2840.0, 450.0),
    ));
    c_dispatch(&r, "npc_firework", CH::Reset, &mut neg);
    assert!(neg.actions.is_empty());

    // Positive single rocket: custom anim 3 + triggered rocket spell 26344 at position.
    let mut rocket = CreatureScriptCtxLikeCpp::new(blue.clone());
    rocket.actor = Some(go_snap(180_771, 91_023, base_pos));
    c_dispatch(&r, "npc_firework", CH::Reset, &mut rocket);
    assert!(matches!(
        rocket.actions.as_slice(),
        [
            Act::CustomNote {
                tag: "go_custom_anim",
                ..
            },
            Act::CastSpell {
                spell_id: 26_344,
                triggered: true,
                dest: Some(_),
                ..
            }
        ]
    ));
    let _ = cleanup_world_script_state_like_cpp(blue.guid);
}

#[test]
fn lunar_festival_npc_firework_clusters_moonglade_and_omen_summon() {
    let r = reg();
    let base_pos = Position::new(7550.0, -2840.0, 450.0, 0.0);
    let mut elune = creature_snap(15_918, 91_024, base_pos);
    elune.zone_id = 493;
    let launcher = go_snap(180_772, 91_025, base_pos);
    let (mut saw_minion, mut saw_omen) = (false, false);
    for _ in 0..200 {
        let mut c = CreatureScriptCtxLikeCpp::new(elune.clone());
        c.actor = Some(launcher.clone());
        c_dispatch(&r, "npc_firework", CH::Reset, &mut c);
        assert!(cast_spells(&c.actions).contains(&26_522));
        let gos: Vec<Position> = c
            .actions
            .iter()
            .filter_map(|a| match a {
                Act::SpawnGameObject {
                    position,
                    despawn_secs: 1,
                    ..
                } => Some(*position),
                _ => None,
            })
            .collect();
        assert_eq!(gos.len(), 4);
        assert!(gos.iter().all(|p| (p.z - 454.0).abs() < 1e-3));
        for a in &c.actions {
            if matches!(
                a,
                Act::SummonCreature {
                    entry: 15_466,
                    despawn_ms: 20_000,
                    summon_type: 6,
                    ..
                }
            ) {
                saw_minion = true;
            }
            if matches!(a, Act::SummonCreature { entry: 15_467, .. }) {
                saw_omen = true;
            }
        }
        if saw_minion && saw_omen {
            break;
        }
    }
    assert!(saw_minion && saw_omen);

    // Negative: when Omen is already present (data_id=2, value=1), never summons.
    let mut mark = CreatureScriptCtxLikeCpp::new(elune.clone());
    (mark.data_id, mark.data_value) = (2, 1);
    c_dispatch(&r, "npc_firework", CH::SetData, &mut mark);
    for _ in 0..40 {
        let mut c = CreatureScriptCtxLikeCpp::new(elune.clone());
        c.actor = Some(launcher.clone());
        c_dispatch(&r, "npc_firework", CH::Reset, &mut c);
        assert!(
            !c.actions
                .iter()
                .any(|a| matches!(a, Act::SummonCreature { .. }))
        );
    }

    // JustSummoned minion attacks registered nearest player.
    let pl = player_snap(91_026, base_pos);
    let mut set_p = CreatureScriptCtxLikeCpp::new(elune.clone());
    (set_p.data_id, set_p.data_guid) = (2, pl.guid);
    c_dispatch(&r, "npc_firework", CH::SetGuidData, &mut set_p);
    let minion = creature_snap(15_466, 91_027, base_pos);
    let mut js = CreatureScriptCtxLikeCpp::new(elune.clone());
    js.actor = Some(minion.clone());
    c_dispatch(&r, "npc_firework", CH::JustSummoned, &mut js);
    assert!(matches!(
        js.actions.as_slice(),
        [Act::StartAttack { attacker, victim }] if *attacker == minion.guid && *victim == pl.guid
    ));
    let _ = cleanup_world_script_state_like_cpp(elune.guid);
}

#[test]
fn lunar_festival_omen_boss_movement_timers_candle_and_death() {
    let r = reg();
    let landing = Position::xyz(7549.977, -2855.137, 456.9678);
    let mut omen = creature_snap(15_467, 91_030, landing);
    let player = player_snap(91_031, Position::xyz(7560.0, -2855.0, 456.9));

    let mut ctx = CreatureScriptCtxLikeCpp::new(omen.clone());
    c_dispatch(&r, "npc_omen", CH::JustAppeared, &mut ctx);
    assert!(matches!(
        ctx.actions.as_slice(),
        [Act::SetUnitFlags { flags, .. }, Act::MovePoint { point_id: 1, .. }]
            if *flags == UnitFlags::IMMUNE_TO_PC.bits()
    ));

    // Negative MovementInform (wrong motion type), then positive (point 1 within 40y).
    ctx.actions.clear();
    (ctx.movement_type, ctx.movement_point_id) = (2, 1);
    c_dispatch(&r, "npc_omen", CH::MovementInform, &mut ctx);
    assert!(ctx.actions.is_empty());
    ctx.movement_type = 8;
    ctx.actor = Some(player.clone());
    c_dispatch(&r, "npc_omen", CH::MovementInform, &mut ctx);
    assert!(ctx.actions.iter().any(|a| matches!(
        a, Act::RemoveUnitFlags { flags, .. } if *flags == UnitFlags::IMMUNE_TO_PC.bits()
    )));
    assert!(ctx.actions.iter().any(|a| matches!(
        a, Act::StartAttack { victim, .. } if *victim == player.guid
    )));

    // Combat timers: out of combat does nothing; in combat fires Cleave then Starfall.
    let mut eng = CreatureScriptCtxLikeCpp::new(omen.clone());
    eng.actor = Some(player);
    c_dispatch(&r, "npc_omen", CH::JustEngagedWith, &mut eng);
    let mut ooc = CreatureScriptCtxLikeCpp::new(omen.clone());
    ooc.diff_ms = 20_000;
    c_dispatch(&r, "npc_omen", CH::UpdateAi, &mut ooc);
    assert!(ooc.actions.is_empty());

    omen.in_combat = true;
    let mut t1 = CreatureScriptCtxLikeCpp::new(omen.clone());
    t1.diff_ms = 5_000;
    c_dispatch(&r, "npc_omen", CH::UpdateAi, &mut t1);
    assert_eq!(cast_spells(&t1.actions), vec![15_284]);
    let mut t2 = CreatureScriptCtxLikeCpp::new(omen.clone());
    t2.diff_ms = 5_000;
    c_dispatch(&r, "npc_omen", CH::UpdateAi, &mut t2);
    assert!(cast_spells(&t2.actions).contains(&26_540));

    // Elune's Candle (26374) strips Starfall and delays it 14..16s; JustDied summons spotlight.
    let mut hit = CreatureScriptCtxLikeCpp::new(omen.clone());
    hit.creature.active_aura_spell_ids.push(26_540);
    hit.spell_id = 26_374;
    c_dispatch(&r, "npc_omen", CH::SpellHit, &mut hit);
    assert_eq!(removed_auras(&hit.actions), vec![26_540]);
    let mut early = CreatureScriptCtxLikeCpp::new(omen.clone());
    early.diff_ms = 13_999;
    c_dispatch(&r, "npc_omen", CH::UpdateAi, &mut early);
    assert!(!cast_spells(&early.actions).contains(&26_540));
    let mut late = CreatureScriptCtxLikeCpp::new(omen.clone());
    late.diff_ms = 2_001;
    c_dispatch(&r, "npc_omen", CH::UpdateAi, &mut late);
    assert!(cast_spells(&late.actions).contains(&26_540));

    let mut died = CreatureScriptCtxLikeCpp::new(omen.clone());
    c_dispatch(&r, "npc_omen", CH::JustDied, &mut died);
    assert_eq!(cast_spells(&died.actions), vec![26_392]);
    let _ = cleanup_world_script_state_like_cpp(omen.guid);
}

#[test]
fn lunar_festival_giant_spotlight_despawns_traps_omen_and_self() {
    let r = reg();
    let landing = Position::xyz(7549.977, -2855.137, 456.9678);
    let omen_guid = ObjectGuid::create_creature_like_cpp(1, 0, 15_467, 91_035);
    let spot = creature_snap(15_900, 91_032, landing);
    let trap1 = ObjectGuid::create_gameobject_like_cpp(1, 0, 180_876, 91_033);
    let trap2 = ObjectGuid::create_gameobject_like_cpp(1, 0, 180_877, 91_034);
    let mut sc = CreatureScriptCtxLikeCpp::new(spot.clone());
    c_dispatch(&r, "npc_giant_spotlight", CH::Reset, &mut sc);
    for (id, guid) in [(180_876, trap1), (180_877, trap2), (15_467, omen_guid)] {
        (sc.data_id, sc.data_guid) = (id, guid);
        c_dispatch(&r, "npc_giant_spotlight", CH::SetGuidData, &mut sc);
    }
    sc.diff_ms = 299_999;
    c_dispatch(&r, "npc_giant_spotlight", CH::UpdateAi, &mut sc);
    assert!(sc.actions.is_empty());
    sc.diff_ms = 1;
    c_dispatch(&r, "npc_giant_spotlight", CH::UpdateAi, &mut sc);
    assert!(matches!(
        sc.actions.as_slice(),
        [
            Act::DespawnGameObject { go_guid: g1, .. },
            Act::DespawnGameObject { go_guid: g2, .. },
            Act::DespawnTarget { target, .. },
            Act::DespawnSelf { delay_ms: 0 }
        ] if *g1 == trap1 && *g2 == trap2 && *target == omen_guid
    ));
    assert!(get_world_script_state_like_cpp(spot.guid).is_none());
}

#[test]
fn zalazane_fall_tiger_matriarch_credit_summon_and_blockers() {
    let r = reg();
    let pos = Position::xyz(-1200.0, -5500.0, 20.0);
    let credit = creature_snap(40_306, 91_040, pos);
    let mut rider = player_snap(91_041, Position::xyz(-1205.0, -5500.0, 20.0));
    rider.vehicle_guid = Some(ObjectGuid::create_vehicle_like_cpp(1, 0, 40_305, 91_042));

    let mut cc = CreatureScriptCtxLikeCpp::new(credit.clone());
    cc.actor = Some(rider.clone());
    c_dispatch(&r, "npc_tiger_matriarch_credit", CH::JustAppeared, &mut cc);
    cc.diff_ms = 1_000;
    c_dispatch(&r, "npc_tiger_matriarch_credit", CH::UpdateAi, &mut cc);
    assert!(cc.actions.is_empty());
    cc.diff_ms = 1_000;
    c_dispatch(&r, "npc_tiger_matriarch_credit", CH::UpdateAi, &mut cc);
    assert_eq!(cast_spells(&cc.actions), vec![75_213, 75_180, 75_187]);
    assert!(matches!(
        cc.actions.last(),
        Some(Act::Talk { text_id: 0, target: Some(p), .. }) if *p == rider.guid
    ));

    // Negative: blocking aura suppresses summon on next 5s poll.
    let mut blocked = rider;
    blocked.active_aura_spell_ids.push(75_213);
    cc.actions.clear();
    cc.actor = Some(blocked);
    cc.diff_ms = 5_000;
    c_dispatch(&r, "npc_tiger_matriarch_credit", CH::UpdateAi, &mut cc);
    assert!(cc.actions.is_empty());
    let _ = cleanup_world_script_state_like_cpp(credit.guid);
}

#[test]
fn zalazane_fall_tiger_matriarch_combat_threshold_and_killed_unit() {
    let r = reg();
    let pos = Position::xyz(-1200.0, -5500.0, 20.0);
    let mut rider = player_snap(91_045, pos);
    let tiger_guid = ObjectGuid::create_vehicle_like_cpp(1, 0, 40_305, 91_046);
    rider.vehicle_guid = Some(tiger_guid);
    let mut boss = creature_snap(40_312, 91_043, pos);

    // Negative unmounted IsSummonedBy does nothing; positive mounted engages tiger + Furious Bite.
    let mut mc = CreatureScriptCtxLikeCpp::new(boss.clone());
    mc.actor = Some(player_snap(91_044, pos));
    c_dispatch(&r, "npc_tiger_matriarch", CH::IsSummonedBy, &mut mc);
    assert!(mc.actions.is_empty());
    mc.actor = Some(rider.clone());
    c_dispatch(&r, "npc_tiger_matriarch", CH::IsSummonedBy, &mut mc);
    assert!(matches!(
        mc.actions.as_slice(),
        [Act::StartAttack { victim, .. }, Act::CastSpell { spell_id: 75_164, .. }]
            if *victim == tiger_guid
    ));

    // Combat timers: Pounce at 100ms, No Summon Aura refresh at 50s.
    let mut tiger_snap = creature_snap(40_305, 91_046, pos);
    (tiger_snap.guid, tiger_snap.owner_guid) = (tiger_guid, Some(rider.guid));
    c_dispatch(&r, "npc_tiger_matriarch", CH::JustEngagedWith, &mut mc);
    boss.in_combat = true;
    let mut u = CreatureScriptCtxLikeCpp::new(boss.clone());
    (u.actor, u.diff_ms) = (Some(tiger_snap.clone()), 100);
    c_dispatch(&r, "npc_tiger_matriarch", CH::UpdateAi, &mut u);
    assert_eq!(cast_spells(&u.actions), vec![61_184]);
    u.actions.clear();
    u.diff_ms = 49_900;
    c_dispatch(&r, "npc_tiger_matriarch", CH::UpdateAi, &mut u);
    assert!(cast_spells(&u.actions).contains(&75_213));

    // DamageTaken: >=20% ignored; <20% zeroes damage, summons Zen'Tabra, cleans up, despawns.
    let mut dt = CreatureScriptCtxLikeCpp::new(boss.clone());
    (dt.creature.health, dt.creature.max_health, dt.damage) = (200, 1000, 50);
    dt.actor = Some(tiger_snap.clone());
    c_dispatch(&r, "npc_tiger_matriarch", CH::DamageTaken, &mut dt);
    assert_eq!(dt.damage, 50);
    assert!(dt.actions.is_empty());
    dt.creature.health = 190;
    c_dispatch(&r, "npc_tiger_matriarch", CH::DamageTaken, &mut dt);
    assert_eq!(dt.damage, 0);
    assert_eq!(cast_spells(&dt.actions), vec![75_212, 75_181, 50_630]);
    assert_eq!(
        removed_auras(&dt.actions),
        vec![75_213, 75_180, 75_166, 75_212]
    );
    assert!(matches!(
        dt.actions.last(),
        Some(Act::DespawnSelf { delay_ms: 0 })
    ));

    // KilledUnit on summoned tiger clears all 4 auras and despawns boss.
    let mut ku = CreatureScriptCtxLikeCpp::new(boss);
    ku.actor = Some(tiger_snap);
    c_dispatch(&r, "npc_tiger_matriarch", CH::KilledUnit, &mut ku);
    assert_eq!(
        removed_auras(&ku.actions),
        vec![75_213, 75_180, 75_166, 75_212]
    );
    assert!(matches!(
        ku.actions.last(),
        Some(Act::DespawnSelf { delay_ms: 0 })
    ));
}

#[test]
fn zalazane_fall_troll_volunteer_init_turnin_and_despawn() {
    let r = reg();
    let pos = Position::xyz(-1150.0, -5400.0, 12.0);
    let owner = player_snap(91_050, pos);
    let mut vol = creature_snap(40_264, 91_051, pos);

    // Negative: no owner or dead does nothing on JustAppeared.
    let mut neg = CreatureScriptCtxLikeCpp::new(vol.clone());
    assert!(r.dispatch_creature_hook("npc_troll_volunteer", CH::JustAppeared, &mut neg));
    assert!(neg.actions.is_empty());
    vol.owner_guid = Some(owner.guid);
    vol.is_alive = false;
    let mut dead = CreatureScriptCtxLikeCpp::new(vol.clone());
    assert!(r.dispatch_creature_hook("npc_troll_volunteer", CH::JustAppeared, &mut dead));
    assert!(dead.actions.is_empty());

    // Positive JustAppeared: applies auras, passive react, talks 0, sets display & follows owner.
    vol.is_alive = true;
    let mut init = CreatureScriptCtxLikeCpp::new(vol.clone());
    assert!(r.dispatch_creature_hook("npc_troll_volunteer", CH::JustAppeared, &mut init));
    assert_eq!(cast_spells(&init.actions), vec![75_076, 75_420, 74_071]);
    assert!(init.actions.iter().any(|a| matches!(
        a,
        Act::SetDisplayId { display_id, .. } if TROLL_MODELS.contains(display_id)
    )));
    assert!(init.actions.iter().any(|a| matches!(
        a,
        Act::MoveFollow { follow_target, distance, .. }
            if *follow_target == owner.guid && (*distance - 5.0).abs() < 1e-4
    )));
    let stored_mount = get_world_script_state_like_cpp(vol.guid)
        .expect("volunteer state")
        .u32_slots[0];
    assert!([6471, 6473, 6469, 6472].contains(&stored_mount));

    // DoAction(1) mounts stored model; DoAction(2) dismounts.
    let mut act = CreatureScriptCtxLikeCpp::new(vol.clone());
    act.action_id = 1;
    c_dispatch(&r, "npc_troll_volunteer", CH::DoAction, &mut act);
    assert!(
        matches!(act.actions.as_slice(), [Act::Mount { display_id, .. }] if *display_id == stored_mount)
    );
    act.actions.clear();
    act.action_id = 2;
    c_dispatch(&r, "npc_troll_volunteer", CH::DoAction, &mut act);
    assert!(matches!(act.actions.as_slice(), [Act::Dismount { target }] if *target == vol.guid));

    // Negative SpellHit: wrong caster ignored; positive Uruzin (40253) grants credit once.
    let mut sh = CreatureScriptCtxLikeCpp::new(vol.clone());
    (sh.spell_id, sh.actor) = (75_107, Some(creature_snap(99_999, 91_052, pos)));
    c_dispatch(&r, "npc_troll_volunteer", CH::SpellHit, &mut sh);
    assert!(sh.actions.is_empty());
    sh.actor = Some(creature_snap(
        40_253,
        91_053,
        Position::xyz(-1140.0, -5410.0, 12.0),
    ));
    c_dispatch(&r, "npc_troll_volunteer", CH::SpellHit, &mut sh);
    assert_eq!(cast_spells(&sh.actions), vec![73_953, 75_106]);
    assert_eq!(removed_auras(&sh.actions), vec![75_420]);
    assert!(
        sh.actions
            .iter()
            .any(|a| matches!(a, Act::Dismount { target } if *target == vol.guid))
    );
    assert!(
        sh.actions
            .iter()
            .any(|a| matches!(a, Act::Talk { text_id: 1, .. }))
    );
    assert!(sh.actions.iter().any(|a| matches!(
        a,
        Act::MovePoint {
            point_id: 4_026_400,
            ..
        }
    )));

    // Duplicate SpellHit ignored; MovementInform(8, POINT_URUZIN) despawns and cleans state.
    sh.actions.clear();
    c_dispatch(&r, "npc_troll_volunteer", CH::SpellHit, &mut sh);
    assert!(sh.actions.is_empty());
    let mut mi = CreatureScriptCtxLikeCpp::new(vol.clone());
    (mi.movement_type, mi.movement_point_id) = (8, 4_026_400);
    c_dispatch(&r, "npc_troll_volunteer", CH::MovementInform, &mut mi);
    assert!(matches!(
        mi.actions.as_slice(),
        [Act::DespawnSelf { delay_ms: 0 }]
    ));
    assert!(get_world_script_state_like_cpp(vol.guid).is_none());
}
