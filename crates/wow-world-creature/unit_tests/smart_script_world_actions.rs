// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;
use wow_ai::SmartTargetType;
use wow_data::{SpellEffectInfo, SpellInfo};
use wow_entities::{Player, PlayerQuestStatusRecord};

fn make_creature(guid: ObjectGuid, entry: u32, pos: Position) -> Creature {
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().object_mut().set_entry(entry);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut().world_mut().relocate(pos);
    c.unit_mut().set_max_health(1000);
    c.unit_mut().set_health(1000);
    c.set_faction(14);
    c
}

#[test]
fn summon_creature_kill_unit_and_pending_cast_execute_on_canonical_map() {
    let mut mgr = MapManager::new(300_000, 10);
    let map = mgr.create_world_map(0, 0);
    let summoner_guid = ObjectGuid::create_creature_like_cpp(0, 0, 1001, 1);
    let victim_guid = ObjectGuid::create_creature_like_cpp(0, 0, 1002, 2);
    let player_guid = ObjectGuid::create_player(0, 77);

    let summoner = make_creature(summoner_guid, 1001, Position::new(10.0, 20.0, 0.0, 0.0));
    let victim = make_creature(victim_guid, 1002, Position::new(15.0, 20.0, 0.0, 0.0));
    map.map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(summoner).unwrap())
        .unwrap();
    map.map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(victim).unwrap())
        .unwrap();

    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();

    // 1. SummonCreature spawns a new creature at target position and attacks invoker.
    let summon_action = SmartActionOutput::SummonCreature {
        entry: 2005,
        summon_type: 1,
        duration_ms: 15_000,
        attack_invoker: true,
        flags: 0,
        target: SmartTargetSpec {
            target_type: SmartTargetType::Position,
            params: [0; 4],
            position: Position::new(12.0, 22.0, 0.0, 1.0),
            invoker: Some(player_guid),
            stored: Vec::new(),
        },
    };
    assert!(
        execute_world_smart_action_like_cpp(
            &mut mgr,
            &mut state,
            0,
            0,
            summoner_guid,
            summon_action,
            &catalogs,
            &[],
            None,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert_eq!(summary.state_mutations, 1);

    // 2. Non-self KillUnit kills the targeted creature on the map.
    let kill_action = SmartActionOutput::KillUnit {
        target: SmartTargetSpec {
            target_type: SmartTargetType::Stored,
            params: [0; 4],
            position: Position::default(),
            invoker: None,
            stored: vec![victim_guid],
        },
    };
    assert!(
        execute_world_smart_action_like_cpp(
            &mut mgr,
            &mut state,
            0,
            0,
            summoner_guid,
            kill_action,
            &catalogs,
            &[],
            None,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert!(!mgr.find_map(0, 0).unwrap().map().get_typed_creature(victim_guid).unwrap().is_alive());

    // 3. Pending cast applies direct heal onto self when injured.
    let _ = mgr
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(summoner_guid, |c| {
            c.unit_mut().set_health(400);
        });
    let mut spell_store = SpellStore::new();
    let heal_spell = SpellInfo {
        spell_id: 2061,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: spell_effect_types::SPELL_EFFECT_HEAL,
        effect_base_points: 250,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: spell_effect_types::SPELL_EFFECT_HEAL,
            effect_base_points: 250,
            ..Default::default()
        }],
    };
    spell_store.insert(2061, heal_spell);
    let casts = execute_smart_pending_casts_like_cpp(
        &mut mgr,
        &[SmartScriptPendingCastLikeCpp {
            map_id: 0,
            instance_id: 0,
            caster_guid: summoner_guid,
            spell_id: 2061,
            cast_flags: 0,
            self_cast: true,
            invoker_cast: false,
            invoker_guid: None,
        }],
        Some(&spell_store),
    );
    assert_eq!(casts.len(), 1);
    assert_eq!(casts[0].heal_applied, 250);
    assert_eq!(
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(summoner_guid)
            .unwrap()
            .current_health(),
        650
    );
}

#[test]
fn quest_event_happens_and_fail_quest_mutate_canonical_player() {
    let mut mgr = MapManager::new(300_000, 10);
    let _ = mgr.create_world_map(0, 0);
    let player_guid = ObjectGuid::create_player(0, 88);
    let npc_guid = ObjectGuid::create_creature_like_cpp(0, 0, 1001, 5);

    let mut player = Player::new(None, false);
    player.unit_mut().world_mut().object_mut().create(player_guid);
    player.gameplay_state_mut().quests.insert_status_like_cpp(
        501,
        PlayerQuestStatusRecord {
            quest_id: 501,
            status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            explored: false,
            accept_time_secs: 0,
            end_time_secs: 0,
            objective_counts: Vec::new(),
            slot: 0,
        },
    );
    player.gameplay_state_mut().quests.insert_status_like_cpp(
        502,
        PlayerQuestStatusRecord {
            quest_id: 502,
            status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            explored: false,
            accept_time_secs: 0,
            end_time_secs: 0,
            objective_counts: vec![0],
            slot: 1,
        },
    );
    let handle = mgr
        .install_detached_player_like_cpp(Box::new(player))
        .unwrap();
    mgr.attach_player_like_cpp(
        handle,
        wow_map::MapKey {
            map_id: 0,
            instance_id: 0,
        },
        Position::new(10.0, 20.0, 0.0, 0.0),
    )
    .unwrap();

    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let target = SmartTargetSpec {
        target_type: SmartTargetType::ActionInvoker,
        params: [0; 4],
        position: Position::default(),
        invoker: Some(player_guid),
        stored: Vec::new(),
    };

    // Complete quest 501 via CallAreaExploredOrEventHappens.
    assert!(
        execute_world_smart_action_like_cpp(
            &mut mgr,
            &mut state,
            0,
            0,
            npc_guid,
            SmartActionOutput::CallAreaExploredOrEventHappens {
                quest_id: 501,
                group: false,
                target: target.clone(),
            },
            &catalogs,
            &[],
            None,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    // Fail quest 502 via FailQuest.
    assert!(
        execute_world_smart_action_like_cpp(
            &mut mgr,
            &mut state,
            0,
            0,
            npc_guid,
            SmartActionOutput::FailQuest {
                quest_id: 502,
                target,
            },
            &catalogs,
            &[],
            None,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );

    let p = mgr.find_map(0, 0).unwrap().map().get_typed_player(player_guid).unwrap();
    let q501 = p.gameplay_state().quests.status_like_cpp(501).unwrap();
    assert_eq!(q501.status, QUEST_STATUS_COMPLETE_LIKE_CPP);
    assert!(q501.explored);
    let q502 = p.gameplay_state().quests.status_like_cpp(502).unwrap();
    assert_eq!(q502.status, QUEST_STATUS_FAILED_LIKE_CPP);
}
