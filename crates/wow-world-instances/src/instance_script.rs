// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.22 WotLK 3.4.3 canonical `InstanceScript` boss encounter
//! state machine, door behavior rules, and save-data persistence
//! (`InstanceScript.h`, `InstanceScript.cpp:221-550`, L15 / #48).

use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, Mutex};

use wow_core::ObjectGuid;
use wow_entities::GoState;
use wow_map::Map;
use wow_world_core::session::{
    AchievementCriteriaUpdateOutcomeLikeCpp, CriteriaProgressModeLikeCpp,
    CriteriaTreeCatalogLikeCpp, CriteriaTypeLikeCpp, TimedCriteriaTrackerLikeCpp,
};

/// C++ `CriteriaStartEvent::SendEvent` (`DBCEnums.h:425`).
pub const CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP: u8 = 13;
/// C++ `CriteriaFailEvent::SendEvent` (`DBCEnums.h:445`).
pub const CRITERIA_FAIL_EVENT_SEND_EVENT_LIKE_CPP: u8 = 14;
/// Maximum retained `ZoneScript::ProcessEvent` entries per `InstanceScript`.
const MAX_RECORDED_INSTANCE_GAME_EVENTS_LIKE_CPP: usize = 1_024;

/// Summary of `InstanceScript::TriggerGameEvent` timed-criteria transitions.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct InstanceGameEventTriggerOutcomeLikeCpp {
    pub failed_criteria_count: usize,
    pub started_criteria_count: usize,
}

/// C++ `EncounterState` (`InstanceScript.h:68-76`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum EncounterStateLikeCpp {
    #[default]
    NotStarted = 0,
    InProgress = 1,
    Fail = 2,
    Done = 3,
    Special = 4,
    ToBeDecided = 5,
}

impl EncounterStateLikeCpp {
    #[must_use]
    pub const fn from_u32(val: u32) -> Option<Self> {
        match val {
            0 => Some(Self::NotStarted),
            1 => Some(Self::InProgress),
            2 => Some(Self::Fail),
            3 => Some(Self::Done),
            4 => Some(Self::Special),
            5 => Some(Self::ToBeDecided),
            _ => None,
        }
    }

    #[must_use]
    pub const fn save_token(self) -> char {
        match self {
            Self::NotStarted => 'N',
            Self::InProgress => 'I',
            Self::Fail => 'F',
            Self::Done => 'D',
            Self::Special => 'S',
            Self::ToBeDecided => 'T',
        }
    }

    #[must_use]
    pub const fn from_save_token(c: char) -> Option<Self> {
        match c {
            'N' => Some(Self::NotStarted),
            'I' => Some(Self::InProgress),
            'F' => Some(Self::Fail),
            'D' => Some(Self::Done),
            'S' => Some(Self::Special),
            'T' => Some(Self::ToBeDecided),
            _ => None,
        }
    }
}

/// C++ `EncounterDoorBehavior` (`InstanceScript.h:78-85`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EncounterDoorBehaviorLikeCpp {
    OpenWhenNotInProgress = 0,
    OpenWhenDone = 1,
    OpenWhenInProgress = 2,
    OpenWhenNotDone = 3,
}

/// One door binding (`DoorData`, `InstanceScript.h:95-99`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceDoorRuleLikeCpp {
    pub go_entry: u32,
    pub boss_id: u32,
    pub behavior: EncounterDoorBehaviorLikeCpp,
}

/// Per-boss runtime entry inside `InstanceScriptStateLikeCpp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceBossInfoLikeCpp {
    pub state: EncounterStateLikeCpp,
    pub dungeon_encounter_id: Option<u32>,
}

impl Default for InstanceBossInfoLikeCpp {
    fn default() -> Self {
        Self {
            state: EncounterStateLikeCpp::NotStarted,
            dungeon_encounter_id: None,
        }
    }
}

/// Outcome returned by [`InstanceScriptStateLikeCpp::set_boss_state_like_cpp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetBossStateOutcomeLikeCpp {
    pub transitioned: bool,
    pub new_state: EncounterStateLikeCpp,
    pub dungeon_encounter_completed: Option<u32>,
    /// Door GameObject entries affected by this boss with their new open state (`true = GO_STATE_ACTIVE`, `false = GO_STATE_READY`).
    pub door_states: Vec<(u32, bool)>,
}

/// Canonical per-instance `InstanceScript` state (`InstanceScript.h/.cpp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceScriptStateLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub header: Vec<u8>,
    pub bosses: Vec<InstanceBossInfoLikeCpp>,
    pub door_rules: Vec<InstanceDoorRuleLikeCpp>,
    /// Live spawned door GameObject GUIDs keyed by `go_entry` (`InstanceScript::AddDoor`).
    pub door_guids: HashMap<u32, Vec<ObjectGuid>>,
    pub custom_data: BTreeMap<u32, u32>,
    pub combat_res_charges: u8,
    /// Bounded history of `(event_id, source)` passed through `ZoneScript::ProcessEvent`.
    pub triggered_events: Vec<(u32, Option<ObjectGuid>)>,
    /// Per-player active timed criteria started/failed via `GameEvents::TriggerForPlayer`.
    pub player_timed_criteria: HashMap<ObjectGuid, TimedCriteriaTrackerLikeCpp>,
}

impl InstanceScriptStateLikeCpp {
    #[must_use]
    pub fn new_like_cpp(
        map_id: u16,
        instance_id: u32,
        header: [u8; 2],
        boss_count: usize,
    ) -> Self {
        Self::new_with_headers_like_cpp(map_id, instance_id, &header, boss_count)
    }

    /// Construct with an arbitrary C++ `SetHeaders(char const*)` byte sequence
    /// (e.g. `b"UK"`, `b"NEX"`, `b"NAX"`, `b"UU"`, `b"TCR"`, `b"ICCv1"`).
    #[must_use]
    pub fn new_with_headers_like_cpp(
        map_id: u16,
        instance_id: u32,
        header: &[u8],
        boss_count: usize,
    ) -> Self {
        Self {
            map_id,
            instance_id,
            header: header.to_vec(),
            bosses: vec![InstanceBossInfoLikeCpp::default(); boss_count],
            door_rules: Vec::new(),
            door_guids: HashMap::new(),
            custom_data: BTreeMap::new(),
            combat_res_charges: 0,
            triggered_events: Vec::new(),
            player_timed_criteria: HashMap::new(),
        }
    }

    /// C++ `InstanceScript::TriggerGameEvent` (`InstanceScript.cpp:130-145`) +
    /// `GameEvents::TriggerForPlayer` (`GameEventSender.cpp:54-67`).
    ///
    /// Records `(event_id, source)` in the bounded `triggered_events` log (`ZoneScript::ProcessEvent`),
    /// then when `instance_id != 0` and `catalog` is provided runs `FailCriteria(SendEvent=14)`
    /// followed by `StartCriteria(SendEvent=13)` for every player in `instance_players` (when
    /// `source.is_none()`, e.g. Patchwerk `10286`) or only for `source` when it is a `Player`.
    /// Does not run `sEventScripts`, `ScriptMgr::OnEventTrigger`, or `CriteriaType::PlayerTriggerGameEvent`.
    pub fn trigger_game_event_like_cpp(
        &mut self,
        event_id: u32,
        source: Option<ObjectGuid>,
        instance_players: &[ObjectGuid],
        catalog: Option<&CriteriaTreeCatalogLikeCpp>,
    ) -> InstanceGameEventTriggerOutcomeLikeCpp {
        if self.triggered_events.len() >= MAX_RECORDED_INSTANCE_GAME_EVENTS_LIKE_CPP {
            let excess = self.triggered_events.len() + 1 - MAX_RECORDED_INSTANCE_GAME_EVENTS_LIKE_CPP;
            self.triggered_events.drain(..excess);
        }
        self.triggered_events.push((event_id, source));

        let mut outcome = InstanceGameEventTriggerOutcomeLikeCpp::default();
        let Some(catalog) = catalog else {
            return outcome;
        };
        if self.instance_id == 0 {
            return outcome;
        }
        let mut apply_to_player = |player_guid: ObjectGuid| {
            let tracker = self.player_timed_criteria.entry(player_guid).or_default();
            outcome.failed_criteria_count += tracker
                .fail_event_like_cpp(catalog, CRITERIA_FAIL_EVENT_SEND_EVENT_LIKE_CPP, event_id)
                .len();
            outcome.started_criteria_count += tracker
                .start_event_like_cpp(
                    catalog,
                    CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP,
                    event_id,
                    0,
                )
                .len();
        };
        match source {
            None => {
                for &player_guid in instance_players {
                    if player_guid.is_player() {
                        apply_to_player(player_guid);
                    }
                }
            }
            Some(player_guid) if player_guid.is_player() => apply_to_player(player_guid),
            Some(_) => {}
        }
        outcome
    }

    /// C++ `InstanceScript::AddDoor` (`InstanceScript.cpp:176-205`): tracks a live spawned
    /// door GUID if `go_entry` matches any `DoorData` rule, returning its initial open state.
    pub fn register_door_guid_like_cpp(&mut self, go_entry: u32, go_guid: ObjectGuid) -> Option<bool> {
        let initial_open = self.is_door_open_like_cpp(go_entry)?;
        let list = self.door_guids.entry(go_entry).or_default();
        if !list.contains(&go_guid) {
            list.push(go_guid);
        }
        Some(initial_open)
    }

    /// Remove a despawned door GUID (`InstanceScript::AddDoor(door, false)`).
    pub fn unregister_door_guid_like_cpp(&mut self, go_entry: u32, go_guid: ObjectGuid) {
        if let Some(list) = self.door_guids.get_mut(&go_entry) {
            list.retain(|&g| g != go_guid);
        }
    }

    /// Apply `(go_entry, is_open)` transitions to every registered door GameObject on `map`
    /// (`InstanceScript::HandleGameObject` / `UpdateDoorState`). Returns the number of GOs updated.
    pub fn apply_door_states_to_map_like_cpp(
        &self,
        map: &mut Map,
        door_states: &[(u32, bool)],
    ) -> usize {
        let mut updated = 0usize;
        for &(go_entry, is_open) in door_states {
            let Some(guids) = self.door_guids.get(&go_entry) else {
                continue;
            };
            let target_state = if is_open {
                GoState::Active
            } else {
                GoState::Ready
            };
            for &go_guid in guids {
                if map
                    .set_gameobject_go_state_like_cpp(go_guid, target_state)
                    .new_state
                    .is_some()
                {
                    updated += 1;
                }
            }
        }
        updated
    }

    pub fn bind_dungeon_encounter_like_cpp(&mut self, boss_id: u32, dungeon_encounter_id: u32) {
        if let Some(boss) = self.bosses.get_mut(boss_id as usize) {
            boss.dungeon_encounter_id = Some(dungeon_encounter_id);
        }
    }

    pub fn add_door_rule_like_cpp(&mut self, rule: InstanceDoorRuleLikeCpp) {
        self.door_rules.push(rule);
    }

    #[must_use]
    pub fn boss_state_like_cpp(&self, boss_id: u32) -> EncounterStateLikeCpp {
        self.bosses
            .get(boss_id as usize)
            .map_or(EncounterStateLikeCpp::NotStarted, |b| b.state)
    }

    #[must_use]
    pub fn is_encounter_in_progress_like_cpp(&self) -> bool {
        self.bosses
            .iter()
            .any(|b| b.state == EncounterStateLikeCpp::InProgress)
    }

    /// Bitmask of completed boss indices (`1u32 << boss_id` for `boss_id < 32`).
    #[must_use]
    pub fn completed_encounters_mask_like_cpp(&self) -> u32 {
        let mut mask = 0u32;
        for (idx, boss) in self.bosses.iter().enumerate() {
            if idx < 32 && boss.state == EncounterStateLikeCpp::Done {
                mask |= 1u32 << idx;
            }
        }
        mask
    }

    /// C++ `InstanceScript::UpdateDoorState` (`InstanceScript.cpp:221-251`).
    /// A door is open (`GO_STATE_ACTIVE`) iff EVERY rule bound to `go_entry` evaluates open.
    #[must_use]
    pub fn is_door_open_like_cpp(&self, go_entry: u32) -> Option<bool> {
        let mut matched = false;
        let mut open = true;
        for rule in &self.door_rules {
            if rule.go_entry != go_entry {
                continue;
            }
            matched = true;
            if !open {
                break;
            }
            let state = self.boss_state_like_cpp(rule.boss_id);
            open = match rule.behavior {
                EncounterDoorBehaviorLikeCpp::OpenWhenNotInProgress => {
                    state != EncounterStateLikeCpp::InProgress
                }
                EncounterDoorBehaviorLikeCpp::OpenWhenDone => state == EncounterStateLikeCpp::Done,
                EncounterDoorBehaviorLikeCpp::OpenWhenInProgress => {
                    state == EncounterStateLikeCpp::InProgress
                }
                EncounterDoorBehaviorLikeCpp::OpenWhenNotDone => {
                    state != EncounterStateLikeCpp::Done
                }
            };
        }
        matched.then_some(open)
    }

    /// C++ `InstanceScript::SetBossState` (`InstanceScript.cpp:374-476`).
    pub fn set_boss_state_like_cpp(
        &mut self,
        boss_id: u32,
        new_state: EncounterStateLikeCpp,
    ) -> SetBossStateOutcomeLikeCpp {
        let Some(boss) = self.bosses.get_mut(boss_id as usize) else {
            return SetBossStateOutcomeLikeCpp {
                transitioned: false,
                new_state: EncounterStateLikeCpp::NotStarted,
                dungeon_encounter_completed: None,
                door_states: Vec::new(),
            };
        };

        // Loading initial state from DB (`TO_BE_DECIDED`) initializes without transition side effects.
        if boss.state == EncounterStateLikeCpp::ToBeDecided {
            boss.state = new_state;
            return SetBossStateOutcomeLikeCpp {
                transitioned: false,
                new_state,
                dungeon_encounter_completed: None,
                door_states: Vec::new(),
            };
        }

        // No-op if unchanged or attempting to revert a completed boss (`InstanceScript.cpp:387-395`).
        if boss.state == new_state || boss.state == EncounterStateLikeCpp::Done {
            let current = boss.state;
            return SetBossStateOutcomeLikeCpp {
                transitioned: false,
                new_state: current,
                dungeon_encounter_completed: None,
                door_states: Vec::new(),
            };
        }

        let dungeon_encounter_completed = match new_state {
            EncounterStateLikeCpp::InProgress => {
                self.combat_res_charges = 1;
                None
            }
            EncounterStateLikeCpp::Fail => {
                self.combat_res_charges = 0;
                None
            }
            EncounterStateLikeCpp::Done => {
                self.combat_res_charges = 0;
                boss.dungeon_encounter_id
            }
            _ => None,
        };
        boss.state = new_state;

        let mut affected_doors = Vec::new();
        for rule in &self.door_rules {
            if rule.boss_id == boss_id && !affected_doors.contains(&rule.go_entry) {
                affected_doors.push(rule.go_entry);
            }
        }
        let door_states = affected_doors
            .into_iter()
            .filter_map(|entry| self.is_door_open_like_cpp(entry).map(|open| (entry, open)))
            .collect();

        SetBossStateOutcomeLikeCpp {
            transitioned: true,
            new_state,
            dungeon_encounter_completed,
            door_states,
        }
    }

    /// C++ `ZoneScript::SetData` / `GetData`.
    pub fn set_data_like_cpp(&mut self, field: u32, data: u32) {
        self.custom_data.insert(field, data);
    }

    #[must_use]
    pub fn get_data_like_cpp(&self, field: u32) -> u32 {
        self.custom_data.get(&field).copied().unwrap_or(0)
    }

    /// Serialize save string matching C++ `InstanceScript::GetSaveData` header +
    /// boss state tokens + optional custom `k=v` pairs.
    #[must_use]
    pub fn serialize_save_data_like_cpp(&self) -> String {
        let mut out = String::new();
        for (idx, &b) in self.header.iter().enumerate() {
            if idx > 0 {
                out.push(' ');
            }
            out.push(b as char);
        }
        for boss in &self.bosses {
            // In-progress encounters are saved as NotStarted on restart (C++ `WriteSaveData`).
            let saved_state = if boss.state == EncounterStateLikeCpp::InProgress {
                EncounterStateLikeCpp::NotStarted
            } else {
                boss.state
            };
            out.push(' ');
            out.push(saved_state.save_token());
        }
        for (&k, &v) in &self.custom_data {
            out.push(' ');
            out.push_str(&format!("{k}={v}"));
        }
        out
    }

    /// Restore boss states and custom data from a save string (`InstanceScript::Load`).
    pub fn load_save_data_like_cpp(&mut self, data: &str) -> bool {
        let mut tokens = data.split_whitespace();
        for &expected in &self.header {
            let Some(tok) = tokens.next() else {
                return false;
            };
            if tok.as_bytes() != [expected] {
                return false;
            }
        }
        for boss in &mut self.bosses {
            let Some(tok) = tokens.next() else {
                break;
            };
            if tok.len() == 1
                && let Some(c) = tok.chars().next()
                && let Some(parsed) = EncounterStateLikeCpp::from_save_token(c)
            {
                boss.state = if parsed == EncounterStateLikeCpp::InProgress {
                    EncounterStateLikeCpp::NotStarted
                } else {
                    parsed
                };
            }
        }
        for tok in tokens {
            if let Some((k_str, v_str)) = tok.split_once('=')
                && let (Ok(k), Ok(v)) = (k_str.parse::<u32>(), v_str.parse::<u32>())
            {
                self.custom_data.insert(k, v);
            }
        }
        true
    }
}

/// Process-wide live `InstanceScript` registry keyed by `(map_id, instance_id)`.
pub(crate) static INSTANCE_SCRIPT_REGISTRY: LazyLock<
    Mutex<HashMap<(u16, u32), InstanceScriptStateLikeCpp>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn instance_script_register_like_cpp(state: InstanceScriptStateLikeCpp) {
    if let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() {
        reg.insert((state.map_id, state.instance_id), state);
    }
}

/// Insert `state` only if `(map_id, instance_id)` is not already registered, preserving live boss progress.
pub fn instance_script_ensure_registered_like_cpp(state: InstanceScriptStateLikeCpp) -> bool {
    if let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() {
        use std::collections::hash_map::Entry;
        if let Entry::Vacant(slot) = reg.entry((state.map_id, state.instance_id)) {
            slot.insert(state);
            return true;
        }
    }
    false
}

pub fn instance_script_set_boss_state_like_cpp(
    map_id: u16,
    instance_id: u32,
    boss_id: u32,
    state: EncounterStateLikeCpp,
) -> Option<SetBossStateOutcomeLikeCpp> {
    let mut reg = INSTANCE_SCRIPT_REGISTRY.lock().ok()?;
    let script = reg.get_mut(&(map_id, instance_id))?;
    Some(script.set_boss_state_like_cpp(boss_id, state))
}

/// Register a spawned door GameObject against a live `InstanceScript` and synchronize
/// its initial `GoState` on `map` (`InstanceScript::AddDoor`).
pub fn instance_script_register_door_on_map_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    go_entry: u32,
    go_guid: ObjectGuid,
) -> Option<bool> {
    let initial_open = {
        let mut reg = INSTANCE_SCRIPT_REGISTRY.lock().ok()?;
        let script = reg.get_mut(&(map_id, instance_id))?;
        script.register_door_guid_like_cpp(go_entry, go_guid)?
    };
    let target_state = if initial_open {
        GoState::Active
    } else {
        GoState::Ready
    };
    let _ = map.set_gameobject_go_state_like_cpp(go_guid, target_state);
    Some(initial_open)
}

/// Transition a boss on the registered `InstanceScript` and immediately apply all
/// affected `DoorData` GameObject state updates onto `map`.
pub fn instance_script_set_boss_state_on_map_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    boss_id: u32,
    state: EncounterStateLikeCpp,
) -> Option<(SetBossStateOutcomeLikeCpp, usize)> {
    let (outcome, guid_updates): (SetBossStateOutcomeLikeCpp, Vec<(ObjectGuid, bool)>) = {
        let mut reg = INSTANCE_SCRIPT_REGISTRY.lock().ok()?;
        let script = reg.get_mut(&(map_id, instance_id))?;
        let outcome = script.set_boss_state_like_cpp(boss_id, state);
        let mut updates = Vec::new();
        for &(go_entry, is_open) in &outcome.door_states {
            if let Some(guids) = script.door_guids.get(&go_entry) {
                for &g in guids {
                    updates.push((g, is_open));
                }
            }
        }
        (outcome, updates)
    };
    let mut updated = 0usize;
    for (go_guid, is_open) in guid_updates {
        let target_state = if is_open {
            GoState::Active
        } else {
            GoState::Ready
        };
        if map
            .set_gameobject_go_state_like_cpp(go_guid, target_state)
            .new_state
            .is_some()
        {
            updated += 1;
        }
    }
    Some((outcome, updated))
}

/// Evaluate `CriteriaTypeLikeCpp::DefeatDungeonEncounter` (`165`) on each live
/// player in `player_guids` present on `map` after a boss encounter completes
/// (`InstanceScript::UpdateEncounterState`).
pub fn instance_script_award_encounter_achievements_on_map_like_cpp(
    map: &mut Map,
    player_guids: &[ObjectGuid],
    catalog: &CriteriaTreeCatalogLikeCpp,
    dungeon_encounter_id: u32,
    now_secs: u64,
) -> Vec<(ObjectGuid, AchievementCriteriaUpdateOutcomeLikeCpp)> {
    if dungeon_encounter_id == 0 {
        return Vec::new();
    }
    let mut awarded = Vec::new();
    for &guid in player_guids {
        let Some(player) = map.get_typed_player_mut(guid) else {
            continue;
        };
        let race_id = player.unit().data().race;
        let is_alliance = matches!(
            race_id,
            x if x == wow_constants::Race::Human as u8
                || x == wow_constants::Race::Dwarf as u8
                || x == wow_constants::Race::NightElf as u8
                || x == wow_constants::Race::Gnome as u8
                || x == wow_constants::Race::Draenei as u8
        );
        let outcome = catalog.evaluate_event_on_player_like_cpp(
            player,
            CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            dungeon_encounter_id,
            1,
            CriteriaProgressModeLikeCpp::Accumulate,
            is_alliance,
            now_secs,
        );
        if !outcome.criteria_updated.is_empty() || !outcome.achievements_earned.is_empty() {
            awarded.push((guid, outcome));
        }
    }
    awarded
}

pub fn instance_script_set_data_like_cpp(
    map_id: u16,
    instance_id: u32,
    field: u32,
    data: u32,
) -> bool {
    let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return false;
    };
    let Some(script) = reg.get_mut(&(map_id, instance_id)) else {
        return false;
    };
    script.set_data_like_cpp(field, data);
    true
}

/// Apply one `SMART_ACTION_SET_INST_DATA` event (`SmartScript.cpp:984-998`) to
/// the registered `InstanceScript`. Returns `Some(door_states)` when a script
/// was registered and handled (`door_states` non-empty on boss transitions with
/// door rules), or `None` when no script is registered or boss state is invalid.
pub fn instance_script_apply_smart_inst_data_like_cpp(
    map_id: u16,
    instance_id: u32,
    field: u32,
    data: u32,
    is_boss_state: bool,
) -> Option<Vec<(u32, bool)>> {
    if is_boss_state {
        let state = EncounterStateLikeCpp::from_u32(data)?;
        let outcome = instance_script_set_boss_state_like_cpp(map_id, instance_id, field, state)?;
        Some(outcome.door_states)
    } else if instance_script_set_data_like_cpp(map_id, instance_id, field, data) {
        Some(Vec::new())
    } else {
        None
    }
}

#[must_use]
pub fn instance_script_completed_encounters_mask_like_cpp(map_id: u16, instance_id: u32) -> u32 {
    let Ok(reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return 0;
    };
    reg.get(&(map_id, instance_id))
        .map_or(0, InstanceScriptStateLikeCpp::completed_encounters_mask_like_cpp)
}

/// Trigger a C++ `GameEvents::Trigger` (`InstanceScript::TriggerGameEvent`) on a registered
/// `InstanceScript` under a single short lock (caller must NOT hold `MapManager`).
#[must_use]
pub fn instance_script_trigger_game_event_like_cpp(
    map_id: u16,
    instance_id: u32,
    event_id: u32,
    source: Option<ObjectGuid>,
    instance_players: &[ObjectGuid],
    catalog: Option<&CriteriaTreeCatalogLikeCpp>,
) -> Option<InstanceGameEventTriggerOutcomeLikeCpp> {
    let mut reg = INSTANCE_SCRIPT_REGISTRY.lock().ok()?;
    let script = reg.get_mut(&(map_id, instance_id))?;
    Some(script.trigger_game_event_like_cpp(event_id, source, instance_players, catalog))
}

#[must_use]
pub fn instance_script_triggered_events_like_cpp(
    map_id: u16,
    instance_id: u32,
) -> Vec<(u32, Option<ObjectGuid>)> {
    let Ok(reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return Vec::new();
    };
    reg.get(&(map_id, instance_id))
        .map_or_else(Vec::new, |s| s.triggered_events.clone())
}

#[must_use]
pub fn instance_script_player_timed_criteria_remaining_ms_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
    criteria_id: u32,
) -> Option<u32> {
    let reg = INSTANCE_SCRIPT_REGISTRY.lock().ok()?;
    reg.get(&(map_id, instance_id))?
        .player_timed_criteria
        .get(&player_guid)?
        .remaining_ms(criteria_id)
}

pub fn instance_script_clear_like_cpp(map_id: u16, instance_id: u32) {
    if let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() {
        reg.remove(&(map_id, instance_id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_script_boss_transitions_door_conjunctions_and_persistence_match_cpp() {
        // Naxxramas-like script with 3 bosses and 2 doors.
        let mut script = InstanceScriptStateLikeCpp::new_like_cpp(533, 42, [b'N', b'X'], 3);
        script.bind_dungeon_encounter_like_cpp(0, 1107);
        script.bind_dungeon_encounter_like_cpp(1, 1110);
        // Entry door 181126 closes while boss 0 is InProgress.
        script.add_door_rule_like_cpp(InstanceDoorRuleLikeCpp {
            go_entry: 181126,
            boss_id: 0,
            behavior: EncounterDoorBehaviorLikeCpp::OpenWhenNotInProgress,
        });
        // Inner gate 181127 requires BOTH boss 0 AND boss 1 to be Done.
        script.add_door_rule_like_cpp(InstanceDoorRuleLikeCpp {
            go_entry: 181127,
            boss_id: 0,
            behavior: EncounterDoorBehaviorLikeCpp::OpenWhenDone,
        });
        script.add_door_rule_like_cpp(InstanceDoorRuleLikeCpp {
            go_entry: 181127,
            boss_id: 1,
            behavior: EncounterDoorBehaviorLikeCpp::OpenWhenDone,
        });

        assert_eq!(script.is_door_open_like_cpp(181126), Some(true));
        assert_eq!(script.is_door_open_like_cpp(181127), Some(false));

        // Engage boss 0 -> entry door closes, combat res initialized.
        let engage = script.set_boss_state_like_cpp(0, EncounterStateLikeCpp::InProgress);
        assert!(engage.transitioned);
        assert!(script.is_encounter_in_progress_like_cpp());
        assert_eq!(script.combat_res_charges, 1);
        assert_eq!(script.is_door_open_like_cpp(181126), Some(false));

        // Defeat boss 0 -> entry door reopens, inner gate still closed (boss 1 not done).
        let kill0 = script.set_boss_state_like_cpp(0, EncounterStateLikeCpp::Done);
        assert!(kill0.transitioned);
        assert_eq!(kill0.dungeon_encounter_completed, Some(1107));
        assert_eq!(script.is_door_open_like_cpp(181126), Some(true));
        assert_eq!(script.is_door_open_like_cpp(181127), Some(false));
        assert_eq!(script.completed_encounters_mask_like_cpp(), 0b001);

        // C++ blocks reverting a Done boss back to Fail or NotStarted.
        let blocked = script.set_boss_state_like_cpp(0, EncounterStateLikeCpp::Fail);
        assert!(!blocked.transitioned);
        assert_eq!(script.boss_state_like_cpp(0), EncounterStateLikeCpp::Done);

        // Defeat boss 1 -> inner gate opens!
        let kill1 = script.set_boss_state_like_cpp(1, EncounterStateLikeCpp::Done);
        assert!(kill1.transitioned);
        assert_eq!(script.is_door_open_like_cpp(181127), Some(true));
        assert_eq!(script.completed_encounters_mask_like_cpp(), 0b011);

        // Save/load roundtrip resets InProgress to NotStarted and preserves Done + custom data.
        script.set_boss_state_like_cpp(2, EncounterStateLikeCpp::InProgress);
        script.set_data_like_cpp(10, 77);
        let saved = script.serialize_save_data_like_cpp();
        assert_eq!(saved, "N X D D N 10=77");

        let mut restored = InstanceScriptStateLikeCpp::new_like_cpp(533, 42, [b'N', b'X'], 3);
        assert!(restored.load_save_data_like_cpp(&saved));
        assert_eq!(restored.boss_state_like_cpp(0), EncounterStateLikeCpp::Done);
        assert_eq!(restored.boss_state_like_cpp(1), EncounterStateLikeCpp::Done);
        assert_eq!(restored.boss_state_like_cpp(2), EncounterStateLikeCpp::NotStarted);
        assert_eq!(restored.get_data_like_cpp(10), 77);
        assert!(!restored.load_save_data_like_cpp("B A D D N"));
    }

    #[test]
    fn smart_inst_data_dispatch_updates_custom_data_and_boss_doors() {
        let mut script = InstanceScriptStateLikeCpp::new_like_cpp(574, 9001, [b'U', b'K'], 2);
        script.add_door_rule_like_cpp(InstanceDoorRuleLikeCpp {
            go_entry: 186944,
            boss_id: 0,
            behavior: EncounterDoorBehaviorLikeCpp::OpenWhenDone,
        });
        instance_script_register_like_cpp(script);

        assert_eq!(
            instance_script_apply_smart_inst_data_like_cpp(574, 9001, 5, 1, false),
            Some(Vec::new())
        );
        assert_eq!(
            instance_script_apply_smart_inst_data_like_cpp(574, 9001, 0, 3, true),
            Some(vec![(186944, true)])
        );
        assert_eq!(
            instance_script_completed_encounters_mask_like_cpp(574, 9001),
            0b01
        );
        assert_eq!(
            instance_script_apply_smart_inst_data_like_cpp(574, 9001, 0, 99, true),
            None
        );

        instance_script_clear_like_cpp(574, 9001);
    }

    #[test]
    fn encounter_completion_awards_criteria_tree_achievements_to_map_players() {
        use wow_entities::{MapObjectRecord, Player};
        use wow_world_core::session::{
            CriteriaEntryLikeCpp, CriteriaTreeNodeLikeCpp, CriteriaTreeOperatorLikeCpp,
        };

        let mut catalog = CriteriaTreeCatalogLikeCpp::new();
        catalog.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id: 5001,
            criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            asset: 1106, // The Lich King
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });
        catalog.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 6001,
            parent_id: 0,
            criteria_id: Some(5001),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: 0,
            achievement_id: Some(4530), // The Frozen Throne (10 player)
        });

        let mut map = Map::new(631, 63199, Default::default(), 300_000);
        let p_guid = ObjectGuid::create_player(1, 801);
        let mut player = Player::new(None, false);
        player.unit_mut().world_mut().object_mut().create(p_guid);
        let _ = player.unit_mut().world_mut().set_map(631, 63199);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        let awarded = instance_script_award_encounter_achievements_on_map_like_cpp(
            &mut map,
            &[p_guid],
            &catalog,
            1106,
            9_999,
        );
        assert_eq!(awarded.len(), 1);
        assert_eq!(awarded[0].0, p_guid);
        assert_eq!(awarded[0].1.achievements_earned, vec![4530]);
    }
}
