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
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct InstanceGameEventTriggerOutcomeLikeCpp {
    pub failed_criteria_count: usize,
    pub started_criteria_count: usize,
    pub failed_criteria: Vec<(ObjectGuid, u32)>,
    pub started_criteria: Vec<(ObjectGuid, u32)>,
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

/// Per-boss runtime entry inside `InstanceScriptStateLikeCpp` (`BossInfo`, `InstanceScript.h:89-94`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstanceBossInfoLikeCpp {
    pub state: EncounterStateLikeCpp,
    pub dungeon_encounter_id: Option<u32>,
    /// Up to 4 difficulty-scoped `DungeonEncounter.ID` values (`BossInfo::DungeonEncounters[4]`).
    pub dungeon_encounter_ids: [u32; 4],
}

/// Outcome returned by [`InstanceScriptStateLikeCpp::set_boss_state_like_cpp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetBossStateOutcomeLikeCpp {
    pub transitioned: bool,
    pub new_state: EncounterStateLikeCpp,
    pub dungeon_encounter_completed: Option<u32>,
    pub dungeon_encounters_completed: [u32; 4],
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
    /// Ephemeral per-instance GUID slots (`ZoneScript::SetGuidData`/`GetGuidData`, `ZoneScript.h:83-84`).
    /// Not serialized into `serialize_save_data_like_cpp`.
    pub guid_data: BTreeMap<u32, ObjectGuid>,
    pub combat_res_charges: u8,
    /// Full combat-resurrection counter/timer (`InstanceScript.cpp:908-941`), kept synced with `combat_res_charges`.
    pub combat_resurrections: wow_instances::CombatResurrectionTracker,
    /// Bounded history of `(event_id, source)` passed through `ZoneScript::ProcessEvent`.
    pub triggered_events: Vec<(u32, Option<ObjectGuid>)>,
    /// Per-player active timed criteria started/failed via `GameEvents::TriggerForPlayer`.
    pub player_timed_criteria: HashMap<ObjectGuid, TimedCriteriaTrackerLikeCpp>,
}

impl InstanceScriptStateLikeCpp {
    #[must_use]
    pub fn new_like_cpp(map_id: u16, instance_id: u32, header: [u8; 2], boss_count: usize) -> Self {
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
            guid_data: BTreeMap::new(),
            combat_res_charges: 0,
            combat_resurrections: wow_instances::CombatResurrectionTracker::default(),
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
            let excess =
                self.triggered_events.len() + 1 - MAX_RECORDED_INSTANCE_GAME_EVENTS_LIKE_CPP;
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
            for cid in tracker.fail_event_like_cpp(
                catalog,
                CRITERIA_FAIL_EVENT_SEND_EVENT_LIKE_CPP,
                event_id,
            ) {
                outcome.failed_criteria_count += 1;
                outcome.failed_criteria.push((player_guid, cid));
            }
            for cid in tracker.start_event_like_cpp(
                catalog,
                CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP,
                event_id,
                0,
            ) {
                outcome.started_criteria_count += 1;
                outcome.started_criteria.push((player_guid, cid));
            }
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
        self.player_timed_criteria
            .retain(|_, tracker| !tracker.is_empty());
        outcome
    }

    /// Advance all active player timed criteria by `diff_ms` and prune empty trackers.
    /// Returns expired `(player_guid, criteria_id)` pairs (`CriteriaHandler::UpdateTimedCriteria`).
    pub fn tick_timed_criteria_like_cpp(&mut self, diff_ms: u32) -> Vec<(ObjectGuid, u32)> {
        if diff_ms == 0 || self.player_timed_criteria.is_empty() {
            return Vec::new();
        }
        let mut expired = Vec::new();
        self.player_timed_criteria.retain(|&player_guid, tracker| {
            for cid in tracker.tick_like_cpp(diff_ms) {
                expired.push((player_guid, cid));
            }
            !tracker.is_empty()
        });
        expired
    }

    /// C++ `InstanceScript::AddDoor` (`InstanceScript.cpp:176-205`): tracks a live spawned
    /// door GUID if `go_entry` matches any `DoorData` rule, returning its initial open state.
    pub fn register_door_guid_like_cpp(
        &mut self,
        go_entry: u32,
        go_guid: ObjectGuid,
    ) -> Option<bool> {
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
        self.bind_dungeon_encounters_like_cpp(boss_id, [dungeon_encounter_id, 0, 0, 0]);
    }

    pub fn bind_dungeon_encounters_like_cpp(&mut self, boss_id: u32, ids: [u32; 4]) {
        if let Some(boss) = self.bosses.get_mut(boss_id as usize) {
            boss.dungeon_encounter_ids = ids;
            boss.dungeon_encounter_id = ids.iter().copied().find(|&id| id != 0);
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
                dungeon_encounters_completed: [0; 4],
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
                dungeon_encounters_completed: [0; 4],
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
                dungeon_encounters_completed: [0; 4],
                door_states: Vec::new(),
            };
        }

        let (dungeon_encounter_completed, dungeon_encounters_completed) = match new_state {
            EncounterStateLikeCpp::InProgress => {
                self.combat_res_charges = 1;
                self.combat_resurrections.initialize_like_cpp(1, 0);
                (None, [0; 4])
            }
            EncounterStateLikeCpp::Fail => {
                self.combat_res_charges = 0;
                self.combat_resurrections.reset_like_cpp();
                (None, [0; 4])
            }
            EncounterStateLikeCpp::Done => {
                self.combat_res_charges = 0;
                self.combat_resurrections.reset_like_cpp();
                let ids = if boss.dungeon_encounter_ids.iter().any(|&id| id != 0) {
                    boss.dungeon_encounter_ids
                } else if let Some(id) = boss.dungeon_encounter_id {
                    [id, 0, 0, 0]
                } else {
                    [0; 4]
                };
                (boss.dungeon_encounter_id, ids)
            }
            _ => (None, [0; 4]),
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
            dungeon_encounters_completed,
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

    /// C++ `ZoneScript::SetGuidData` / `GetGuidData` (`ZoneScript.h:83-84`, ephemeral in-memory).
    pub fn set_guid_data_like_cpp(&mut self, field: u32, guid: ObjectGuid) {
        self.guid_data.insert(field, guid);
    }

    #[must_use]
    pub fn get_guid_data_like_cpp(&self, field: u32) -> Option<ObjectGuid> {
        self.guid_data.get(&field).copied()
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
    crate::instance_script_combat_res::ensure_combat_resurrection_probe_registered_like_cpp();
    if let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() {
        reg.insert((state.map_id, state.instance_id), state);
    }
}

/// Insert `state` only if `(map_id, instance_id)` is not already registered, preserving live boss progress.
pub fn instance_script_ensure_registered_like_cpp(state: InstanceScriptStateLikeCpp) -> bool {
    crate::instance_script_combat_res::ensure_combat_resurrection_probe_registered_like_cpp();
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

/// Evaluate `criteria_type` (`asset != 0`, accumulate by `1`) on each live player
/// in `player_guids` present on `map`.
pub fn instance_script_award_criteria_on_map_like_cpp(
    map: &mut Map,
    player_guids: &[ObjectGuid],
    catalog: &CriteriaTreeCatalogLikeCpp,
    criteria_type: CriteriaTypeLikeCpp,
    asset: u32,
    now_secs: u64,
) -> Vec<(ObjectGuid, AchievementCriteriaUpdateOutcomeLikeCpp)> {
    if asset == 0 {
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
            criteria_type,
            asset,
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
    instance_script_award_criteria_on_map_like_cpp(
        map,
        player_guids,
        catalog,
        CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        dungeon_encounter_id,
        now_secs,
    )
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

/// C++ `SMART_ACTION_SET_INST_DATA64` (`SmartScript.cpp:1001-1024`) -> `ZoneScript::SetGuidData`.
pub fn instance_script_set_guid_data_like_cpp(
    map_id: u16,
    instance_id: u32,
    field: u32,
    guid: ObjectGuid,
) -> bool {
    let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return false;
    };
    let Some(script) = reg.get_mut(&(map_id, instance_id)) else {
        return false;
    };
    script.set_guid_data_like_cpp(field, guid);
    true
}

/// Read ephemeral `ZoneScript::GetGuidData` (`ZoneScript.h:84`) for `(map_id, instance_id)`.
#[must_use]
pub fn instance_script_get_guid_data_like_cpp(
    map_id: u16,
    instance_id: u32,
    field: u32,
) -> Option<ObjectGuid> {
    let reg = INSTANCE_SCRIPT_REGISTRY.lock().ok()?;
    reg.get(&(map_id, instance_id))?
        .get_guid_data_like_cpp(field)
}

/// Apply one `SMART_ACTION_SET_INST_DATA` event (`SmartScript.cpp:984-998`) and resolve affected
/// door GUIDs plus any newly completed `dungeon_encounter_id` under one short
/// `INSTANCE_SCRIPT_REGISTRY` lock (caller must NOT hold `MapManager`).
#[must_use]
pub fn instance_script_apply_smart_inst_data_with_door_guids_like_cpp(
    map_id: u16,
    instance_id: u32,
    field: u32,
    data: u32,
    is_boss_state: bool,
) -> Option<(Vec<(ObjectGuid, bool)>, [u32; 4], bool, bool)> {
    let mut reg = INSTANCE_SCRIPT_REGISTRY.lock().ok()?;
    let script = reg.get_mut(&(map_id, instance_id))?;
    if is_boss_state {
        let state = EncounterStateLikeCpp::from_u32(data)?;
        let outcome = script.set_boss_state_like_cpp(field, state);
        let mut updates = Vec::new();
        for &(go_entry, is_open) in &outcome.door_states {
            if let Some(guids) = script.door_guids.get(&go_entry) {
                for &g in guids {
                    updates.push((g, is_open));
                }
            }
        }
        let completed = if outcome.transitioned {
            outcome.dungeon_encounters_completed
        } else {
            [0; 4]
        };
        let ended = outcome.transitioned
            && matches!(
                state,
                EncounterStateLikeCpp::Fail | EncounterStateLikeCpp::Done
            );
        let started = outcome.transitioned && state == EncounterStateLikeCpp::InProgress;
        Some((updates, completed, ended, started))
    } else {
        script.set_data_like_cpp(field, data);
        Some((Vec::new(), [0; 4], false, false))
    }
}

/// C++ `InstanceScript::InitializeCombatResurrections` (`InstanceScript.cpp:908-916`).
pub fn instance_script_initialize_combat_resurrections_like_cpp(
    map_id: u16,
    instance_id: u32,
    charges: u8,
    interval_ms: u32,
) -> bool {
    let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return false;
    };
    let Some(script) = reg.get_mut(&(map_id, instance_id)) else {
        return false;
    };
    script.combat_res_charges = charges;
    script
        .combat_resurrections
        .initialize_like_cpp(charges, interval_ms);
    true
}

/// Snapshot the live [`wow_instances::CombatResurrectionTracker`] for `(map_id, instance_id)`.
#[must_use]
pub fn instance_script_combat_resurrections_like_cpp(
    map_id: u16,
    instance_id: u32,
) -> Option<wow_instances::CombatResurrectionTracker> {
    INSTANCE_SCRIPT_REGISTRY
        .lock()
        .ok()?
        .get(&(map_id, instance_id))
        .map(|s| s.combat_resurrections)
}

/// Advance timed criteria across every registered `InstanceScript` by `diff_ms` under
/// one short lock (caller must NOT hold `MapManager`).
#[must_use]
pub fn instance_script_tick_all_timed_criteria_like_cpp(diff_ms: u32) -> Vec<(ObjectGuid, u32)> {
    if diff_ms == 0 {
        return Vec::new();
    }
    let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return Vec::new();
    };
    let mut expired = Vec::new();
    for script in reg.values_mut() {
        if !script.player_timed_criteria.is_empty() {
            expired.extend(script.tick_timed_criteria_like_cpp(diff_ms));
        }
    }
    expired
}

/// Phase 1 of non-nesting combat-resurrection ticking (`InstanceScript::UpdateCombatResurrection`,
/// `InstanceScript.cpp:897-906`): decrements every started timer strictly greater than `diff_ms`
/// and returns `(map_id, instance_id)` entries whose timer is due (`<= diff_ms`) so the caller
/// can read `player_count` under `MapManager` without nesting locks.
#[must_use]
pub fn instance_script_advance_combat_resurrections_like_cpp(diff_ms: u32) -> Vec<(u16, u32)> {
    if diff_ms == 0 {
        return Vec::new();
    }
    let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return Vec::new();
    };
    let mut due = Vec::new();
    for (&key, script) in reg.iter_mut() {
        if !script.combat_resurrections.timer_started() {
            continue;
        }
        if script.combat_resurrections.timer_ms() <= diff_ms {
            due.push(key);
        } else {
            let _ = script.combat_resurrections.update_like_cpp(diff_ms, 0);
        }
    }
    due
}

/// Phase 2 of non-nesting combat-resurrection ticking (`InstanceScript.cpp:900-927`): re-checks
/// `timer_started && timer_ms <= diff_ms`, applies `CombatResurrectionTracker::update_like_cpp`
/// (preserving C++ verbatim when `player_count == 0`: `timer_ms = 0`, `timer_started = true`,
/// wrapping `u8` increment), syncs `combat_res_charges`, and returns `(map_id, instance_id,
/// in_combat_res_count, combat_res_charge_recovery)`.
#[must_use]
pub fn instance_script_grant_due_combat_resurrections_like_cpp(
    diff_ms: u32,
    due_with_player_counts: &[(u16, u32, u32)],
) -> Vec<(u16, u32, u8, u32)> {
    if diff_ms == 0 || due_with_player_counts.is_empty() {
        return Vec::new();
    }
    let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return Vec::new();
    };
    let mut granted = Vec::new();
    for &(map_id, instance_id, player_count) in due_with_player_counts {
        let Some(script) = reg.get_mut(&(map_id, instance_id)) else {
            continue;
        };
        if !script.combat_resurrections.timer_started()
            || script.combat_resurrections.timer_ms() > diff_ms
        {
            continue;
        }
        if let Some(wow_instances::CombatResurrectionEvent::GainCharge {
            in_combat_res_count,
            combat_res_charge_recovery,
        }) = script
            .combat_resurrections
            .update_like_cpp(diff_ms, player_count)
        {
            script.combat_res_charges = in_combat_res_count;
            granted.push((
                map_id,
                instance_id,
                in_combat_res_count,
                combat_res_charge_recovery,
            ));
        }
    }
    granted
}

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
    reg.get(&(map_id, instance_id)).map_or(
        0,
        InstanceScriptStateLikeCpp::completed_encounters_mask_like_cpp,
    )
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
#[path = "../unit_tests/instance_script.rs"]
mod tests;
