// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Deferred lock-free side-effect actions emitted by all 7 non-spell C++
//! world-script categories (`CreatureScript`, `GameObjectScript`,
//! `AreaTriggerScript`, `ConditionScript`, `ConversationScript`,
//! `AchievementCriteriaScript`, and `PlayerScript`).

use wow_core::{ObjectGuid, Position};

/// Deferred world-script side effect applied strictly outside nested locks.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldScriptActionLikeCpp {
    CastSpell {
        caster: ObjectGuid,
        target: ObjectGuid,
        spell_id: u32,
        dest: Option<Position>,
        triggered: bool,
        bp0: Option<i32>,
        original_caster: Option<ObjectGuid>,
    },
    RemoveAura {
        target: ObjectGuid,
        spell_id: u32,
        caster_filter: Option<ObjectGuid>,
    },
    Talk {
        speaker: ObjectGuid,
        text_id: u8,
        target: Option<ObjectGuid>,
    },
    SayText {
        speaker: ObjectGuid,
        text: String,
        chat_type: u8,
    },
    SummonCreature {
        summoner: ObjectGuid,
        entry: u32,
        position: Position,
        despawn_ms: u32,
        summon_type: u8,
    },
    DespawnSelf {
        delay_ms: u32,
    },
    DespawnTarget {
        target: ObjectGuid,
        delay_ms: u32,
    },
    SetFaction {
        target: ObjectGuid,
        faction_id: u32,
    },
    SetUnitFlags {
        target: ObjectGuid,
        flags: u32,
    },
    RemoveUnitFlags {
        target: ObjectGuid,
        flags: u32,
    },
    SetNpcFlags {
        target: ObjectGuid,
        flags: u32,
    },
    SetReactState {
        target: ObjectGuid,
        react_state: u8,
    },
    SetWalk {
        target: ObjectGuid,
        walk: bool,
    },
    MovePoint {
        target: ObjectGuid,
        point_id: u32,
        destination: Position,
    },
    StartWaypoint {
        target: ObjectGuid,
        path_id: u32,
        repeat: bool,
    },
    MoveFollow {
        target: ObjectGuid,
        follow_target: ObjectGuid,
        distance: f32,
        angle: f32,
    },
    StartAttack {
        attacker: ObjectGuid,
        victim: ObjectGuid,
    },
    CombatStop {
        target: ObjectGuid,
    },
    EnterEvadeMode {
        target: ObjectGuid,
    },
    SetData {
        target: ObjectGuid,
        id: u32,
        value: u32,
    },
    SetGuidData {
        target: ObjectGuid,
        id: u32,
        guid: ObjectGuid,
    },
    DoAction {
        target: ObjectGuid,
        action_id: i32,
    },
    KillCredit {
        player: ObjectGuid,
        creature_entry: u32,
    },
    AreaExploredOrEventHappens {
        player: ObjectGuid,
        quest_id: u32,
    },
    CompleteQuest {
        player: ObjectGuid,
        quest_id: u32,
    },
    FailQuest {
        player: ObjectGuid,
        quest_id: u32,
    },
    AddItem {
        player: ObjectGuid,
        item_id: u32,
        count: u32,
    },
    RemoveItem {
        player: ObjectGuid,
        item_id: u32,
        count: u32,
    },
    TeleportPlayer {
        player: ObjectGuid,
        map_id: u16,
        destination: Position,
    },
    SendGossipMenu {
        player: ObjectGuid,
        text_id: u32,
        sender: ObjectGuid,
    },
    AddGossipItem {
        player: ObjectGuid,
        icon: u8,
        text: String,
        sender: u32,
        action: u32,
    },
    CloseGossipMenu {
        player: ObjectGuid,
    },
    SetGoState {
        go_guid: ObjectGuid,
        state: i8,
    },
    UseGameObject {
        go_guid: ObjectGuid,
        user: Option<ObjectGuid>,
    },
    SpawnGameObject {
        summoner: ObjectGuid,
        entry: u32,
        position: Position,
        despawn_secs: u32,
    },
    DespawnGameObject {
        go_guid: ObjectGuid,
        delay_secs: u32,
    },
    PlaySound {
        source: ObjectGuid,
        sound_id: u32,
        target_player: Option<ObjectGuid>,
    },
    Emote {
        target: ObjectGuid,
        emote_id: u32,
    },
    SetStandState {
        target: ObjectGuid,
        stand_state: u8,
    },
    Mount {
        target: ObjectGuid,
        display_id: u32,
    },
    Dismount {
        target: ObjectGuid,
    },
    SetDisplayId {
        target: ObjectGuid,
        display_id: u32,
    },
    SetPhaseShift {
        target: ObjectGuid,
        phase_id: u32,
        apply: bool,
    },
    StartConversation {
        player: ObjectGuid,
        conversation_entry: u32,
    },
    CompleteAchievementCriteria {
        player: ObjectGuid,
        criteria_id: u32,
    },
    ModifyReputation {
        player: ObjectGuid,
        faction_id: u32,
        delta: i32,
    },
    ScheduleEvent {
        owner: ObjectGuid,
        event_id: u32,
        delay_ms: u32,
    },
    CancelEvent {
        owner: ObjectGuid,
        event_id: u32,
    },
    SetWorldState {
        variable_id: u32,
        value: i32,
    },
    SetHpPct {
        target: ObjectGuid,
        pct: f32,
    },
    KillUnit {
        target: ObjectGuid,
    },
    ModifySpellCharge {
        target: ObjectGuid,
        spell_id: u32,
        delta: i8,
    },
    CustomNote {
        tag: &'static str,
        detail: String,
    },
}

impl WorldScriptActionLikeCpp {
    /// Build a direct unit-targeted `CastSpell` action.
    #[must_use]
    pub const fn cast_spell(
        caster: ObjectGuid,
        target: ObjectGuid,
        spell_id: u32,
        triggered: bool,
    ) -> Self {
        Self::CastSpell {
            caster,
            target,
            spell_id,
            dest: None,
            triggered,
            bp0: None,
            original_caster: None,
        }
    }

    /// Build a ground-destination `CastSpell` action.
    #[must_use]
    pub const fn cast_spell_at(
        caster: ObjectGuid,
        dest: Position,
        spell_id: u32,
        triggered: bool,
    ) -> Self {
        Self::CastSpell {
            caster,
            target: caster,
            spell_id,
            dest: Some(dest),
            triggered,
            bp0: None,
            original_caster: None,
        }
    }

    /// Build a ground-destination `CastSpell` action with explicit `BP0` and
    /// `original_caster` (e.g., Shaman `Earthquake` periodic ticks).
    #[must_use]
    pub const fn cast_spell_at_with_bp0(
        caster: ObjectGuid,
        dest: Position,
        spell_id: u32,
        bp0: i32,
        original_caster: Option<ObjectGuid>,
    ) -> Self {
        Self::CastSpell {
            caster,
            target: caster,
            spell_id,
            dest: Some(dest),
            triggered: true,
            bp0: Some(bp0),
            original_caster,
        }
    }

    /// Build a `RemoveAura` action with an optional caster filter.
    #[must_use]
    pub const fn remove_aura(
        target: ObjectGuid,
        spell_id: u32,
        caster_filter: Option<ObjectGuid>,
    ) -> Self {
        Self::RemoveAura {
            target,
            spell_id,
            caster_filter,
        }
    }
}
