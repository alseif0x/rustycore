// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Tests for the SmartAI domain engine and interpreter (Part-2 Wave P2.2a).

use wow_core::ObjectGuid;

use super::*;

fn row(
    entry_or_guid: i64,
    source_type: SmartScriptType,
    event_id: u32,
    event_type: SmartEventType,
    action_type: SmartActionType,
) -> SmartScriptHolder {
    SmartScriptHolder {
        entry_or_guid,
        source_type,
        event_id,
        link: 0,
        difficulties: Vec::new(),
        event_type: event_type as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: action_type as u8,
        action_params: [0; 7],
        target_type: SmartTargetType::Victim as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    }
}

#[test]
fn store_prefers_per_guid_script_over_template_entry() {
    let mut entry_row = row(
        299,
        SmartScriptType::Creature,
        0,
        SmartEventType::Aggro,
        SmartActionType::Talk,
    );
    entry_row.action_params[0] = 1;

    let mut guid_row = row(
        -500,
        SmartScriptType::Creature,
        0,
        SmartEventType::Aggro,
        SmartActionType::Talk,
    );
    guid_row.action_params[0] = 9;

    let store = SmartScriptStore::from_rows(vec![entry_row, guid_row]);
    assert_eq!(store.len(), 2);
    assert_eq!(
        store.get_script_for_creature(299, 500)[0].action_params[0],
        9
    );
    assert_eq!(
        store.get_script_for_creature(299, 501)[0].action_params[0],
        1
    );
}

#[test]
fn aggro_phase_transition_update_ic_timer_health_pct_and_reset_work_like_cpp() {
    let mut aggro = row(
        100,
        SmartScriptType::Creature,
        0,
        SmartEventType::Aggro,
        SmartActionType::Talk,
    );
    aggro.action_params[0] = 0;
    aggro.link = 1;

    let mut set_phase = row(
        100,
        SmartScriptType::Creature,
        1,
        SmartEventType::Link,
        SmartActionType::SetEventPhase,
    );
    set_phase.action_params[0] = 1;

    let mut cast_ic = row(
        100,
        SmartScriptType::Creature,
        2,
        SmartEventType::UpdateIc,
        SmartActionType::Cast,
    );
    cast_ic.event_phase_mask = 1; // phase 1 only
    cast_ic.event_params = [1000, 1000, 3000, 3000, 0];
    cast_ic.action_params[0] = 133; // Fireball

    let mut low_hp = row(
        100,
        SmartScriptType::Creature,
        3,
        SmartEventType::HealthPct,
        SmartActionType::FleeForAssist,
    );
    low_hp.event_flags = smart_event_flags::NOT_REPEATABLE;
    low_hp.event_params = [0, 20, 0, 0, 0];
    low_hp.action_params[0] = 1;

    let mut on_reset = row(
        100,
        SmartScriptType::Creature,
        4,
        SmartEventType::Reset,
        SmartActionType::SetReactState,
    );
    on_reset.action_params[0] = SmartReactState::Defensive as u32;

    let store = SmartScriptStore::from_rows(vec![aggro, set_phase, cast_ic, low_hp, on_reset]);
    let mut rt = SmartScriptRuntime::new(store.get_script(100, SmartScriptType::Creature), 42);
    let invoker = ObjectGuid::create_player(1, 77);
    let mut ctx = SmartEventContext {
        invoker: Some(invoker),
        health_pct: Some(100),
        ..Default::default()
    };

    // OOC update does NOT fire UpdateIc.
    assert!(rt.on_update(2000, &ctx, Some(&store)).is_empty());

    // Aggro fires Talk + linked SetEventPhase(1).
    rt.set_in_combat(true);
    let out = rt.process_events_for(SmartEventType::Aggro, &ctx, Some(&store));
    assert_eq!(out.len(), 1);
    assert!(matches!(
        out[0],
        SmartActionOutput::Talk { group_id: 0, .. }
    ));
    assert_eq!(rt.phase(), 1);

    // 900ms IC -> timer not expired yet; +200ms -> casts Fireball (133).
    assert!(rt.on_update(900, &ctx, Some(&store)).is_empty());
    let out = rt.on_update(200, &ctx, Some(&store));
    assert_eq!(out.len(), 1);
    assert!(matches!(
        out[0],
        SmartActionOutput::Cast { spell_id: 133, .. }
    ));

    // Repeat interval 3000ms -> does not recast at +2900ms, recasts at +200ms.
    assert!(rt.on_update(2900, &ctx, Some(&store)).is_empty());
    assert_eq!(rt.on_update(200, &ctx, Some(&store)).len(), 1);

    // Drop HP to 15% -> FleeForAssist fires ONCE (NOT_REPEATABLE).
    ctx.health_pct = Some(15);
    let flee = rt.on_update(100, &ctx, Some(&store));
    assert!(matches!(
        flee.as_slice(),
        [SmartActionOutput::FleeForAssist { with_emote: true }]
    ));
    assert!(rt.on_update(100, &ctx, Some(&store)).is_empty());

    // OnReset clears phase back to 0, re-arms NOT_REPEATABLE, and fires SMART_EVENT_RESET.
    let reset_out = rt.on_reset(Some(&store), &ctx);
    assert_eq!(rt.phase(), 0);
    assert_eq!(rt.react_state(), SmartReactState::Defensive);
    assert!(matches!(
        reset_out.as_slice(),
        [SmartActionOutput::SetReactState {
            state: SmartReactState::Defensive
        }]
    ));
}

#[test]
fn timed_events_counters_and_timed_action_list_execute_in_order() {
    let mut create_te = row(
        200,
        SmartScriptType::Creature,
        0,
        SmartEventType::GossipHello,
        SmartActionType::CreateTimedEvent,
    );
    create_te.action_params = [7, 500, 500, 0, 0, 100, 0];

    let mut on_te = row(
        200,
        SmartScriptType::Creature,
        1,
        SmartEventType::TimedEventTriggered,
        SmartActionType::SetCounter,
    );
    on_te.event_params[0] = 7;
    on_te.action_params = [1, 3, 0, 0, 0, 0, 0];

    let mut on_counter = row(
        200,
        SmartScriptType::Creature,
        2,
        SmartEventType::CounterSet,
        SmartActionType::CallTimedActionList,
    );
    on_counter.event_params = [1, 3, 0, 0, 0];
    on_counter.action_params = [20001, 0, 2, 0, 0, 0, 0];

    let mut tal_step1 = row(
        20001,
        SmartScriptType::TimedActionList,
        0,
        SmartEventType::Update,
        SmartActionType::PlayEmote,
    );
    tal_step1.event_params = [200, 200, 0, 0, 0];
    tal_step1.action_params[0] = 1; // ONESHOT_TALK

    let mut tal_step2 = row(
        20001,
        SmartScriptType::TimedActionList,
        1,
        SmartEventType::Update,
        SmartActionType::ForceDespawn,
    );
    tal_step2.event_params = [400, 400, 0, 0, 0];
    tal_step2.action_params[0] = 1000;

    let store =
        SmartScriptStore::from_rows(vec![create_te, on_te, on_counter, tal_step1, tal_step2]);
    let mut rt = SmartScriptRuntime::new(store.get_script(200, SmartScriptType::Creature), 7);
    let ctx = SmartEventContext::default();

    // GossipHello schedules timed event 7 (500ms).
    assert!(
        rt.process_events_for(SmartEventType::GossipHello, &ctx, Some(&store))
            .is_empty()
    );
    // At 500ms -> timed event 7 fires -> SetCounter(1, +3) -> CounterSet(1, 3) -> CallTimedActionList(20001).
    assert!(rt.on_update(500, &ctx, Some(&store)).is_empty());
    assert_eq!(rt.counter(1), 3);

    // At +200ms -> ActionList step 1 emits PlayEmote(1).
    let step1 = rt.on_update(200, &ctx, Some(&store));
    assert!(matches!(
        step1.as_slice(),
        [SmartActionOutput::PlayEmote { emote_id: 1, .. }]
    ));

    // At +200ms (total 400ms) -> ActionList step 2 emits ForceDespawn(1000).
    let step2 = rt.on_update(200, &ctx, Some(&store));
    assert!(matches!(
        step2.as_slice(),
        [SmartActionOutput::ForceDespawn { delay_ms: 1000, .. }]
    ));
}

#[test]
fn dont_reset_and_difficulty_filter_are_enforced() {
    let mut ev = row(
        300,
        SmartScriptType::Creature,
        0,
        SmartEventType::Death,
        SmartActionType::CallKilledMonster,
    );
    ev.difficulties = vec![2]; // Heroic only
    ev.event_flags = smart_event_flags::NOT_REPEATABLE | smart_event_flags::DONT_RESET;
    ev.action_params[0] = 300;

    let mut rt = SmartScriptRuntime::new(&[ev], 9);

    // Difficulty 1 (Normal) must NOT trigger.
    let normal_ctx = SmartEventContext {
        difficulty_id: 1,
        ..Default::default()
    };
    assert!(
        rt.process_events_for(SmartEventType::Death, &normal_ctx, None)
            .is_empty()
    );

    // Difficulty 2 (Heroic) triggers once; OnReset does NOT re-arm because DONT_RESET is set.
    let heroic_ctx = SmartEventContext {
        difficulty_id: 2,
        ..Default::default()
    };
    assert_eq!(
        rt.process_events_for(SmartEventType::Death, &heroic_ctx, None)
            .len(),
        1
    );
    rt.on_reset(None, &heroic_ctx);
    assert!(
        rt.process_events_for(SmartEventType::Death, &heroic_ctx, None)
            .is_empty()
    );
}

#[test]
fn random_range_timed_action_list_and_wp_actions_dispatch_like_cpp() {
    let mut trigger = row(
        400,
        SmartScriptType::Creature,
        0,
        SmartEventType::GossipHello,
        SmartActionType::CallRandomRangeTimedActionList,
    );
    trigger.action_params[0] = 40001;
    trigger.action_params[1] = 40001;

    let mut tal_wp = row(
        40001,
        SmartScriptType::TimedActionList,
        0,
        SmartEventType::UpdateOoc,
        SmartActionType::WpStart,
    );
    tal_wp.event_params = [100, 100, 0, 0, 0];
    tal_wp.action_params = [1, 777, 1, 50, 0, 0, 0];

    let store = SmartScriptStore::from_rows(vec![trigger, tal_wp]);
    let mut rt = SmartScriptRuntime::new(store.get_script(400, SmartScriptType::Creature), 11);
    let ctx = SmartEventContext::default();

    assert!(
        rt.process_events_for(SmartEventType::GossipHello, &ctx, Some(&store))
            .is_empty()
    );
    let emitted = rt.on_update(100, &ctx, Some(&store));
    assert!(matches!(
        emitted.as_slice(),
        [SmartActionOutput::WpStart {
            run: true,
            path_id: 777,
            repeat: true,
            quest_id: 50,
            ..
        }]
    ));
}

#[test]
fn p2_79_actions_emit_expected_outputs() {
    let cases = [
        (SmartActionType::SetInstData64, [7, 0, 0, 0, 0, 0, 0]),
        (SmartActionType::SendTargetToTarget, [4, 0, 0, 0, 0, 0, 0]),
        (SmartActionType::SetHealthRegen, [0, 0, 0, 0, 0, 0, 0]),
        (SmartActionType::RespawnBySpawnId, [0, 9001, 0, 0, 0, 0, 0]),
        (SmartActionType::PlayCinematic, [444, 0, 0, 0, 0, 0, 0]),
        (SmartActionType::OverrideLight, [12, 3, 44, 1000, 0, 0, 0]),
    ];
    let rows: Vec<_> = cases
        .iter()
        .enumerate()
        .map(|(i, &(act, params))| {
            let mut r = row(
                500,
                SmartScriptType::Creature,
                i as u32,
                SmartEventType::AiInit,
                act,
            );
            r.action_params = params;
            r
        })
        .collect();
    let store = SmartScriptStore::from_rows(rows);
    let mut rt = SmartScriptRuntime::new(store.get_script(500, SmartScriptType::Creature), 1);
    let emitted = rt.process_events_for(
        SmartEventType::AiInit,
        &SmartEventContext::default(),
        Some(&store),
    );
    assert_eq!(emitted.len(), 6);
    assert!(matches!(
        emitted[0],
        SmartActionOutput::SetInstData64 { field: 7, .. }
    ));
    assert!(matches!(
        emitted[1],
        SmartActionOutput::SendTargetToTarget { id: 4, .. }
    ));
    assert!(matches!(
        emitted[2],
        SmartActionOutput::SetHealthRegen { enabled: false, .. }
    ));
    assert!(matches!(
        emitted[3],
        SmartActionOutput::RespawnBySpawnId {
            spawn_type: 0,
            spawn_id: 9001
        }
    ));
    assert!(matches!(
        emitted[4],
        SmartActionOutput::PlayCinematic {
            cinematic_id: 444,
            ..
        }
    ));
    assert!(matches!(
        emitted[5],
        SmartActionOutput::OverrideLight {
            zone_id: 12,
            area_light_id: 3,
            override_light_id: 44,
            transition_ms: 1000
        }
    ));
}

#[test]
fn p2_83_actions_emit_expected_outputs() {
    let mut move_off = row(
        501,
        SmartScriptType::Creature,
        0,
        SmartEventType::AiInit,
        SmartActionType::MoveOffset,
    );
    move_off.action_params = [9, 0, 0, 0, 0, 0, 0];
    move_off.target_x = 3.0;
    move_off.target_y = -4.0;
    move_off.target_z = 1.5;
    move_off.event_flags = smart_event_flags::WHILE_CHARMED;

    let mut rand_move = row(
        501,
        SmartScriptType::Creature,
        1,
        SmartEventType::AiInit,
        SmartActionType::RandomMove,
    );
    rand_move.action_params = [15, 0, 0, 0, 0, 0, 0];

    let mut pause = row(
        501,
        SmartScriptType::Creature,
        2,
        SmartEventType::AiInit,
        SmartActionType::PauseMovement,
    );
    pause.action_params = [1, 2500, 1, 0, 0, 0, 0];

    let mut ranged = row(
        501,
        SmartScriptType::Creature,
        3,
        SmartEventType::AiInit,
        SmartActionType::SetRangedMovement,
    );
    ranged.action_params = [20, 90, 0, 0, 0, 0, 0];

    let mut equip = row(
        501,
        SmartScriptType::Creature,
        4,
        SmartEventType::AiInit,
        SmartActionType::Equip,
    );
    equip.action_params = [0, 0b101, 100, 200, 300, 0, 0];

    let mut load_eq = row(
        501,
        SmartScriptType::Creature,
        5,
        SmartEventType::AiInit,
        SmartActionType::LoadEquipment,
    );
    load_eq.action_params = [2, 0, 0, 0, 0, 0, 0];

    let store =
        SmartScriptStore::from_rows(vec![move_off, rand_move, pause, ranged, equip, load_eq]);
    let mut rt = SmartScriptRuntime::new(store.get_script(501, SmartScriptType::Creature), 1);
    let emitted = rt.process_events_for(
        SmartEventType::AiInit,
        &SmartEventContext::default(),
        Some(&store),
    );
    assert_eq!(emitted.len(), 6);
    assert!(
        matches!(emitted[0], SmartActionOutput::MoveOffset { point_id: 9, offset: [x, y, z], while_charmed: true, .. } if x == 3.0 && y == -4.0 && z == 1.5)
    );
    assert!(matches!(
        emitted[1],
        SmartActionOutput::RandomMove { distance: 15, .. }
    ));
    assert!(matches!(
        emitted[2],
        SmartActionOutput::PauseMovement {
            movement_slot: 1,
            pause_timer_ms: 2500,
            force: true,
            ..
        }
    ));
    assert!(matches!(
        emitted[3],
        SmartActionOutput::SetRangedMovement {
            distance: 20,
            angle_deg: 90,
            ..
        }
    ));
    assert!(matches!(
        emitted[4],
        SmartActionOutput::Equip {
            entry: 0,
            mask: 5,
            slots: [100, 200, 300],
            ..
        }
    ));
    assert!(matches!(
        emitted[5],
        SmartActionOutput::LoadEquipment {
            id: 2,
            force: false,
            ..
        }
    ));
}

#[test]
fn p2_86_actions_emit_expected_outputs_including_cross_cast_stored_casters() {
    let mut pg_add = row(
        502,
        SmartScriptType::Creature,
        0,
        SmartEventType::AiInit,
        SmartActionType::SetIngamePhaseGroup,
    );
    pg_add.action_params = [42, 1, 0, 0, 0, 0, 0];

    // Strict `apply == 1`: value 2 means remove, matching C++ SmartScript.cpp:1106.
    let mut pg_rm = row(
        502,
        SmartScriptType::Creature,
        1,
        SmartEventType::AiInit,
        SmartActionType::SetIngamePhaseGroup,
    );
    pg_rm.action_params = [42, 2, 0, 0, 0, 0, 0];

    let mut cross = row(
        502,
        SmartScriptType::Creature,
        2,
        SmartEventType::AiInit,
        SmartActionType::CrossCast,
    );
    cross.action_params = [5555, 0x21, SmartTargetType::Stored as u32, 7, 1, 2, 0];

    let mut trig = row(
        502,
        SmartScriptType::Creature,
        3,
        SmartEventType::AiInit,
        SmartActionType::TriggerGameEvent,
    );
    trig.action_params = [10_286, 1, 0, 0, 0, 0, 0];

    let stored_caster = ObjectGuid::new(0x2000, 77);
    let store = SmartScriptStore::from_rows(vec![pg_add, pg_rm, cross, trig]);
    let mut rt = SmartScriptRuntime::new(store.get_script(502, SmartScriptType::Creature), 1);
    rt.set_stored_targets(7, vec![stored_caster]);
    let emitted = rt.process_events_for(
        SmartEventType::AiInit,
        &SmartEventContext::default(),
        Some(&store),
    );
    assert_eq!(emitted.len(), 4);
    assert!(matches!(
        emitted[0],
        SmartActionOutput::SetIngamePhaseGroup {
            phase_group_id: 42,
            apply: true,
            ..
        }
    ));
    assert!(matches!(
        emitted[1],
        SmartActionOutput::SetIngamePhaseGroup {
            phase_group_id: 42,
            apply: false,
            ..
        }
    ));
    assert!(matches!(
        &emitted[2],
        SmartActionOutput::CrossCast { spell_id: 5555, cast_flags: 0x21, caster_target, .. }
            if caster_target.target_type == SmartTargetType::Stored
                && caster_target.stored == vec![stored_caster]
                && caster_target.params == [7, 1, 2, 0]
    ));
    assert!(matches!(
        emitted[3],
        SmartActionOutput::TriggerGameEvent {
            event_id: 10_286,
            use_sai_target_as_source: true,
            ..
        }
    ));
}

#[test]
fn p2_89_actions_emit_expected_outputs() {
    let mut wp = row(
        503,
        SmartScriptType::Creature,
        0,
        SmartEventType::AiInit,
        SmartActionType::StartClosestWaypoint,
    );
    wp.action_params = [10, 0, 20, 30, 0, 0, 40];
    let mut taxi = row(
        503,
        SmartScriptType::Creature,
        1,
        SmartEventType::AiInit,
        SmartActionType::ActivateTaxi,
    );
    taxi.action_params = [584, 0, 0, 0, 0, 0, 0];
    let store = SmartScriptStore::from_rows(vec![wp, taxi]);
    let mut rt = SmartScriptRuntime::new(store.get_script(503, SmartScriptType::Creature), 1);
    let emitted = rt.process_events_for(
        SmartEventType::AiInit,
        &SmartEventContext::default(),
        Some(&store),
    );
    assert_eq!(emitted.len(), 2);
    assert!(matches!(
        emitted[0],
        SmartActionOutput::StartClosestWaypoint {
            path_ids: [10, 0, 20, 30, 0, 0, 40],
            ..
        }
    ));
    assert!(matches!(
        emitted[1],
        SmartActionOutput::ActivateTaxi {
            taxi_path_id: 584,
            ..
        }
    ));
}

#[test]
fn p2_92_update_template_and_spawn_group_actions_including_delay() {
    let mut ut = row(
        504,
        SmartScriptType::Creature,
        0,
        SmartEventType::AiInit,
        SmartActionType::UpdateTemplate,
    );
    ut.action_params = [12_345, 1, 0, 0, 0, 0, 0];
    let mut sg_now = row(
        504,
        SmartScriptType::Creature,
        1,
        SmartEventType::AiInit,
        SmartActionType::SpawnSpawnGroup,
    );
    sg_now.action_params = [77, 0, 0, 0x03, 0, 0, 0];
    let mut sg_delay = row(
        504,
        SmartScriptType::Creature,
        2,
        SmartEventType::AiInit,
        SmartActionType::DespawnSpawnGroup,
    );
    sg_delay.action_params = [77, 500, 500, 0x04, 0, 0, 0];
    let store = SmartScriptStore::from_rows(vec![ut, sg_now, sg_delay]);
    let mut rt = SmartScriptRuntime::new(store.get_script(504, SmartScriptType::Creature), 1);
    let ctx = SmartEventContext::default();

    let emitted = rt.process_events_for(SmartEventType::AiInit, &ctx, Some(&store));
    assert_eq!(emitted.len(), 2);
    assert!(matches!(
        emitted[0],
        SmartActionOutput::UpdateTemplate {
            entry: 12_345,
            update_level: true,
            ..
        }
    ));
    assert!(matches!(
        emitted[1],
        SmartActionOutput::SpawnSpawnGroup {
            group_id: 77,
            spawn_flags: 0x03
        }
    ));

    assert!(rt.on_update(400, &ctx, Some(&store)).is_empty());
    let delayed = rt.on_update(100, &ctx, Some(&store));
    assert_eq!(delayed.len(), 1);
    assert!(matches!(
        delayed[0],
        SmartActionOutput::DespawnSpawnGroup {
            group_id: 77,
            spawn_flags: 0x04
        }
    ));
    assert!(rt.on_update(1_000, &ctx, Some(&store)).is_empty());
}

#[test]
fn p2_95_follow_summon_group_and_scene_actions_emit_expected_outputs() {
    let mut flw = row(
        505,
        SmartScriptType::Creature,
        0,
        SmartEventType::AiInit,
        SmartActionType::Follow,
    );
    flw.action_params = [3, 90, 4444, 5555, 1, 0, 0];
    let mut grp = row(
        505,
        SmartScriptType::Creature,
        1,
        SmartEventType::AiInit,
        SmartActionType::SummonCreatureGroup,
    );
    grp.action_params = [258, 1, 0, 0, 0, 0, 0]; // u8 cast -> 2
    let mut play = row(
        505,
        SmartScriptType::Creature,
        2,
        SmartEventType::AiInit,
        SmartActionType::ScenePlay,
    );
    play.action_params = [777, 0, 0, 0, 0, 0, 0];
    let mut cancel = row(
        505,
        SmartScriptType::Creature,
        3,
        SmartEventType::AiInit,
        SmartActionType::SceneCancel,
    );
    cancel.action_params = [777, 0, 0, 0, 0, 0, 0];
    let store = SmartScriptStore::from_rows(vec![flw, grp, play, cancel]);
    let mut rt = SmartScriptRuntime::new(store.get_script(505, SmartScriptType::Creature), 1);
    let inv = ObjectGuid::new(0x0800, 9);
    let ctx = SmartEventContext {
        invoker: Some(inv),
        ..SmartEventContext::default()
    };
    let emitted = rt.process_events_for(SmartEventType::AiInit, &ctx, Some(&store));
    assert_eq!(emitted.len(), 4);
    assert!(matches!(
        emitted[0],
        SmartActionOutput::Follow {
            dist: 3,
            angle: 90,
            entry: 4444,
            credit: 5555,
            credit_type: 1,
            ..
        }
    ));
    assert!(
        matches!(emitted[1], SmartActionOutput::SummonCreatureGroup { group: 2, attack_invoker: true, invoker: Some(g) } if g == inv)
    );
    assert!(matches!(
        emitted[2],
        SmartActionOutput::ScenePlay { scene_id: 777, .. }
    ));
    assert!(matches!(
        emitted[3],
        SmartActionOutput::SceneCancel { scene_id: 777, .. }
    ));
}

#[test]
fn p2_98_create_conversation_and_personal_clone_truncate_and_resume_action_list() {
    let mut conv = row(
        600,
        SmartScriptType::Creature,
        0,
        SmartEventType::AiInit,
        SmartActionType::CreateConversation,
    );
    conv.action_params = [1234, 0, 0, 0, 0, 0, 0];
    let mut al0 = row(
        600,
        SmartScriptType::TimedActionList,
        0,
        SmartEventType::Update,
        SmartActionType::BecomePersonalCloneForPlayer,
    );
    al0.action_params = [1, 30_000, 0, 0, 0, 0, 0];
    al0.target_type = SmartTargetType::Position as u8;
    al0.target_x = 1.0;
    al0.target_y = 2.0;
    al0.target_z = 3.0;
    al0.target_o = 0.5;
    let mut al1 = row(
        600,
        SmartScriptType::TimedActionList,
        1,
        SmartEventType::Update,
        SmartActionType::SetFaction,
    );
    al1.action_params = [35, 0, 0, 0, 0, 0, 0];
    let mut al2 = row(
        600,
        SmartScriptType::TimedActionList,
        2,
        SmartEventType::Update,
        SmartActionType::SetFaction,
    );
    al2.event_params = [500, 500, 0, 0, 0];
    al2.action_params = [36, 0, 0, 0, 0, 0, 0];
    let store = SmartScriptStore::from_rows(vec![conv, al0, al1, al2]);
    let inv = ObjectGuid::create_player(1, 42);
    let mut orig = SmartScriptRuntime::new(store.get_script(600, SmartScriptType::Creature), 1);
    let ctx = SmartEventContext {
        invoker: Some(inv),
        ..SmartEventContext::default()
    };
    let init = orig.process_events_for(SmartEventType::AiInit, &ctx, Some(&store));
    assert!(matches!(
        init.as_slice(),
        [SmartActionOutput::CreateConversation {
            conversation_id: 1234,
            ..
        }]
    ));
    assert!(orig.start_timed_action_list_from_like_cpp(600, 0, 2, Some(inv), &store));
    // Ticking 1ms fires event 0 (BecomePersonalCloneForPlayer) and truncates BOTH same-tick al1 and future al2.
    let tick = orig.on_update(1, &SmartEventContext::default(), Some(&store));
    assert!(matches!(
        tick.as_slice(),
        [SmartActionOutput::BecomePersonalCloneForPlayer { summon_type: 1, duration_ms: 30_000, entry_or_guid: 600, event_id: 0, invoker: Some(g), .. }] if *g == inv
    ));
    assert!(
        orig.on_update(1_000, &SmartEventContext::default(), Some(&store))
            .is_empty()
    );

    // Clone resumes from event_id + 1 (1) with invoker preserved and does not re-fire event 0.
    let mut clone = SmartScriptRuntime::new(&[], 2);
    assert!(clone.start_timed_action_list_from_like_cpp(600, 1, 30_000, Some(inv), &store));
    let c1 = clone.on_update(1, &SmartEventContext::default(), Some(&store));
    assert!(matches!(
        c1.as_slice(),
        [SmartActionOutput::SetFaction { faction_id: 35, .. }]
    ));
    let c2 = clone.on_update(500, &SmartEventContext::default(), Some(&store));
    assert!(matches!(
        c2.as_slice(),
        [SmartActionOutput::SetFaction { faction_id: 36, .. }]
    ));
}

#[test]
fn p2_135_summon_lifecycle_events_repeat_and_respect_cooldown_timers() {
    let mut dies = row(
        700,
        SmartScriptType::Creature,
        0,
        SmartEventType::SummonedUnitDies,
        SmartActionType::SetFaction,
    );
    dies.event_params = [40_100, 0, 0, 0, 0];
    dies.action_params = [35, 0, 0, 0, 0, 0, 0];

    let mut despawn_cd = row(
        700,
        SmartScriptType::Creature,
        1,
        SmartEventType::SummonDespawned,
        SmartActionType::SetFaction,
    );
    despawn_cd.event_params = [40_100, 5_000, 5_000, 0, 0];
    despawn_cd.action_params = [14, 0, 0, 0, 0, 0, 0];

    let mut summoned_once = row(
        700,
        SmartScriptType::Creature,
        2,
        SmartEventType::SummonedUnit,
        SmartActionType::SetFaction,
    );
    summoned_once.event_flags = smart_event_flags::NOT_REPEATABLE;
    summoned_once.event_params = [40_100, 0, 0, 0, 0];
    summoned_once.action_params = [7, 0, 0, 0, 0, 0, 0];

    let store = SmartScriptStore::from_rows(vec![dies, despawn_cd, summoned_once]);
    let mut rt = SmartScriptRuntime::new(store.get_script(700, SmartScriptType::Creature), 1);
    let ctx = SmartEventContext {
        var0: 40_100,
        ..SmartEventContext::default()
    };

    // Zero-cooldown `SummonedUnitDies` repeats across multiple summons without becoming run_once.
    assert_eq!(
        rt.process_events_for(SmartEventType::SummonedUnitDies, &ctx, Some(&store))
            .len(),
        1
    );
    assert_eq!(
        rt.process_events_for(SmartEventType::SummonedUnitDies, &ctx, Some(&store))
            .len(),
        1
    );

    // Cooldown-gated `SummonDespawned` fires once, suppresses during cooldown, then re-arms after on_update.
    assert_eq!(
        rt.process_events_for(SmartEventType::SummonDespawned, &ctx, Some(&store))
            .len(),
        1
    );
    assert!(
        rt.process_events_for(SmartEventType::SummonDespawned, &ctx, Some(&store))
            .is_empty()
    );
    let _ = rt.on_update(2_500, &SmartEventContext::default(), Some(&store));
    assert!(
        rt.process_events_for(SmartEventType::SummonDespawned, &ctx, Some(&store))
            .is_empty()
    );
    let _ = rt.on_update(2_500, &SmartEventContext::default(), Some(&store));
    assert_eq!(
        rt.process_events_for(SmartEventType::SummonDespawned, &ctx, Some(&store))
            .len(),
        1
    );

    // `NOT_REPEATABLE` still fires exactly once.
    assert_eq!(
        rt.process_events_for(SmartEventType::SummonedUnit, &ctx, Some(&store))
            .len(),
        1
    );
    assert!(
        rt.process_events_for(SmartEventType::SummonedUnit, &ctx, Some(&store))
            .is_empty()
    );
}

#[test]
fn on_game_event_matches_start_end_and_event_id_like_cpp() {
    let mut on_start = row(
        801,
        SmartScriptType::Creature,
        0,
        SmartEventType::GameEventStart,
        SmartActionType::SetFaction,
    );
    on_start.event_params = [42, 0, 0, 0, 0];
    on_start.action_params = [35, 0, 0, 0, 0, 0, 0];

    let mut on_end = row(
        801,
        SmartScriptType::Creature,
        1,
        SmartEventType::GameEventEnd,
        SmartActionType::SetFaction,
    );
    on_end.event_params = [42, 0, 0, 0, 0];
    on_end.action_params = [14, 0, 0, 0, 0, 0, 0];

    let store = SmartScriptStore::from_rows(vec![on_start, on_end]);
    let mut rt = SmartScriptRuntime::new(store.get_script(801, SmartScriptType::Creature), 7);
    let ctx = SmartEventContext::default();

    // Wrong event id does not fire.
    assert!(
        rt.on_game_event_like_cpp(true, 99, &ctx, Some(&store))
            .is_empty()
    );
    assert!(
        rt.on_game_event_like_cpp(false, 99, &ctx, Some(&store))
            .is_empty()
    );

    // Matching start/end fire their exact actions.
    let start_actions = rt.on_game_event_like_cpp(true, 42, &ctx, Some(&store));
    assert_eq!(start_actions.len(), 1);
    assert!(matches!(
        start_actions[0],
        SmartActionOutput::SetFaction { faction_id: 35, .. }
    ));

    let end_actions = rt.on_game_event_like_cpp(false, 42, &ctx, Some(&store));
    assert_eq!(end_actions.len(), 1);
    assert!(matches!(
        end_actions[0],
        SmartActionOutput::SetFaction { faction_id: 14, .. }
    ));
}

#[test]
fn on_spell_click_respects_handled_gate_repeatability_not_repeatable_and_phase() {
    let mut repeatable_click = row(
        802,
        SmartScriptType::Creature,
        0,
        SmartEventType::OnSpellClick,
        SmartActionType::InvokerCast,
    );
    repeatable_click.action_params[0] = 61_200;
    repeatable_click.target_type = SmartTargetType::Self_ as u8;

    let mut once_click = row(
        802,
        SmartScriptType::Creature,
        1,
        SmartEventType::OnSpellClick,
        SmartActionType::Talk,
    );
    once_click.event_flags = smart_event_flags::NOT_REPEATABLE;
    once_click.action_params[0] = 2;

    let mut phase1_click = row(
        802,
        SmartScriptType::Creature,
        2,
        SmartEventType::OnSpellClick,
        SmartActionType::SetFaction,
    );
    phase1_click.event_phase_mask = 1; // phase 1 only
    phase1_click.action_params[0] = 35;

    let store = SmartScriptStore::from_rows(vec![repeatable_click, once_click, phase1_click]);
    let mut rt = SmartScriptRuntime::new(store.get_script(802, SmartScriptType::Creature), 11);
    let clicker = ObjectGuid::create_player(1, 505);
    let ctx = SmartEventContext::default();

    // Unhandled spellclick (`spellClickHandled == false`) never fires SMART_EVENT_ON_SPELLCLICK.
    assert!(
        rt.on_spell_click_like_cpp(clicker, false, &ctx, Some(&store))
            .is_empty()
    );

    // First handled click in phase 0 fires repeatable InvokerCast + NOT_REPEATABLE Talk,
    // attaching clicker as invoker, while phase-1 event stays suppressed.
    let first = rt.on_spell_click_like_cpp(clicker, true, &ctx, Some(&store));
    assert_eq!(first.len(), 2);
    assert!(matches!(
        first[0],
        SmartActionOutput::Cast {
            spell_id: 61_200,
            invoker_cast: true,
            ref target,
            ..
        } if target.invoker == Some(clicker)
    ));
    assert!(matches!(
        first[1],
        SmartActionOutput::Talk {
            group_id: 2,
            ref target,
            ..
        } if target.invoker == Some(clicker)
    ));

    // Second handled click repeats event 0 (timer_ms == 0, no NOT_REPEATABLE)
    // while event 1 (NOT_REPEATABLE) does NOT repeat.
    let second = rt.on_spell_click_like_cpp(clicker, true, &ctx, Some(&store));
    assert_eq!(second.len(), 1);
    assert!(matches!(
        second[0],
        SmartActionOutput::Cast {
            spell_id: 61_200,
            invoker_cast: true,
            ..
        }
    ));
}

#[test]
fn accepted_quest_and_reward_quest_filter_cooldown_and_repeat_like_cpp() {
    // Event 0: SMART_EVENT_ACCEPTED_QUEST for quest 1001, cooldown 5000..5000 -> Talk(1).
    let mut ev_accept_specific = row(
        901,
        SmartScriptType::Creature,
        0,
        SmartEventType::AcceptedQuest,
        SmartActionType::Talk,
    );
    ev_accept_specific.event_params[0] = 1001;
    ev_accept_specific.event_params[1] = 5_000;
    ev_accept_specific.event_params[2] = 5_000;
    ev_accept_specific.action_params[0] = 1;
    // Event 1: SMART_EVENT_ACCEPTED_QUEST wildcard (0 = any), no cooldown -> SetData(1, 7).
    let mut ev_accept_any = row(
        901,
        SmartScriptType::Creature,
        1,
        SmartEventType::AcceptedQuest,
        SmartActionType::SetData,
    );
    ev_accept_any.event_params[0] = 0;
    ev_accept_any.action_params[0] = 1;
    ev_accept_any.action_params[1] = 7;
    // Event 2: SMART_EVENT_REWARD_QUEST for quest 1001, NOT_REPEATABLE -> Talk(2).
    let mut ev_reward_once = row(
        901,
        SmartScriptType::Creature,
        2,
        SmartEventType::RewardQuest,
        SmartActionType::Talk,
    );
    ev_reward_once.event_params[0] = 1001;
    ev_reward_once.event_flags = smart_event_flags::NOT_REPEATABLE;
    ev_reward_once.action_params[0] = 2;
    // Event 3: SMART_EVENT_REWARD_QUEST for quest 1001, repeatable (cooldown 0) -> SetData(2, 9).
    let mut ev_reward_repeat = row(
        901,
        SmartScriptType::Creature,
        3,
        SmartEventType::RewardQuest,
        SmartActionType::SetData,
    );
    ev_reward_repeat.event_params[0] = 1001;
    ev_reward_repeat.action_params[0] = 2;
    ev_reward_repeat.action_params[1] = 9;

    let store = SmartScriptStore::from_rows(vec![
        ev_accept_specific,
        ev_accept_any,
        ev_reward_once,
        ev_reward_repeat,
    ]);

    let mut rt = SmartScriptRuntime::new(store.get_script(901, SmartScriptType::Creature), 13);
    let player = ObjectGuid::create_player(1, 901);
    let ctx = SmartEventContext::default();

    // Unmatched quest 2002 only triggers the wildcard event (event 1).
    let unmatched = rt.on_accepted_quest_like_cpp(player, 2002, &ctx, Some(&store));
    assert_eq!(unmatched.len(), 1);
    assert!(matches!(
        unmatched[0],
        SmartActionOutput::SetData {
            field: 1,
            data: 7,
            ..
        }
    ));

    // Matched quest 1001 triggers both event 0 (now on 5000ms cooldown) and wildcard event 1.
    let first = rt.on_accepted_quest_like_cpp(player, 1001, &ctx, Some(&store));
    assert_eq!(first.len(), 2);
    assert!(matches!(
        first[0],
        SmartActionOutput::Talk { group_id: 1, .. }
    ));
    assert!(matches!(
        first[1],
        SmartActionOutput::SetData {
            field: 1,
            data: 7,
            ..
        }
    ));

    // Immediately re-firing quest 1001: event 0 is suppressed by 5000ms cooldown; event 1 repeats.
    let during_cd = rt.on_accepted_quest_like_cpp(player, 1001, &ctx, Some(&store));
    assert_eq!(during_cd.len(), 1);
    assert!(matches!(
        during_cd[0],
        SmartActionOutput::SetData {
            field: 1,
            data: 7,
            ..
        }
    ));

    // Advance 5000ms via on_update -> event 0 cooldown expires and fires again!
    let _ = rt.on_update(5_000, &ctx, Some(&store));
    let after_cd = rt.on_accepted_quest_like_cpp(player, 1001, &ctx, Some(&store));
    assert_eq!(after_cd.len(), 2);
    assert!(matches!(
        after_cd[0],
        SmartActionOutput::Talk { group_id: 1, .. }
    ));

    // RewardQuest on unmatched quest 2002 triggers nothing.
    assert!(
        rt.on_reward_quest_like_cpp(player, 2002, 0, &ctx, Some(&store))
            .is_empty()
    );

    // RewardQuest on 1001 triggers both NOT_REPEATABLE Talk(2) and repeatable SetData(2, 9).
    let rew1 = rt.on_reward_quest_like_cpp(player, 1001, 55, &ctx, Some(&store));
    assert_eq!(rew1.len(), 2);
    assert!(matches!(
        rew1[0],
        SmartActionOutput::Talk { group_id: 2, .. }
    ));
    assert!(matches!(
        rew1[1],
        SmartActionOutput::SetData {
            field: 2,
            data: 9,
            ..
        }
    ));

    // Second RewardQuest on 1001 repeats only SetData(2, 9); Talk(2) stays run_once.
    let rew2 = rt.on_reward_quest_like_cpp(player, 1001, 55, &ctx, Some(&store));
    assert_eq!(rew2.len(), 1);
    assert!(matches!(
        rew2[0],
        SmartActionOutput::SetData {
            field: 2,
            data: 9,
            ..
        }
    ));
}

#[test]
fn p2_181_gossip_hello_select_and_receive_emote_filters_and_cooldowns_like_cpp() {
    // Event 0: GossipHello filter 0 (any: hello + report_use) -> Talk(1).
    let mut ev_any = row(
        902,
        SmartScriptType::GameObject,
        0,
        SmartEventType::GossipHello,
        SmartActionType::Talk,
    );
    ev_any.event_params[0] = 0;
    ev_any.action_params[0] = 1;
    // Event 1: GossipHello filter 1 (OnGossipHello only) -> Talk(2).
    let mut ev_hello_only = row(
        902,
        SmartScriptType::GameObject,
        1,
        SmartEventType::GossipHello,
        SmartActionType::Talk,
    );
    ev_hello_only.event_params[0] = 1;
    ev_hello_only.action_params[0] = 2;
    // Event 2: GossipHello filter 2 (OnReportUse only) -> Talk(3).
    let mut ev_report_only = row(
        902,
        SmartScriptType::GameObject,
        2,
        SmartEventType::GossipHello,
        SmartActionType::Talk,
    );
    ev_report_only.event_params[0] = 2;
    ev_report_only.action_params[0] = 3;
    // Event 3: GossipSelect (menu 500, option 2) -> CloseGossip (repeatable).
    let mut ev_select = row(
        902,
        SmartScriptType::GameObject,
        3,
        SmartEventType::GossipSelect,
        SmartActionType::CloseGossip,
    );
    ev_select.event_params[0] = 500;
    ev_select.event_params[1] = 2;
    // Event 4: ReceiveEmote (emote 78 /salute, cooldown 3000..3000ms) -> Talk(4).
    let mut ev_emote = row(
        903,
        SmartScriptType::Creature,
        0,
        SmartEventType::ReceiveEmote,
        SmartActionType::Talk,
    );
    ev_emote.event_params[0] = 78;
    ev_emote.event_params[1] = 3_000;
    ev_emote.event_params[2] = 3_000;
    ev_emote.action_params[0] = 4;

    let store = SmartScriptStore::from_rows(vec![
        ev_any,
        ev_hello_only,
        ev_report_only,
        ev_select,
        ev_emote,
    ]);
    let player = ObjectGuid::create_player(1, 902);
    let ctx = SmartEventContext::default();

    let mut go_rt = SmartScriptRuntime::new(store.get_script(902, SmartScriptType::GameObject), 17);
    // OnGossipHello (report_use = false): fires filter 0 and filter 1, skips filter 2.
    let hello = go_rt.on_gossip_hello_like_cpp(player, false, &ctx, Some(&store));
    assert_eq!(hello.len(), 2);
    assert!(matches!(
        hello[0],
        SmartActionOutput::Talk { group_id: 1, .. }
    ));
    assert!(matches!(
        hello[1],
        SmartActionOutput::Talk { group_id: 2, .. }
    ));
    // Repeats on second OnGossipHello because GossipHello has no cooldown / NOT_REPEATABLE.
    let hello2 = go_rt.on_gossip_hello_like_cpp(player, false, &ctx, Some(&store));
    assert_eq!(hello2.len(), 2);

    // OnReportUse (report_use = true): fires filter 0 and filter 2, skips filter 1.
    let report = go_rt.on_gossip_hello_like_cpp(player, true, &ctx, Some(&store));
    assert_eq!(report.len(), 2);
    assert!(matches!(
        report[0],
        SmartActionOutput::Talk { group_id: 1, .. }
    ));
    assert!(matches!(
        report[1],
        SmartActionOutput::Talk { group_id: 3, .. }
    ));

    // GossipSelect requires exact (menu_id, option_id) and repeats without NOT_REPEATABLE.
    assert!(
        go_rt
            .on_gossip_select_like_cpp(player, 500, 1, &ctx, Some(&store))
            .is_empty()
    );
    assert!(
        go_rt
            .on_gossip_select_like_cpp(player, 501, 2, &ctx, Some(&store))
            .is_empty()
    );
    assert_eq!(
        go_rt
            .on_gossip_select_like_cpp(player, 500, 2, &ctx, Some(&store))
            .len(),
        1
    );
    assert_eq!(
        go_rt
            .on_gossip_select_like_cpp(player, 500, 2, &ctx, Some(&store))
            .len(),
        1
    );

    // ReceiveEmote requires exact emote match and respects cooldown countdown via on_update.
    let mut c_rt = SmartScriptRuntime::new(store.get_script(903, SmartScriptType::Creature), 19);
    assert!(
        c_rt.on_receive_emote_like_cpp(player, 101, &ctx, Some(&store))
            .is_empty()
    );
    let em1 = c_rt.on_receive_emote_like_cpp(player, 78, &ctx, Some(&store));
    assert_eq!(em1.len(), 1);
    assert!(matches!(
        em1[0],
        SmartActionOutput::Talk { group_id: 4, .. }
    ));
    // Immediate repeat suppressed by 3000ms cooldown.
    assert!(
        c_rt.on_receive_emote_like_cpp(player, 78, &ctx, Some(&store))
            .is_empty()
    );
    let _ = c_rt.on_update(2_999, &ctx, Some(&store));
    assert!(
        c_rt.on_receive_emote_like_cpp(player, 78, &ctx, Some(&store))
            .is_empty()
    );
    let _ = c_rt.on_update(1, &ctx, Some(&store));
    let em2 = c_rt.on_receive_emote_like_cpp(player, 78, &ctx, Some(&store));
    assert_eq!(em2.len(), 1);
}

#[test]
fn p2_182_combat_callbacks_filters_cooldowns_and_while_charmed_like_cpp() {
    // Event 0: SpellHit(spell=0, schoolMask=0x04 Fire, cd 4000..4000ms) -> Talk(1)
    let mut ev_spell_hit = row(
        904,
        SmartScriptType::Creature,
        0,
        SmartEventType::SpellHit,
        SmartActionType::Talk,
    );
    ev_spell_hit.event_params = [0, 0x04, 4_000, 4_000, 0];
    ev_spell_hit.action_params[0] = 1;

    // Event 1: SpellHitTarget(spell=133, schoolMask=0, cd 0..0) -> SetData(1, 2), WHILE_CHARMED
    let mut ev_hit_target = row(
        904,
        SmartScriptType::Creature,
        1,
        SmartEventType::SpellHitTarget,
        SmartActionType::SetData,
    );
    ev_hit_target.event_params = [133, 0, 0, 0, 0];
    ev_hit_target.event_flags = smart_event_flags::WHILE_CHARMED;
    ev_hit_target.action_params[0] = 1;
    ev_hit_target.action_params[1] = 2;

    // Event 2: ReceiveHeal(min=100, max=500, cd 2000..2000ms) -> Talk(2)
    let mut ev_heal = row(
        904,
        SmartScriptType::Creature,
        2,
        SmartEventType::ReceiveHeal,
        SmartActionType::Talk,
    );
    ev_heal.event_params = [100, 500, 2_000, 2_000, 0];
    ev_heal.action_params[0] = 2;

    // Event 3: Kill(cd 1000..1000ms, playerOnly=1, creature=0) -> Talk(3)
    let mut ev_kill_player = row(
        904,
        SmartScriptType::Creature,
        3,
        SmartEventType::Kill,
        SmartActionType::Talk,
    );
    ev_kill_player.event_params = [1_000, 1_000, 1, 0, 0];
    ev_kill_player.action_params[0] = 3;

    // Event 4: Kill(cd 0..0, playerOnly=0, creature=5555) -> Talk(4)
    let mut ev_kill_creature = row(
        904,
        SmartScriptType::Creature,
        4,
        SmartEventType::Kill,
        SmartActionType::Talk,
    );
    ev_kill_creature.event_params = [0, 0, 0, 5555, 0];
    ev_kill_creature.action_params[0] = 4;

    let store = SmartScriptStore::from_rows(vec![
        ev_spell_hit,
        ev_hit_target,
        ev_heal,
        ev_kill_player,
        ev_kill_creature,
    ]);
    let mut rt = SmartScriptRuntime::new(store.get_script(904, SmartScriptType::Creature), 23);
    let player = ObjectGuid::create_player(1, 904);
    let creature_victim = ObjectGuid::new(0x2000, 5555);
    let ctx = SmartEventContext::default();

    // 1. SpellHit school filter + cooldown + repeat
    assert!(
        rt.on_spell_hit_like_cpp(Some(player), 133, 0x10, &ctx, Some(&store))
            .is_empty()
    );
    let hit1 = rt.on_spell_hit_like_cpp(Some(player), 133, 0x04, &ctx, Some(&store));
    assert_eq!(hit1.len(), 1);
    assert!(matches!(
        hit1[0],
        SmartActionOutput::Talk { group_id: 1, .. }
    ));
    assert!(
        rt.on_spell_hit_like_cpp(Some(player), 133, 0x04, &ctx, Some(&store))
            .is_empty()
    );
    let _ = rt.on_update(4_000, &ctx, Some(&store));
    assert_eq!(
        rt.on_spell_hit_like_cpp(Some(player), 133, 0x04, &ctx, Some(&store))
            .len(),
        1
    );

    // 2. Charmed creature blocks normal SpellHit but permits WHILE_CHARMED SpellHitTarget
    let charmed_ctx = SmartEventContext {
        is_charmed: true,
        ..SmartEventContext::default()
    };
    let _ = rt.on_update(4_000, &ctx, Some(&store));
    assert!(
        rt.on_spell_hit_like_cpp(Some(player), 133, 0x04, &charmed_ctx, Some(&store))
            .is_empty()
    );
    assert!(
        rt.on_spell_hit_target_like_cpp(player, 999, 0x04, &charmed_ctx, Some(&store))
            .is_empty()
    );
    let target1 = rt.on_spell_hit_target_like_cpp(player, 133, 0x04, &charmed_ctx, Some(&store));
    assert_eq!(target1.len(), 1);
    assert!(matches!(
        target1[0],
        SmartActionOutput::SetData {
            field: 1,
            data: 2,
            ..
        }
    ));
    // Repeats immediately because cd == 0.
    assert_eq!(
        rt.on_spell_hit_target_like_cpp(player, 133, 0x04, &charmed_ctx, Some(&store))
            .len(),
        1
    );

    // 3. ReceiveHeal strict [100, 500] bounds + 2000ms cooldown
    assert!(
        rt.on_receive_heal_like_cpp(Some(player), 99, &ctx, Some(&store))
            .is_empty()
    );
    assert!(
        rt.on_receive_heal_like_cpp(Some(player), 501, &ctx, Some(&store))
            .is_empty()
    );
    let heal1 = rt.on_receive_heal_like_cpp(Some(player), 250, &ctx, Some(&store));
    assert_eq!(heal1.len(), 1);
    assert!(matches!(
        heal1[0],
        SmartActionOutput::Talk { group_id: 2, .. }
    ));
    assert!(
        rt.on_receive_heal_like_cpp(Some(player), 250, &ctx, Some(&store))
            .is_empty()
    );
    let _ = rt.on_update(2_000, &ctx, Some(&store));
    assert_eq!(
        rt.on_receive_heal_like_cpp(Some(player), 500, &ctx, Some(&store))
            .len(),
        1
    );

    // 4. Kill playerOnly + creature entry + cooldown
    // Creature victim 5555 fires ev_kill_creature (Talk 4), skips ev_kill_player (playerOnly=1)
    let k_c = rt.on_kill_like_cpp(creature_victim, false, 5555, &ctx, Some(&store));
    assert_eq!(k_c.len(), 1);
    assert!(matches!(
        k_c[0],
        SmartActionOutput::Talk { group_id: 4, .. }
    ));
    // Wrong creature entry 9999 fires neither
    assert!(
        rt.on_kill_like_cpp(creature_victim, false, 9999, &ctx, Some(&store))
            .is_empty()
    );
    // Player victim fires ev_kill_player (Talk 3), skips ev_kill_creature (entry=5555 != 0)
    let k_p1 = rt.on_kill_like_cpp(player, true, 0, &ctx, Some(&store));
    assert_eq!(k_p1.len(), 1);
    assert!(matches!(
        k_p1[0],
        SmartActionOutput::Talk { group_id: 3, .. }
    ));
    // Immediate second player kill suppressed by 1000ms cooldown; fires after on_update(1000)
    assert!(
        rt.on_kill_like_cpp(player, true, 0, &ctx, Some(&store))
            .is_empty()
    );
    let _ = rt.on_update(1_000, &ctx, Some(&store));
    assert_eq!(
        rt.on_kill_like_cpp(player, true, 0, &ctx, Some(&store))
            .len(),
        1
    );
}
