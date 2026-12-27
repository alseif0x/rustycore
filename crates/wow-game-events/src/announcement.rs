// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Game event announcement formatting and condition world-state update projection
//! (`GameEventMgr::AnnounceEvent`, `GameEventMgr::SendWorldStateUpdate`, `Language.h:36`,
//! `GameEventMgr.cpp:1089, 1606-1616`, Wave P2.225 / `#48`).

use crate::{
    GameEventDataStoreLikeCpp, GameEventMgrLikeCpp, GameEventWorldStateUpdateOutcomeLikeCpp,
};

/// C++ `LANG_EVENTMESSAGE` (`Language.h:36`).
pub const LANG_EVENTMESSAGE_LIKE_CPP: u32 = 4;

/// C++ default `enUS` `trinity_string` entry 4 (`LANG_EVENTMESSAGE`).
pub const DEFAULT_EVENT_MESSAGE_TEMPLATE_LIKE_CPP: &str = "|cffff0000[Event Message]: %s|r";

/// Format a C++ `WorldWorldTextBuilder` + `ChatHandler::LineFromMessage` event announcement
/// from a localized `trinity_string` template (`LANG_EVENTMESSAGE = 4`).
///
/// Replaces `%s` (or `{}` if present) with `description` and splits on `\n`, skipping empty
/// newline runs identically to C++ `strtok("\n")`.
#[must_use]
pub fn format_game_event_announcement_lines_like_cpp(
    template: Option<&str>,
    description: &str,
) -> Vec<String> {
    let raw_template = template
        .filter(|t| !t.is_empty() && *t != "<error>")
        .unwrap_or(DEFAULT_EVENT_MESSAGE_TEMPLATE_LIKE_CPP);
    let formatted = if raw_template.contains("%s") {
        raw_template.replacen("%s", description, 1)
    } else if raw_template.contains("{}") {
        raw_template.replacen("{}", description, 1)
    } else {
        format!("{raw_template} {description}")
    };
    formatted
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// Project C++ `GameEventMgr::SendWorldStateUpdate(Player*, uint16 event_id)`
/// (`GameEventMgr.cpp:1606-1616`) condition world-state pairs `(variable_id, value)` for one event.
#[must_use]
pub fn build_game_event_condition_world_state_updates_like_cpp(
    events: &GameEventDataStoreLikeCpp,
    event_id: u16,
) -> Vec<(i32, i32)> {
    match events.send_world_state_update_evidence_like_cpp(event_id) {
        GameEventWorldStateUpdateOutcomeLikeCpp::Updates { updates, .. } => updates
            .into_iter()
            .map(|u| (u.variable_id as i32, u.value as i32))
            .collect(),
        GameEventWorldStateUpdateOutcomeLikeCpp::MissingEvent { .. } => Vec::new(),
    }
}

/// Collect condition world-state pairs `(variable_id, value)` across all currently active game
/// events so login `InitWorldStates` / `SendWorldStateUpdate` hydrates live world-event progress.
#[must_use]
pub fn collect_active_game_event_world_states_like_cpp(
    mgr: &GameEventMgrLikeCpp,
) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    for event_id in mgr
        .game_event_active_set_like_cpp()
        .active_event_ids_like_cpp()
    {
        out.extend(build_game_event_condition_world_state_updates_like_cpp(
            mgr.game_events_like_cpp(),
            event_id,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::{GameEventConditionLikeCpp, GameEventDataLikeCpp, GameEventStateLikeCpp};

    #[test]
    fn localized_event_message_replaces_placeholder_and_splits_like_cpp() {
        assert_eq!(
            format_game_event_announcement_lines_like_cpp(None, "Darkmoon Faire"),
            vec!["|cffff0000[Event Message]: Darkmoon Faire|r".to_string()]
        );
        assert_eq!(
            format_game_event_announcement_lines_like_cpp(
                Some("|cffff0000[Mensaje de evento]: %s|r"),
                "Feria de la Luna Negra"
            ),
            vec!["|cffff0000[Mensaje de evento]: Feria de la Luna Negra|r".to_string()]
        );
        assert_eq!(
            format_game_event_announcement_lines_like_cpp(Some("<error>"), "A\n\nB"),
            vec![
                "|cffff0000[Event Message]: A".to_string(),
                "B|r".to_string(),
            ]
        );
    }

    #[test]
    fn active_game_event_condition_world_states_project_done_and_max_like_cpp() {
        let mut conditions = BTreeMap::new();
        conditions.insert(
            1,
            GameEventConditionLikeCpp {
                req_num: 100.0,
                done: 42.0,
                max_world_state: 2110,
                done_world_state: 2111,
            },
        );
        let store = GameEventDataStoreLikeCpp::from_game_event_max_entry_like_cpp(Some(2))
            .with_event_like_cpp(GameEventDataLikeCpp {
                event_id: 2,
                state_raw: GameEventStateLikeCpp::WorldConditions as u8,
                conditions,
                ..GameEventDataLikeCpp::default()
            });
        let mut mgr = GameEventMgrLikeCpp::default();
        mgr.set_game_events_like_cpp(store);
        let _ = mgr.start_game_event_like_cpp(2, true, 1_000, false);

        let updates = collect_active_game_event_world_states_like_cpp(&mgr);
        assert_eq!(updates, vec![(2111, 42), (2110, 100)]);
    }
}
