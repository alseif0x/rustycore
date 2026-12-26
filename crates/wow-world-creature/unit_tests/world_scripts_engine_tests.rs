// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Focused unit tests for the Track B2/B3 World Script Foundation (`P2.251`)
//! and all 8 `TrinityCore` 3.4.3 `Spells/*.cpp` `RegisterAreaTriggerAI` ports.

use wow_constants::movement::MovementFlag;
use wow_constants::reputation::ReputationFlagsLikeCpp;
use wow_constants::unit::{UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};
use wow_data::{GameObjectTemplateLifecycleRecordLikeCpp, GameObjectTemplateLifecycleStoreLikeCpp};
use wow_entities::{GoState, LootState, PlayerFactionStateLikeCpp, PlayerQuestStatusRecord};
use wow_world_core::session::{
    ConversationScriptEventKindLikeCpp, ConversationScriptEventLikeCpp, WorldScriptEventLikeCpp,
    WorldScriptHookOutcomeLikeCpp, dispatch_world_script_with_hook_like_cpp,
};
use wow_world_spell::spell_scripts::clear_delayed_script_events_for_owner_like_cpp;
use wow_world_test_support::map_objects as mo;

use super::*;

use AreaTriggerHookKindLikeCpp as AtH;
use CreatureHookKindLikeCpp as CH;
use GameObjectHookKindLikeCpp as GH;
use PlayerHookKindLikeCpp as PH;
use WorldScriptActionLikeCpp as Act;
use WorldScriptEventLikeCpp as Ev;

fn unit_snap(
    guid: ObjectGuid,
    entry: u32,
    fac: u32,
    hp: u64,
    pos: Position,
) -> WorldScriptUnitSnapLikeCpp {
    let mut s = WorldScriptUnitSnapLikeCpp::minimal_like_cpp(guid, 0);
    (s.entry, s.faction_id, s.position, s.health, s.max_health) = (entry, fac, pos, hp, hp);
    s.is_alive = true;
    s
}

fn p_snap(low: i64, fac: u32, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    unit_snap(ObjectGuid::create_player(1, low), 0, fac, 1000, pos)
}

fn c_snap(entry: u32, low: i64, fac: u32, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    unit_snap(
        ObjectGuid::create_creature_like_cpp(1, 0, entry, low),
        entry,
        fac,
        500,
        pos,
    )
}

fn at_guid(n: i64) -> ObjectGuid {
    ObjectGuid::create_area_trigger_like_cpp(1, 0, 999, n)
}

fn mk_at(
    n: i64,
    spell: u32,
    pos: Position,
    caster: WorldScriptUnitSnapLikeCpp,
) -> (ObjectGuid, AreaTriggerScriptCtxLikeCpp) {
    let g = at_guid(n);
    let mut ctx = AreaTriggerScriptCtxLikeCpp::new(g, spell, pos, 0);
    ctx.caster = Some(caster);
    (g, ctx)
}

fn fire_at(name: &str, hook: AtH, ctx: &mut AreaTriggerScriptCtxLikeCpp) {
    assert!(global_world_script_registry_like_cpp().dispatch_areatrigger_hook(name, hook, ctx));
}

fn cast_ids(actions: &[Act]) -> Vec<u32> {
    actions
        .iter()
        .filter_map(|a| match a {
            Act::CastSpell { spell_id, .. } => Some(*spell_id),
            _ => None,
        })
        .collect()
}

fn demo_c(ctx: &mut CreatureScriptCtxLikeCpp, hook: CH) {
    let p = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
    let me = ctx.creature.guid;
    ctx.handled = true;
    match hook {
        CH::JustEngagedWith => {
            if let Some(id) = ctx.args.as_u32() {
                ctx.push_action(Act::cast_spell(me, me, id, true));
            }
        }
        CH::GossipHello => ctx.push_action(Act::SendGossipMenu {
            player: p,
            text_id: 9001,
            sender: me,
        }),
        CH::GossipSelect => ctx.push_action(Act::CloseGossipMenu { player: p }),
        _ => {}
    }
}

fn demo_go(ctx: &mut GameObjectScriptCtxLikeCpp, _h: GH) {
    let player = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
    ctx.handled = true;
    ctx.push_action(Act::CloseGossipMenu { player });
}
fn demo_at(c: &mut AreaTriggerScriptCtxLikeCpp, _h: AtH) {
    c.handled = c.entered && c.trigger_id == 555;
}
fn demo_cond(c: &mut ConditionScriptCtxLikeCpp) -> bool {
    c.param0 == c.args.as_u32().unwrap_or(0)
}
fn demo_conv(c: &mut ConversationWorldScriptCtxLikeCpp) {
    let detail = c.event.script_name.clone();
    c.push_action(Act::CustomNote {
        tag: "conv",
        detail,
    });
}
fn demo_ach(c: &mut AchievementCriteriaCtxLikeCpp) -> bool {
    c.criteria_id == 777
}
fn demo_pl(c: &mut PlayerScriptCtxLikeCpp, _h: PH) {
    let detail = c.args.as_str().unwrap_or("").to_owned();
    c.push_action(Act::CustomNote { tag: "pl", detail });
}

fn demo_registry() -> WorldScriptRegistryLikeCpp {
    use WorldScriptArgsLikeCpp as A;
    let mut r = WorldScriptRegistryLikeCpp::new();
    let ch = CreatureScriptHandlerLikeCpp::with_args(
        &[CH::JustEngagedWith, CH::GossipHello, CH::GossipSelect],
        demo_c,
        A::U32(1234),
    );
    let gh = GameObjectScriptHandlerLikeCpp::new(&[GH::OnGossipHello, GH::OnGossipSelect], demo_go);
    let ah = AreaTriggerScriptHandlerLikeCpp::new(&[AtH::OnTrigger], demo_at);
    let cnd = ConditionScriptHandlerLikeCpp::with_args(demo_cond, A::U32(99));
    let cv = ConversationWorldScriptHandlerLikeCpp::new(demo_conv);
    let ac = AchievementCriteriaHandlerLikeCpp::new(demo_ach);
    let pb = PlayerScriptHandlerLikeCpp::with_args(
        &[PH::OnLogin, PH::OnUpdateZone],
        demo_pl,
        A::Str("b"),
    );
    let pa = PlayerScriptHandlerLikeCpp::with_args(&[PH::OnLogin], demo_pl, A::Str("a"));
    r.register_creature_script("npc_demo", ch);
    r.register_gameobject_script("go_demo", gh);
    r.register_areatrigger_script("at_demo", ah);
    r.register_condition_script("cond_demo", cnd);
    r.register_conversation_script("conv_demo", cv);
    r.register_achievement_criteria_script("ach_demo", ac);
    r.register_player_script("pl_b", pb);
    r.register_player_script("pl_a", pa);
    r
}

#[test]
fn hook_bitmasks_and_static_args_are_complete() {
    use WorldScriptArgsLikeCpp as A;
    assert_eq!(CH::mask(&CH::ALL).count_ones(), 29);
    assert_eq!(GH::mask(&GH::ALL).count_ones(), 12);
    assert_eq!(AtH::mask(&AtH::ALL).count_ones(), 8);
    assert_eq!(PH::mask(&PH::ALL).count_ones(), 10);
    assert!(PH::ALL.iter().all(|&h| PH::from_u8(h as u8) == Some(h)));
    assert_eq!(PH::from_u8(99), None);
    assert_eq!((A::None.as_u32(), A::U32(42).as_u32()), (None, Some(42)));
    assert_eq!(A::U32Pair(1, 2).as_u32_pair(), Some((1, 2)));
    assert_eq!(A::U32Quad([1, 2, 3, 4]).as_u32_quad(), Some([1, 2, 3, 4]));
    assert_eq!(A::I32(-7).as_i32(), Some(-7));
    assert_eq!(A::I32Pair(-1, 9).as_i32_pair(), Some((-1, 9)));
    assert_eq!(A::Str("boss").as_str(), Some("boss"));
}

#[test]
fn registry_dispatches_all_seven_categories_and_short_circuits() {
    let reg = demo_registry();
    assert_eq!(reg.counts().total(), 8);
    let mut c_ctx = CreatureScriptCtxLikeCpp::new(c_snap(10, 1, 14, Position::ZERO));
    assert!(!reg.dispatch_creature_hook("", CH::JustEngagedWith, &mut c_ctx));
    assert!(!reg.dispatch_creature_hook("none", CH::JustEngagedWith, &mut c_ctx));
    assert!(!reg.dispatch_creature_hook("npc_demo", CH::JustDied, &mut c_ctx));
    assert!(reg.dispatch_creature_hook("npc_demo", CH::JustEngagedWith, &mut c_ctx));
    assert_eq!(cast_ids(&c_ctx.actions), vec![1234]);

    let mut cond = ConditionScriptCtxLikeCpp {
        param0: 99,
        ..Default::default()
    };
    assert_eq!(reg.dispatch_condition("missing", &mut cond), None);
    assert_eq!(reg.dispatch_condition("cond_demo", &mut cond), Some(true));

    let ev = ConversationScriptEventLikeCpp {
        kind: ConversationScriptEventKindLikeCpp::Start,
        script_name: "conv_demo".into(),
        conversation_guid: ObjectGuid::create_player(1, 5),
        conversation_id: 100,
        map_id: 0,
        instance_id: 0,
        actor_guid: None,
        line_id: None,
    };
    let mut conv = ConversationWorldScriptCtxLikeCpp::new(ev);
    assert!(reg.dispatch_conversation("conv_demo", &mut conv) && conv.actions.len() == 1);

    let mut ach = AchievementCriteriaCtxLikeCpp {
        criteria_id: 777,
        ..Default::default()
    };
    let ach_ok = reg.dispatch_achievement_criteria("ach_demo", &mut ach);
    assert_eq!(ach_ok, Some(true));

    let mut pl = PlayerScriptCtxLikeCpp::new(p_snap(10, 1, Position::ZERO));
    assert_eq!(reg.dispatch_all_player_hooks(PH::OnLogin, &mut pl), 2);
    let order: Vec<&str> = pl
        .actions
        .iter()
        .filter_map(|a| match a {
            Act::CustomNote { detail, .. } => Some(detail.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(order, vec!["a", "b"]);
}

#[test]
fn zero_edge_bridge_dispatches_all_eight_event_variants() {
    let reg = demo_registry();
    let run = |e: &Ev| dispatch_world_script_event_with_registry_like_cpp(&reg, e);
    let (player_guid, creature_guid, go_guid) = (
        ObjectGuid::create_player(1, 50),
        mo::test_creature_guid(50),
        mo::test_gameobject_guid(50, 50),
    );
    let (map_id, instance_id, target_guid, code) = (0, 0, None, None);
    let (creature_entry, go_entry, action) = (1, 50, 1);
    let e1 = Ev::ConditionCheck {
        script_name: "cond_demo".into(),
        source_guid: player_guid,
        target_guid,
        map_id,
        instance_id,
        param0: 99,
        param1: 0,
        param2: 0,
    };
    let e2 = Ev::AchievementCriteriaCheck {
        script_name: "ach_demo".into(),
        player_guid,
        target_guid,
        criteria_id: 777,
        map_id,
        instance_id,
    };
    let e3 = Ev::AreaTriggerOnTrigger {
        script_name: "at_demo".into(),
        trigger_id: 555,
        player_guid,
        map_id,
        instance_id,
        entered: true,
    };
    let e4 = Ev::CreatureGossipHello {
        script_name: "npc_demo".into(),
        creature_guid,
        creature_entry,
        player_guid,
        map_id,
        instance_id,
    };
    let e5 = Ev::CreatureGossipSelect {
        script_name: "npc_demo".into(),
        creature_guid,
        creature_entry,
        player_guid,
        menu_id: 12,
        gossip_list_id: 0,
        action,
        code: code.clone(),
        map_id,
        instance_id,
    };
    let e6 = Ev::GameObjectGossipHello {
        script_name: "go_demo".into(),
        go_guid,
        go_entry,
        player_guid,
        map_id,
        instance_id,
    };
    let e7 = Ev::GameObjectGossipSelect {
        script_name: "go_demo".into(),
        go_guid,
        go_entry,
        player_guid,
        menu_id: 3,
        gossip_list_id: 1,
        action,
        code,
        map_id,
        instance_id,
    };
    let e8 = Ev::PlayerHook {
        script_name: "pl_b".into(),
        hook_kind: PH::OnUpdateZone as u8,
        player_guid,
        other_guid: None,
        map_id,
        instance_id,
        param0: 12,
        param1: 34,
    };
    assert!(run(&e1).verdict && run(&e2).verdict && run(&e3).verdict && run(&e8).handled);
    assert_eq!(run(&e4).send_gossip_menu, Some((9001, 0)));
    assert!(run(&e5).close_gossip && run(&e6).close_gossip && run(&e7).close_gossip);
    assert_eq!(
        dispatch_world_script_with_hook_like_cpp(None, &e8),
        WorldScriptHookOutcomeLikeCpp::default()
    );
}

#[test]
fn state_table_event_scheduler_rng_and_distances_work() {
    let table = WorldScriptStateTableLikeCpp::new();
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, 100, 10);
    table.with_state_mut(guid, |st| {
        st.phase = 2;
        st.schedule_event(1, 1000);
        st.schedule_event(2, 500);
        st.schedule_event(3, 1500);
        st.cancel_event(3);
        st.set_flag(7, true);
        st.set_bool_flag(3, true);
        assert!(st.track_guid_once(guid) && !st.track_guid_once(guid));
    });
    let d1 = table.with_state_mut(guid, |s| s.update_events(600));
    let d2 = table.with_state_mut(guid, |s| s.update_events(400));
    assert_eq!((d1, d2), (vec![2], vec![1]));
    let snap = table.get_cloned(guid).expect("state exists");
    assert!(snap.phase == 2 && snap.has_flag(7) && snap.has_bool_flag(3));
    assert!(table.remove(guid) && !table.contains(guid));

    seed_world_script_rng_like_cpp(12_345);
    let r1 = world_script_rng_u32_like_cpp();
    seed_world_script_rng_like_cpp(12_345);
    assert_eq!(r1, world_script_rng_u32_like_cpp());
    assert!((0..32).all(|_| (10..=20).contains(&world_script_rng_range_like_cpp(10, 20))));
    assert!(!world_script_roll_chance_like_cpp(0) && world_script_roll_chance_like_cpp(100));

    let (a, b) = (Position::xyz(0.0, 0.0, 0.0), Position::xyz(3.0, 4.0, 12.0));
    assert!((distance_2d_like_cpp(a, b) - 5.0).abs() < 1e-4);
    assert!((distance_3d_like_cpp(a, b) - 13.0).abs() < 1e-4);
}

#[test]
fn executor_flushes_creature_and_post_map_actions() {
    let mgr = mo::shared_map_manager();
    let target = ObjectGuid::create_creature_like_cpp(1, 0, 2001, 801);
    let pg = ObjectGuid::create_player(1, 802);
    let pos = Position::xyz(10.0, 20.0, 0.0);
    mo::add_canonical_test_creature_on_map(&mgr, target, 2001, pos, 0, 0, 0);
    let (faction_id, flags, display_id) = (14, UnitFlags::NON_ATTACKABLE.bits(), 4444);
    let (stand_state, phase_id, apply) = (UnitStandStateType::Kneel as u8, 170, true);
    let (owner, event_id, delay_ms) = (target, 9, 250);
    let actions = vec![
        Act::SetFaction { target, faction_id },
        Act::SetUnitFlags { target, flags },
        Act::SetWalk { target, walk: true },
        Act::SetStandState {
            target,
            stand_state,
        },
        Act::Mount { target, display_id },
        Act::SetDisplayId {
            target,
            display_id: 5555,
        },
        Act::SetPhaseShift {
            target,
            phase_id,
            apply,
        },
        Act::SetHpPct { target, pct: 50.0 },
        Act::SummonCreature {
            summoner: target,
            entry: 2002,
            position: pos,
            despawn_ms: 0,
            summon_type: 0,
        },
        Act::ScheduleEvent {
            owner,
            event_id,
            delay_ms,
        },
        Act::cast_spell(target, pg, 133, true),
    ];
    let sum = flush_world_script_actions_on_manager_like_cpp(&mgr, 0, 0, target, &actions);
    assert_eq!(sum.spawned_creatures.len(), 1);
    {
        let g = mgr.lock().unwrap();
        let m = g.find_map(0, 0).unwrap().map();
        let u = m.get_typed_creature(target).unwrap().unit();
        let d = u.data();
        assert_eq!((d.faction_template, d.mount_display_id), (14, 4444));
        assert_eq!((d.display_id, d.health), (5555, 50));
        assert!(u.unit_flags_like_cpp().contains(UnitFlags::NON_ATTACKABLE));
        assert!(u.movement_flags_like_cpp().contains(MovementFlag::WALKING));
        assert_eq!(u.stand_state_like_cpp(), UnitStandStateType::Kneel);
        assert!(u.world().phase_shift().has_phase_like_cpp(170));
    }
    assert!(get_world_script_state_like_cpp(target).is_some_and(|s| s.events == vec![(9, 250)]));
    let _ = cleanup_world_script_state_like_cpp(target);
    let _ = clear_delayed_script_events_for_owner_like_cpp(target);
}

#[test]
fn executor_flushes_go_and_player_actions() {
    let mgr = mo::shared_map_manager();
    let player = ObjectGuid::create_player(1, 812);
    let go_guid = ObjectGuid::create_gameobject_like_cpp(1, 0, 3001, 813);
    let pos = Position::xyz(12.0, 20.0, 0.0);
    mo::add_canonical_test_player_on_map(&mgr, player, pos, 0, 0);
    mo::add_canonical_test_gameobject_on_map(&mgr, go_guid, 3001, pos, 0, 0);
    {
        let mut g = mgr.lock().unwrap();
        let m = g.find_map_mut(0, 0).unwrap().map_mut();
        let p = m.get_typed_player_mut(player).unwrap();
        let q = PlayerQuestStatusRecord {
            quest_id: 500,
            status: 3,
            explored: false,
            accept_time_secs: 0,
            end_time_secs: 0,
            objective_counts: Vec::new(),
            slot: 0,
        };
        p.gameplay_state_mut().quests.insert_status_like_cpp(500, q);
        let fac = PlayerFactionStateLikeCpp::new_like_cpp(72, 1, ReputationFlagsLikeCpp::NONE);
        p.reputation_mut_like_cpp().insert_faction_like_cpp(fac);
    }
    let (user, quest_id, faction_id, delta) = (Some(player), 500, 72, 250);
    let actions = vec![
        Act::UseGameObject { go_guid, user },
        Act::AreaExploredOrEventHappens { player, quest_id },
        Act::ModifyReputation {
            player,
            faction_id,
            delta,
        },
        Act::SpawnGameObject {
            summoner: player,
            entry: 3002,
            position: pos,
            despawn_secs: 0,
        },
    ];
    let sum = flush_world_script_actions_on_manager_like_cpp(&mgr, 0, 0, player, &actions);
    assert_eq!(sum.spawned_gameobjects.len(), 1);
    let g = mgr.lock().unwrap();
    let m = g.find_map(0, 0).unwrap().map();
    let go = m.get_typed_game_object(go_guid).unwrap();
    assert_eq!(
        (go.data().state, go.loot_state()),
        (GoState::Active as i8, LootState::Activated)
    );
    let p = m.get_typed_player(player).unwrap();
    let qs = &p.gameplay_state().quests;
    let rp = p.reputation_like_cpp();
    assert_eq!(
        (
            qs.status_like_cpp(500).unwrap().status,
            rp.faction_like_cpp(1).unwrap().standing
        ),
        (1, 250)
    );
}

#[test]
fn tick_advances_registered_entities_and_skips_unscripted() {
    fn tick_c(c: &mut CreatureScriptCtxLikeCpp, _h: CH) {
        let (target, faction_id) = (c.creature.guid, 21);
        c.push_action(Act::SetFaction { target, faction_id });
    }
    fn tick_g(c: &mut GameObjectScriptCtxLikeCpp, _h: GH) {
        let (go_guid, state) = (c.go_guid, GoState::Active as i8);
        c.push_action(Act::SetGoState { go_guid, state });
    }
    let mgr = mo::shared_map_manager();
    let (sc, pc, sg) = (
        ObjectGuid::create_creature_like_cpp(1, 0, 4001, 901),
        ObjectGuid::create_creature_like_cpp(1, 0, 4002, 902),
        ObjectGuid::create_gameobject_like_cpp(1, 0, 4003, 903),
    );
    mo::add_canonical_test_creature_on_map(&mgr, sc, 4001, Position::ZERO, 0, 0, 0);
    mo::add_canonical_test_creature_on_map(&mgr, pc, 4002, Position::ZERO, 0, 0, 0);
    mo::add_canonical_test_gameobject_on_map(&mgr, sg, 4003, Position::ZERO, 0, 0);
    {
        let mut g = mgr.lock().unwrap();
        let m = g.find_map_mut(0, 0).unwrap().map_mut();
        m.get_typed_creature_mut(sc)
            .unwrap()
            .set_ai_identity_names_runtime_like_cpp("", "npc_t");
        m.get_typed_game_object_mut(sg)
            .unwrap()
            .set_go_state(GoState::Ready);
    }
    let empty = WorldScriptRegistryLikeCpp::new();
    let s0 = tick_world_scripts_on_maps_with_registry_like_cpp(&mgr, 100, &empty, None);
    assert_eq!(s0, WorldScriptTickSummaryLikeCpp::default());
    let mut reg = WorldScriptRegistryLikeCpp::new();
    reg.register_creature_script(
        "npc_t",
        CreatureScriptHandlerLikeCpp::new(&[CH::UpdateAi], tick_c),
    );
    reg.register_gameobject_script(
        "go_t",
        GameObjectScriptHandlerLikeCpp::new(&[GH::UpdateAi], tick_g),
    );
    let tpl = GameObjectTemplateLifecycleRecordLikeCpp {
        entry: 4003,
        go_type: 0,
        display_id: 0,
        name: "Door".into(),
        size: 1.0,
        data: [0; 35],
        content_tuning_id: 0,
        ai_name: String::new(),
        script_name: "go_t".into(),
        string_id: String::new(),
        addon: None,
    };
    let store = GameObjectTemplateLifecycleStoreLikeCpp::from_templates([tpl]);
    let s = tick_world_scripts_on_maps_with_registry_like_cpp(&mgr, 100, &reg, Some(&store));
    assert_eq!(
        (s.creatures_ticked, s.gameobjects_ticked, s.actions_executed),
        (1, 1, 2)
    );
    let g = mgr.lock().unwrap();
    let m = g.find_map(0, 0).unwrap().map();
    let fac = |id| {
        m.get_typed_creature(id)
            .unwrap()
            .unit()
            .data()
            .faction_template
    };
    let st = m.get_typed_game_object(sg).unwrap().data().state;
    assert_eq!((fac(sc), fac(pc), st), (21, 35, GoState::Active as i8));
}

#[test]
fn all_eight_spell_areatriggers_registered_exact_set() {
    let reg = global_world_script_registry_like_cpp();
    assert_eq!(spell_areatriggers::SCRIPT_NAMES.len(), 8);
    for &name in spell_areatriggers::SCRIPT_NAMES {
        assert!(reg.has_areatrigger_script(name), "missing {name}");
    }
}

#[test]
fn spell_at_blizzard_and_ashen_hallow_parity() {
    const BLIZ: &str = "areatrigger_mage_blizzard";
    const ASHEN: &str = "areatrigger_pal_ashen_hallow";
    let caster = p_snap(1001, 1, Position::xyz(5.0, 6.0, 0.0));
    let other = p_snap(1002, 1, Position::xyz(5.0, 6.0, 0.0));
    let (bg, mut b) = mk_at(
        1001,
        190_356,
        Position::xyz(10.0, 20.0, 0.0),
        caster.clone(),
    );
    fire_at(BLIZ, AtH::OnCreate, &mut b);
    b.diff_ms = 500;
    fire_at(BLIZ, AtH::OnUpdate, &mut b);
    assert!(b.actions.is_empty());
    b.diff_ms = 1500;
    fire_at(BLIZ, AtH::OnUpdate, &mut b);
    assert_eq!(cast_ids(&b.actions), vec![190_357, 190_357]);
    fire_at(BLIZ, AtH::OnRemove, &mut b);
    assert!(get_world_script_state_like_cpp(bg).is_none());

    let (ag, mut ah) = mk_at(1002, 316_958, Position::xyz(1.0, 2.0, 0.0), caster.clone());
    ah.period_ms = Some(1500);
    fire_at(ASHEN, AtH::OnCreate, &mut ah);
    ah.diff_ms = 1500;
    fire_at(ASHEN, AtH::OnUpdate, &mut ah);
    assert_eq!(cast_ids(&ah.actions), vec![317_223, 317_221]);
    ah.actions.clear();
    ah.unit = Some(other);
    fire_at(ASHEN, AtH::OnUnitEnter, &mut ah);
    assert!(ah.actions.is_empty());
    ah.unit = Some(caster);
    fire_at(ASHEN, AtH::OnUnitEnter, &mut ah);
    assert_eq!(cast_ids(&ah.actions), vec![330_382]);
    ah.actions.clear();
    fire_at(ASHEN, AtH::OnUnitExit, &mut ah);
    assert!(matches!(
        ah.actions[0],
        Act::RemoveAura {
            spell_id: 330_382,
            ..
        }
    ));
    fire_at(ASHEN, AtH::OnRemove, &mut ah);
    assert!(get_world_script_state_like_cpp(ag).is_none());
}

#[test]
fn spell_at_consecration_feather_and_halo_parity() {
    const CONS: &str = "areatrigger_pal_consecration";
    const FEAT: &str = "areatrigger_pri_angelic_feather";
    const HALO: &str = "areatrigger_pri_halo";
    let mut pal = p_snap(2001, 1, Position::ZERO);
    pal.primary_specialization_id = 66;
    pal.active_aura_spell_ids.push(204_054);
    let enemy = c_snap(90, 2002, 14, Position::ZERO);
    let ally = p_snap(2003, 1, Position::ZERO);

    let (_, mut cc) = mk_at(2001, 26_573, Position::ZERO, pal.clone());
    cc.unit = Some(pal.clone());
    fire_at(CONS, AtH::OnUnitEnter, &mut cc);
    assert_eq!(cast_ids(&cc.actions), vec![188_370]);
    cc.actions.clear();
    cc.unit = Some(enemy.clone());
    fire_at(CONS, AtH::OnUnitEnter, &mut cc);
    assert_eq!(cast_ids(&cc.actions), vec![204_242]);
    cc.actions.clear();
    cc.unit = Some(pal);
    fire_at(CONS, AtH::OnUnitExit, &mut cc);
    assert_eq!(cc.actions.len(), 2);

    let mut holy = p_snap(2004, 1, Position::ZERO);
    holy.primary_specialization_id = 65;
    let (_, mut neg) = mk_at(2002, 26_573, Position::ZERO, holy.clone());
    neg.unit = Some(holy);
    fire_at(CONS, AtH::OnUnitEnter, &mut neg);
    assert!(neg.actions.is_empty());

    let (_, mut af) = mk_at(2003, 158_624, Position::ZERO, ally.clone());
    af.existing_same_spell_at_guids = vec![at_guid(1), at_guid(2), at_guid(3)];
    fire_at(FEAT, AtH::OnInitialize, &mut af);
    assert!(
        matches!(af.actions.as_slice(), [Act::DespawnTarget { target, .. }] if *target == at_guid(1))
    );
    af.actions.clear();
    af.unit = Some(enemy.clone());
    fire_at(FEAT, AtH::OnUnitEnter, &mut af);
    assert!(af.actions.is_empty() && !af.remove_trigger);
    af.unit = Some(ally.clone());
    fire_at(FEAT, AtH::OnUnitEnter, &mut af);
    assert!(af.set_duration_ms == Some(0) && af.remove_trigger);
    assert_eq!(cast_ids(&af.actions), vec![121_557]);

    let (_, mut halo) = mk_at(2004, 120_517, Position::ZERO, ally.clone());
    halo.unit = Some(enemy);
    fire_at(HALO, AtH::OnUnitEnter, &mut halo);
    assert_eq!(cast_ids(&halo.actions), vec![120_696]);
    halo.actions.clear();
    halo.spell_id = 120_644;
    halo.unit = Some(ally);
    fire_at(HALO, AtH::OnUnitEnter, &mut halo);
    assert_eq!(cast_ids(&halo.actions), vec![390_971]);
}

#[test]
fn spell_at_divine_star_earthquake_and_wind_rush_parity() {
    const DSTAR: &str = "areatrigger_pri_divine_star";
    const QUAKE: &str = "areatrigger_sha_earthquake";
    const WRUSH: &str = "areatrigger_sha_wind_rush_totem";
    let mut caster = p_snap(3001, 1, Position::new(0.0, 0.0, 0.0, 0.0));
    caster.spell_power = 1000;
    let ally = p_snap(3002, 1, Position::xyz(5.0, 0.0, 0.0));
    let enemy = c_snap(77, 3003, 14, Position::xyz(10.0, 0.0, 0.0));

    let (dsg, mut ds) = mk_at(3001, 110_744, Position::ZERO, caster.clone());
    ds.effect1_value = 24.0;
    fire_at(DSTAR, AtH::OnInitialize, &mut ds);
    assert_eq!(
        ds.spline_request.as_ref().map(|s| s.duration_ms),
        Some(1000)
    );
    ds.unit = Some(enemy.clone());
    fire_at(DSTAR, AtH::OnUnitEnter, &mut ds);
    fire_at(DSTAR, AtH::OnUnitEnter, &mut ds);
    assert_eq!(cast_ids(&ds.actions), vec![122_128]);
    ds.position = Position::xyz(24.0, 0.0, 0.0);
    ds.spline_request = None;
    fire_at(DSTAR, AtH::OnDestinationReached, &mut ds);
    assert!(
        ds.spline_request
            .as_ref()
            .is_some_and(|s| s.points.len() == 4)
    );
    ds.spline_request = None;
    ds.diff_ms = 250;
    ds.actions.clear();
    fire_at(DSTAR, AtH::OnUpdate, &mut ds);
    assert!(ds.spline_request.is_some());
    fire_at(DSTAR, AtH::OnUnitExit, &mut ds);
    assert_eq!(cast_ids(&ds.actions), vec![122_128]);
    ds.position = Position::xyz(0.01, 0.0, 0.0);
    fire_at(DSTAR, AtH::OnDestinationReached, &mut ds);
    assert!(ds.remove_trigger && get_world_script_state_like_cpp(dsg).is_none());

    let (eqg, mut eq) = mk_at(3002, 61_882, Position::xyz(4.0, 4.0, 0.0), caster.clone());
    eq.period_ms = Some(1000);
    eq.damage_multiplier = 2.0;
    fire_at(QUAKE, AtH::OnCreate, &mut eq);
    eq.diff_ms = 50;
    fire_at(QUAKE, AtH::OnUpdate, &mut eq);
    assert!(matches!(
        eq.actions[0],
        Act::CastSpell { spell_id: 77_478, bp0: Some(426), original_caster: Some(o), .. } if o == eqg
    ));
    assert!(earthquake_add_stunned_target_like_cpp(eqg, enemy.guid));
    assert!(!earthquake_add_stunned_target_like_cpp(eqg, enemy.guid));
    fire_at(QUAKE, AtH::OnRemove, &mut eq);
    assert!(get_world_script_state_like_cpp(eqg).is_none());

    let (wrg, mut wr) = mk_at(3003, 192_077, Position::ZERO, caster);
    wr.inside_units = vec![ally.clone(), enemy.clone()];
    fire_at(WRUSH, AtH::OnCreate, &mut wr);
    wr.unit = Some(enemy);
    fire_at(WRUSH, AtH::OnUnitEnter, &mut wr);
    assert!(wr.actions.is_empty());
    wr.unit = Some(ally.clone());
    fire_at(WRUSH, AtH::OnUnitEnter, &mut wr);
    assert_eq!(cast_ids(&wr.actions), vec![192_082]);
    wr.actions.clear();
    wr.diff_ms = 2000;
    fire_at(WRUSH, AtH::OnUpdate, &mut wr);
    assert!(wr.actions.is_empty());
    wr.diff_ms = 2500;
    fire_at(WRUSH, AtH::OnUpdate, &mut wr);
    assert!(matches!(
        wr.actions.as_slice(),
        [Act::CastSpell { spell_id: 192_082, target, .. }] if *target == ally.guid
    ));
    fire_at(WRUSH, AtH::OnRemove, &mut wr);
    assert!(get_world_script_state_like_cpp(wrg).is_none());
}
