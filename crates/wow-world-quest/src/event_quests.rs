// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Active `game_event_{creature,gameobject}_quest` starter relation overlays
//! (`GameEventMgr::UpdateEventQuests`, `GameEventMgr.cpp:1446-1495`).

use wow_data::quest::{QuestStore, QuestTemplate};
use wow_world_core::game_event_runtime_bridge::global_game_event_control_port_like_cpp;

pub(crate) fn creature_starter_quests_with_active_events_like_cpp<'a>(
    store: &'a QuestStore,
    creature_entry: u32,
) -> Vec<&'a QuestTemplate> {
    merge_active_event_starters_like_cpp(
        store,
        store.quests_for_starter(creature_entry),
        false,
        creature_entry,
    )
}

pub(crate) fn gameobject_starter_quests_with_active_events_like_cpp<'a>(
    store: &'a QuestStore,
    go_entry: u32,
) -> Vec<&'a QuestTemplate> {
    merge_active_event_starters_like_cpp(
        store,
        store.quests_for_gameobject_starter(go_entry),
        true,
        go_entry,
    )
}

pub(crate) fn creature_has_starter_relation_with_active_events_like_cpp(
    store: &QuestStore,
    creature_entry: u32,
    quest_id: u32,
) -> bool {
    store.creature_has_starter_relation_like_cpp(creature_entry, quest_id)
        || global_game_event_control_port_like_cpp().is_some_and(|port| {
            port.active_quest_ids_for_giver_like_cpp(false, creature_entry)
                .contains(&quest_id)
        })
}

pub(crate) fn gameobject_has_starter_relation_with_active_events_like_cpp(
    store: &QuestStore,
    go_entry: u32,
    quest_id: u32,
) -> bool {
    store.gameobject_has_starter_relation_like_cpp(go_entry, quest_id)
        || global_game_event_control_port_like_cpp().is_some_and(|port| {
            port.active_quest_ids_for_giver_like_cpp(true, go_entry)
                .contains(&quest_id)
        })
}

fn merge_active_event_starters_like_cpp<'a>(
    store: &'a QuestStore,
    mut quests: Vec<&'a QuestTemplate>,
    is_gameobject: bool,
    giver_entry: u32,
) -> Vec<&'a QuestTemplate> {
    let Some(port) = global_game_event_control_port_like_cpp() else {
        return quests;
    };
    for quest_id in port.active_quest_ids_for_giver_like_cpp(is_gameobject, giver_entry) {
        if quests.iter().any(|q| q.id == quest_id) {
            continue;
        }
        if let Some(quest) = store.get(quest_id) {
            quests.push(quest);
        }
    }
    quests
}
