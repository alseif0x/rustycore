// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Creature text catalog and SmartAI `SMART_ACTION_TALK` bindings (#27).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Texts/CreatureTextMgr.h:33-126` (`CreatureTextRange`, `SoundKitPlayType`,
//!   `CreatureTextEntry`, `CreatureTextLocale`)
//! - `Texts/CreatureTextMgr.cpp:43-270, 385-445` (`LoadCreatureTexts`,
//!   `LoadCreatureTextLocales`, `SendChat` selection/sound/localization,
//!   `GetRangeForChatType`, `TextExist`, `GetLocalizedChatString`)
//! - `AI/SmartScripts/SmartScriptMgr.h:107-166, 461` (`SMART_EVENT_AGGRO=4`,
//!   `SMART_EVENT_DEATH=6`, `SMART_EVENT_EVADE=7`, `SMART_EVENT_RESPAWN=11`,
//!   `SMART_EVENT_JUST_SUMMONED=54`, `SMART_EVENT_JUST_CREATED=63`,
//!   `SMART_ACTION_TALK=1`)

use std::collections::HashMap;

use wow_constants::ChatMsg;

use crate::{BroadcastTextStore, EmotesStore};

pub const DEFAULT_LISTEN_RANGE_SAY_LIKE_CPP: f32 = 25.0;
pub const DEFAULT_LISTEN_RANGE_YELL_LIKE_CPP: f32 = 300.0;
pub const DEFAULT_LISTEN_RANGE_TEXTEMOTE_LIKE_CPP: f32 = 25.0;

pub const SMART_SCRIPT_TYPE_CREATURE_LIKE_CPP: u8 = 0;
pub const SMART_EVENT_AGGRO_LIKE_CPP: u8 = 4;
pub const SMART_EVENT_DEATH_LIKE_CPP: u8 = 6;
pub const SMART_EVENT_EVADE_LIKE_CPP: u8 = 7;
pub const SMART_EVENT_RESPAWN_LIKE_CPP: u8 = 11;
pub const SMART_EVENT_JUST_SUMMONED_LIKE_CPP: u8 = 54;
pub const SMART_EVENT_JUST_CREATED_LIKE_CPP: u8 = 63;
pub const SMART_ACTION_TALK_LIKE_CPP: u8 = 1;

/// C++ `CreatureTextRange` (`CreatureTextMgr.h:33-41`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum CreatureTextRangeLikeCpp {
    #[default]
    Normal = 0,
    Area = 1,
    Zone = 2,
    Map = 3,
    World = 4,
    Personal = 5,
}

impl CreatureTextRangeLikeCpp {
    #[must_use]
    pub const fn from_u8_like_cpp(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Normal),
            1 => Some(Self::Area),
            2 => Some(Self::Zone),
            3 => Some(Self::Map),
            4 => Some(Self::World),
            5 => Some(Self::Personal),
            _ => None,
        }
    }
}

/// C++ `SoundKitPlayType` (`CreatureTextMgr.h:43-48`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum SoundKitPlayTypeLikeCpp {
    #[default]
    Normal = 0,
    ObjectSound = 1,
}

impl SoundKitPlayTypeLikeCpp {
    #[must_use]
    pub const fn from_u8_like_cpp(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Normal),
            1 => Some(Self::ObjectSound),
            _ => None,
        }
    }
}

/// One validated row from `world.creature_text` (`CreatureTextMgr.h:50-65`).
#[derive(Debug, Clone, PartialEq)]
pub struct CreatureTextEntryLikeCpp {
    pub creature_id: u32,
    pub group_id: u8,
    pub id: u8,
    pub text: String,
    pub chat_type: ChatMsg,
    pub language: u32,
    pub probability: f32,
    pub emote: u32,
    pub duration: u32,
    pub sound: u32,
    pub sound_play_type: SoundKitPlayTypeLikeCpp,
    pub broadcast_text_id: u32,
    pub text_range: CreatureTextRangeLikeCpp,
}

/// Immutable catalog of `creature_text` + `creature_text_locale` rows.
#[derive(Debug, Clone, Default)]
pub struct CreatureTextStoreLikeCpp {
    entries: HashMap<u32, HashMap<u8, Vec<CreatureTextEntryLikeCpp>>>,
    locales: HashMap<(u32, u8, u8), HashMap<String, String>>,
}

impl CreatureTextStoreLikeCpp {
    #[must_use]
    pub fn from_rows_like_cpp(
        rows: impl IntoIterator<Item = CreatureTextEntryLikeCpp>,
        locale_rows: impl IntoIterator<Item = (u32, u8, u8, String, String)>,
        broadcast_text_store: Option<&BroadcastTextStore>,
        emotes_store: Option<&EmotesStore>,
    ) -> Self {
        let mut entries: HashMap<u32, HashMap<u8, Vec<CreatureTextEntryLikeCpp>>> = HashMap::new();
        for mut row in rows {
            if let Some(emotes) = emotes_store
                && row.emote != 0
                && emotes.get(row.emote).is_none()
            {
                row.emote = 0;
            }
            if let Some(bct) = broadcast_text_store
                && row.broadcast_text_id != 0
                && bct.get(row.broadcast_text_id).is_none()
            {
                row.broadcast_text_id = 0;
            }
            entries
                .entry(row.creature_id)
                .or_default()
                .entry(row.group_id)
                .or_default()
                .push(row);
        }
        for groups in entries.values_mut() {
            for group in groups.values_mut() {
                group.sort_by_key(|entry| entry.id);
            }
        }

        let mut locales: HashMap<(u32, u8, u8), HashMap<String, String>> = HashMap::new();
        for (creature_id, group_id, id, locale, text) in locale_rows {
            if locale.eq_ignore_ascii_case("enUS") || text.is_empty() {
                continue;
            }
            locales
                .entry((creature_id, group_id, id))
                .or_default()
                .insert(locale, text);
        }

        Self { entries, locales }
    }

    #[must_use]
    pub fn len_creatures(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// C++ `CreatureTextMgr::TextExist` (`CreatureTextMgr.cpp:385-406`).
    #[must_use]
    pub fn text_exists(&self, creature_id: u32, group_id: u8) -> bool {
        creature_id != 0
            && self
                .entries
                .get(&creature_id)
                .and_then(|groups| groups.get(&group_id))
                .is_some_and(|group| !group.is_empty())
    }

    #[must_use]
    pub fn group(&self, creature_id: u32, group_id: u8) -> Option<&[CreatureTextEntryLikeCpp]> {
        self.entries
            .get(&creature_id)
            .and_then(|groups| groups.get(&group_id))
            .map(Vec::as_slice)
    }

    /// C++ `CreatureTextMgr::SendChat` repeat-group filtering + weighted
    /// selection (`CreatureTextMgr.cpp:193-210`).
    ///
    /// `roll_unit` is a uniform value in `[0.0, 1.0)`. Returns `(entry, reset_repeats)`.
    #[must_use]
    pub fn select_entry_like_cpp(
        &self,
        creature_id: u32,
        group_id: u8,
        already_said_ids: &[u8],
        roll_unit: f64,
    ) -> Option<(&CreatureTextEntryLikeCpp, bool)> {
        let group = self.group(creature_id, group_id)?;
        if group.is_empty() {
            return None;
        }
        let mut candidates: Vec<&CreatureTextEntryLikeCpp> = group
            .iter()
            .filter(|entry| !already_said_ids.contains(&entry.id))
            .collect();
        let reset_repeats = candidates.is_empty();
        if reset_repeats {
            candidates = group.iter().collect();
        }
        let total_weight: f64 = candidates
            .iter()
            .map(|entry| f64::from(entry.probability.max(0.0)))
            .sum();
        let clamped_roll = roll_unit.clamp(0.0, 0.999_999_999_999);
        if total_weight <= 0.0 {
            let idx = ((clamped_roll * candidates.len() as f64) as usize)
                .min(candidates.len().saturating_sub(1));
            return Some((candidates[idx], reset_repeats));
        }
        let mut target = clamped_roll * total_weight;
        for entry in &candidates {
            let weight = f64::from(entry.probability.max(0.0));
            if target < weight {
                return Some((*entry, reset_repeats));
            }
            target -= weight;
        }
        candidates
            .last()
            .copied()
            .map(|entry| (entry, reset_repeats))
    }

    /// C++ `CreatureTextMgr::GetLocalizedChatString` (`CreatureTextMgr.cpp:408-445`),
    /// resolving per-locale `BroadcastText.db2` strings via `DB2Manager::GetBroadcastTextValue`
    /// before falling back to `creature_text_locale`.
    #[must_use]
    pub fn localized_text_with_locales_like_cpp(
        &self,
        entry: &CreatureTextEntryLikeCpp,
        gender: u8,
        locale: &str,
        broadcast_text_store: Option<&BroadcastTextStore>,
        broadcast_text_locales: Option<&crate::BroadcastTextLocaleStoreLikeCpp>,
    ) -> String {
        if entry.broadcast_text_id != 0 {
            let chosen = crate::resolve_broadcast_text_value_like_cpp(
                entry.broadcast_text_id,
                locale,
                gender,
                broadcast_text_store,
                broadcast_text_locales,
            );
            if !chosen.is_empty() {
                return chosen;
            }
        }

        if !locale.is_empty()
            && !locale.eq_ignore_ascii_case("enUS")
            && let Some(loc_map) = self
                .locales
                .get(&(entry.creature_id, entry.group_id, entry.id))
            && let Some(translated) = loc_map.get(locale)
            && !translated.is_empty()
        {
            return translated.clone();
        }

        entry.text.clone()
    }

    /// C++ `CreatureTextMgr::GetLocalizedChatString` (`CreatureTextMgr.cpp:408-445`).
    #[must_use]
    pub fn localized_text_like_cpp(
        &self,
        entry: &CreatureTextEntryLikeCpp,
        gender: u8,
        locale: &str,
        broadcast_text_store: Option<&BroadcastTextStore>,
    ) -> String {
        self.localized_text_with_locales_like_cpp(entry, gender, locale, broadcast_text_store, None)
    }

    /// Resolve effective `(sound_kit_id, play_type)` matching C++ `CreatureTextMgr.cpp:214-223`.
    #[must_use]
    pub fn resolve_sound_like_cpp(
        entry: &CreatureTextEntryLikeCpp,
        override_sound: u32,
        override_play_type: SoundKitPlayTypeLikeCpp,
        gender: u8,
        broadcast_text_store: Option<&BroadcastTextStore>,
    ) -> (u32, SoundKitPlayTypeLikeCpp) {
        if override_sound != 0 {
            return (override_sound, override_play_type);
        }
        let mut final_sound = entry.sound;
        if entry.broadcast_text_id != 0
            && let Some(bct) =
                broadcast_text_store.and_then(|store| store.get(entry.broadcast_text_id))
        {
            let bct_sound = bct.sound_kit_id[usize::from(gender == 1)];
            if bct_sound != 0 {
                final_sound = bct_sound;
            }
        }
        (final_sound, entry.sound_play_type)
    }

    /// C++ `CreatureTextMgr::GetRangeForChatType` (`CreatureTextMgr.cpp:253-270`).
    #[must_use]
    pub const fn range_for_chat_type_like_cpp(
        msg_type: ChatMsg,
        listen_range_say: f32,
        listen_range_yell: f32,
        listen_range_textemote: f32,
    ) -> f32 {
        match msg_type {
            ChatMsg::MonsterYell => listen_range_yell,
            ChatMsg::MonsterEmote | ChatMsg::RaidBossEmote => listen_range_textemote,
            _ => listen_range_say,
        }
    }
}

/// Lifecycle triggers wired to SmartAI `SMART_ACTION_TALK` (#27).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SmartTalkTriggerKindLikeCpp {
    Spawn,
    Aggro,
    Evade,
    Death,
}

impl SmartTalkTriggerKindLikeCpp {
    #[must_use]
    pub const fn from_smart_event_type_like_cpp(event_type: u8) -> Option<Self> {
        match event_type {
            SMART_EVENT_AGGRO_LIKE_CPP => Some(Self::Aggro),
            SMART_EVENT_DEATH_LIKE_CPP => Some(Self::Death),
            SMART_EVENT_EVADE_LIKE_CPP => Some(Self::Evade),
            SMART_EVENT_RESPAWN_LIKE_CPP
            | SMART_EVENT_JUST_SUMMONED_LIKE_CPP
            | SMART_EVENT_JUST_CREATED_LIKE_CPP => Some(Self::Spawn),
            _ => None,
        }
    }
}

/// One `smart_scripts` creature row whose action is `SMART_ACTION_TALK (1)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartTalkBindingLikeCpp {
    pub entry_or_guid: i64,
    pub trigger: SmartTalkTriggerKindLikeCpp,
    pub text_group: u8,
    pub event_chance: u8,
    pub use_talk_target: bool,
    pub event_flags: u32,
}

/// Lookup catalog for creature `SMART_ACTION_TALK` lifecycle bindings.
#[derive(Debug, Clone, Default)]
pub struct SmartTalkCatalogLikeCpp {
    by_key: HashMap<(i64, SmartTalkTriggerKindLikeCpp), Vec<SmartTalkBindingLikeCpp>>,
}

impl SmartTalkCatalogLikeCpp {
    #[must_use]
    pub fn from_bindings_like_cpp(
        bindings: impl IntoIterator<Item = SmartTalkBindingLikeCpp>,
    ) -> Self {
        let mut by_key: HashMap<(i64, SmartTalkTriggerKindLikeCpp), Vec<SmartTalkBindingLikeCpp>> =
            HashMap::new();
        for binding in bindings {
            by_key
                .entry((binding.entry_or_guid, binding.trigger))
                .or_default()
                .push(binding);
        }
        Self { by_key }
    }

    /// Resolve per-GUID (`-spawn_id`) bindings first, falling back to per-entry
    /// bindings, matching C++ `SmartScriptMgr::GetScript`.
    #[must_use]
    pub fn bindings_for_creature_like_cpp(
        &self,
        creature_entry: u32,
        spawn_id: Option<u64>,
        trigger: SmartTalkTriggerKindLikeCpp,
    ) -> &[SmartTalkBindingLikeCpp] {
        if let Some(spawn_id) = spawn_id
            && spawn_id > 0
            && let Ok(neg) = i64::try_from(spawn_id).map(|v| -v)
            && let Some(bindings) = self.by_key.get(&(neg, trigger))
        {
            return bindings.as_slice();
        }
        self.by_key
            .get(&(i64::from(creature_entry), trigger))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.by_key.values().map(Vec::len).sum()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BroadcastTextEntry;

    #[test]
    fn repeat_group_weighted_selection_and_localization_match_cpp() {
        let bct = BroadcastTextStore::from_entries([BroadcastTextEntry {
            id: 500,
            text: "Male broadcast line".into(),
            text1: "Female broadcast line".into(),
            language_id: 0,
            condition_id: 0,
            emotes_id: 0,
            flags: 0,
            chat_bubble_duration_ms: 0,
            voice_over_priority_id: 0,
            sound_kit_id: [1111, 2222],
            emote_id: [0; 3],
            emote_delay: [0; 3],
        }]);
        let store = CreatureTextStoreLikeCpp::from_rows_like_cpp(
            [
                CreatureTextEntryLikeCpp {
                    creature_id: 469,
                    group_id: 0,
                    id: 0,
                    text: "Fallback zero".into(),
                    chat_type: ChatMsg::MonsterYell,
                    language: 0,
                    probability: 100.0,
                    emote: 5,
                    duration: 3000,
                    sound: 10,
                    sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
                    broadcast_text_id: 500,
                    text_range: CreatureTextRangeLikeCpp::Normal,
                },
                CreatureTextEntryLikeCpp {
                    creature_id: 469,
                    group_id: 0,
                    id: 1,
                    text: "English second".into(),
                    chat_type: ChatMsg::MonsterSay,
                    language: 0,
                    probability: 100.0,
                    emote: 0,
                    duration: 1500,
                    sound: 20,
                    sound_play_type: SoundKitPlayTypeLikeCpp::ObjectSound,
                    broadcast_text_id: 0,
                    text_range: CreatureTextRangeLikeCpp::Zone,
                },
            ],
            [(469, 0, 1, "esES".into(), "Texto segundo".into())],
            Some(&bct),
            None,
        );

        assert!(store.text_exists(469, 0));
        assert!(!store.text_exists(469, 1));

        let (first, reset0) = store.select_entry_like_cpp(469, 0, &[], 0.1).unwrap();
        assert_eq!(first.id, 0);
        assert!(!reset0);
        assert_eq!(
            store.localized_text_like_cpp(first, 0, "enUS", Some(&bct)),
            "Male broadcast line"
        );
        assert_eq!(
            store.localized_text_like_cpp(first, 1, "enUS", Some(&bct)),
            "Female broadcast line"
        );
        assert_eq!(
            CreatureTextStoreLikeCpp::resolve_sound_like_cpp(
                first,
                0,
                SoundKitPlayTypeLikeCpp::Normal,
                1,
                Some(&bct),
            ),
            (2222, SoundKitPlayTypeLikeCpp::Normal)
        );

        let (second, reset1) = store.select_entry_like_cpp(469, 0, &[0], 0.1).unwrap();
        assert_eq!(second.id, 1);
        assert!(!reset1);
        assert_eq!(
            store.localized_text_like_cpp(second, 0, "esES", Some(&bct)),
            "Texto segundo"
        );

        // Once both IDs are in repeat group, selection resets and picks again.
        let (again, reset2) = store.select_entry_like_cpp(469, 0, &[0, 1], 0.1).unwrap();
        assert_eq!(again.id, 0);
        assert!(reset2);
    }
}
