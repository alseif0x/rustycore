// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.122 C++ `sEventScripts` + `event_script_names` data store
//! (`ObjectMgr.h:102-136`, `ObjectMgr.cpp:5553-5605, 5963-6007`, `L15` / `#48`).

use std::collections::HashMap;

/// C++ `enum ScriptCommands` (`ObjectMgr.h:102-136`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ScriptCommandLikeCpp {
    Talk = 0,
    Emote = 1,
    FieldSetDeprecated = 2,
    MoveTo = 3,
    FlagSetDeprecated = 4,
    FlagRemoveDeprecated = 5,
    TeleportTo = 6,
    QuestExplored = 7,
    KillCredit = 8,
    RespawnGameObject = 9,
    TempSummonCreature = 10,
    OpenDoor = 11,
    CloseDoor = 12,
    ActivateObject = 13,
    RemoveAura = 14,
    CastSpell = 15,
    PlaySound = 16,
    CreateItem = 17,
    DespawnSelf = 18,
    LoadPath = 20,
    CallScriptToUnit = 21,
    Kill = 22,
    Orientation = 30,
    Equip = 31,
    Model = 32,
    CloseGossip = 33,
    PlayMovie = 34,
    Movement = 35,
    PlayAnimKit = 36,
}

impl ScriptCommandLikeCpp {
    /// Convert raw SQL `command` column into [`ScriptCommandLikeCpp`].
    #[must_use]
    pub const fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Talk),
            1 => Some(Self::Emote),
            2 => Some(Self::FieldSetDeprecated),
            3 => Some(Self::MoveTo),
            4 => Some(Self::FlagSetDeprecated),
            5 => Some(Self::FlagRemoveDeprecated),
            6 => Some(Self::TeleportTo),
            7 => Some(Self::QuestExplored),
            8 => Some(Self::KillCredit),
            9 => Some(Self::RespawnGameObject),
            10 => Some(Self::TempSummonCreature),
            11 => Some(Self::OpenDoor),
            12 => Some(Self::CloseDoor),
            13 => Some(Self::ActivateObject),
            14 => Some(Self::RemoveAura),
            15 => Some(Self::CastSpell),
            16 => Some(Self::PlaySound),
            17 => Some(Self::CreateItem),
            18 => Some(Self::DespawnSelf),
            20 => Some(Self::LoadPath),
            21 => Some(Self::CallScriptToUnit),
            22 => Some(Self::Kill),
            30 => Some(Self::Orientation),
            31 => Some(Self::Equip),
            32 => Some(Self::Model),
            33 => Some(Self::CloseGossip),
            34 => Some(Self::PlayMovie),
            35 => Some(Self::Movement),
            36 => Some(Self::PlayAnimKit),
            _ => None,
        }
    }
}

/// One row from `event_scripts` (`ObjectMgr::LoadScripts(SCRIPTS_EVENT)`).
#[derive(Debug, Clone, PartialEq)]
pub struct EventScriptStepLikeCpp {
    pub event_id: u32,
    /// Delay in seconds before executing the command (`MapScripts.cpp:54-60`).
    pub delay_secs: u32,
    pub command: ScriptCommandLikeCpp,
    pub datalong: u32,
    pub datalong2: u32,
    pub dataint: i32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub o: f32,
}

/// Immutable startup store backing C++ `sEventScripts` and `ObjectMgr::_eventScriptStore`.
#[derive(Debug, Clone, Default)]
pub struct EventScriptStoreLikeCpp {
    scripts_by_event_id: HashMap<u32, Vec<EventScriptStepLikeCpp>>,
    script_names_by_event_id: HashMap<u32, String>,
}

impl EventScriptStoreLikeCpp {
    /// Construct from loaded `event_scripts` and `event_script_names` rows.
    /// Steps for each `event_id` are sorted stably by `delay_secs` matching C++ `std::multimap<uint32, ScriptInfo>`.
    #[must_use]
    pub fn from_rows_like_cpp(
        steps: impl IntoIterator<Item = EventScriptStepLikeCpp>,
        script_names: impl IntoIterator<Item = (u32, String)>,
    ) -> Self {
        let mut scripts_by_event_id: HashMap<u32, Vec<EventScriptStepLikeCpp>> = HashMap::new();
        for step in steps {
            if step.event_id == 0 {
                continue;
            }
            scripts_by_event_id
                .entry(step.event_id)
                .or_default()
                .push(step);
        }
        for list in scripts_by_event_id.values_mut() {
            list.sort_by_key(|step| step.delay_secs);
        }
        let mut script_names_by_event_id = HashMap::new();
        for (event_id, name) in script_names {
            if event_id != 0 && !name.is_empty() {
                script_names_by_event_id.insert(event_id, name);
            }
        }
        Self {
            scripts_by_event_id,
            script_names_by_event_id,
        }
    }

    #[must_use]
    pub fn steps(&self, event_id: u32) -> &[EventScriptStepLikeCpp] {
        self.scripts_by_event_id
            .get(&event_id)
            .map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn script_name(&self, event_id: u32) -> Option<&str> {
        self.script_names_by_event_id
            .get(&event_id)
            .map(String::as_str)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.scripts_by_event_id.is_empty() && self.script_names_by_event_id.is_empty()
    }
}

/// C++ `ObjectMgr::LoadScripts(SCRIPTS_SPELL)` key packing (`ObjectMgr.cpp:5595`):
/// `uint32(spellId | (effIndex << 24))`.
#[must_use]
pub const fn pack_spell_script_key_like_cpp(spell_id: u32, eff_index: u8) -> u32 {
    (spell_id & 0x00FF_FFFF) | ((eff_index as u32) << 24)
}

/// Read-only `sSpellScripts` (`spell_scripts`) catalog (`ObjectMgr.cpp:5572-5601, 5879-5906`),
/// indexed by `pack_spell_script_key_like_cpp(spell_id, eff_index)`.
#[derive(Debug, Default, Clone)]
pub struct SpellScriptStoreLikeCpp {
    scripts_by_key: HashMap<u32, Vec<EventScriptStepLikeCpp>>,
}

impl SpellScriptStoreLikeCpp {
    #[must_use]
    pub fn from_rows_like_cpp(
        rows: impl IntoIterator<Item = (u8, EventScriptStepLikeCpp)>,
    ) -> Self {
        let mut scripts_by_key: HashMap<u32, Vec<EventScriptStepLikeCpp>> = HashMap::new();
        for (eff_index, mut step) in rows {
            if step.event_id == 0 {
                continue;
            }
            let key = pack_spell_script_key_like_cpp(step.event_id, eff_index);
            step.event_id = key;
            scripts_by_key.entry(key).or_default().push(step);
        }
        for list in scripts_by_key.values_mut() {
            list.sort_by_key(|step| step.delay_secs);
        }
        Self { scripts_by_key }
    }

    #[must_use]
    pub fn steps(&self, spell_id: u32, eff_index: u8) -> &[EventScriptStepLikeCpp] {
        self.scripts_by_key
            .get(&pack_spell_script_key_like_cpp(spell_id, eff_index))
            .map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.scripts_by_key.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_script_store_sorts_steps_by_delay_and_indexes_script_names() {
        let store = EventScriptStoreLikeCpp::from_rows_like_cpp(
            [
                EventScriptStepLikeCpp {
                    event_id: 10286,
                    delay_secs: 5,
                    command: ScriptCommandLikeCpp::PlaySound,
                    datalong: 888,
                    datalong2: 0,
                    dataint: 0,
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    o: 0.0,
                },
                EventScriptStepLikeCpp {
                    event_id: 10286,
                    delay_secs: 0,
                    command: ScriptCommandLikeCpp::OpenDoor,
                    datalong: 42,
                    datalong2: 0,
                    dataint: 0,
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    o: 0.0,
                },
            ],
            [(10286, "event_test_script".to_string())],
        );
        let steps = store.steps(10286);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].delay_secs, 0);
        assert_eq!(steps[0].command, ScriptCommandLikeCpp::OpenDoor);
        assert_eq!(steps[1].delay_secs, 5);
        assert_eq!(steps[1].command, ScriptCommandLikeCpp::PlaySound);
        assert_eq!(store.script_name(10286), Some("event_test_script"));
        assert_eq!(store.script_name(99999), None);

        let spell_store = SpellScriptStoreLikeCpp::from_rows_like_cpp([
            (
                1,
                EventScriptStepLikeCpp {
                    event_id: 50_123,
                    delay_secs: 3,
                    command: ScriptCommandLikeCpp::PlaySound,
                    datalong: 900,
                    datalong2: 0,
                    dataint: 0,
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    o: 0.0,
                },
            ),
            (
                1,
                EventScriptStepLikeCpp {
                    event_id: 50_123,
                    delay_secs: 0,
                    command: ScriptCommandLikeCpp::Talk,
                    datalong: 0,
                    datalong2: 0,
                    dataint: 0,
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    o: 0.0,
                },
            ),
        ]);
        assert_eq!(
            pack_spell_script_key_like_cpp(50_123, 1),
            50_123 | (1 << 24)
        );
        assert_eq!(spell_store.steps(50_123, 0).len(), 0);
        let eff1 = spell_store.steps(50_123, 1);
        assert_eq!(eff1.len(), 2);
        assert_eq!(eff1[0].delay_secs, 0);
        assert_eq!(eff1[1].delay_secs, 3);
    }
}
