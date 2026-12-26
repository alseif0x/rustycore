// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI action output types and event context (`SmartScript::ProcessAction`).

use std::fmt;
use std::sync::Arc;

use wow_core::{ObjectGuid, Position};

use super::types::{SmartReactState, SmartTargetType};

/// Read-only `CONDITION_SOURCE_TYPE_SMART_EVENT` predicate callback supplied by the world host
/// (`SmartScript.cpp:258, 2546`), keeping `wow-ai` free of a `wow-conditions` crate edge.
pub trait SmartEventConditionEvaluatorLikeCpp: Send + Sync {
    fn meets_smart_event_condition(
        &self,
        entry_or_guid: i64,
        event_id: u32,
        source_type: u32,
        invoker: Option<ObjectGuid>,
    ) -> bool;
}

/// Cloneable, `Debug`-friendly handle wrapping a [`SmartEventConditionEvaluatorLikeCpp`].
#[derive(Clone)]
pub struct SmartEventConditionFilterLikeCpp(pub Arc<dyn SmartEventConditionEvaluatorLikeCpp>);

impl fmt::Debug for SmartEventConditionFilterLikeCpp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SmartEventConditionFilterLikeCpp(..)")
    }
}

impl SmartEventConditionFilterLikeCpp {
    #[must_use]
    pub fn meets(
        &self,
        entry_or_guid: i64,
        event_id: u32,
        source_type: u32,
        invoker: Option<ObjectGuid>,
    ) -> bool {
        self.0
            .meets_smart_event_condition(entry_or_guid, event_id, source_type, invoker)
    }
}

/// Target selector carried on every emitted [`SmartActionOutput`].
#[derive(Clone, Debug, PartialEq)]
pub struct SmartTargetSpec {
    pub target_type: SmartTargetType,
    pub params: [u32; 4],
    pub position: Position,
    pub invoker: Option<ObjectGuid>,
    pub stored: Vec<ObjectGuid>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FlagMutationOp {
    Set,
    Add,
    Remove,
}

/// Nearby friendly unit snapshot for `SMART_EVENT_FRIENDLY_HEALTH_PCT` (`74`),
/// `SMART_EVENT_FRIENDLY_IS_CC` (`15`), and `SMART_EVENT_FRIENDLY_MISSING_BUFF` (`16`).
#[derive(Clone, Debug, PartialEq)]
pub struct SmartNearbyFriendlyUnitSnapshot {
    pub guid: ObjectGuid,
    pub distance: f32,
    pub health_pct: u32,
    pub in_combat: bool,
    pub is_cc: bool,
    pub active_auras: Vec<u32>,
}

/// Nearby creature or GameObject snapshot for `SMART_EVENT_DISTANCE_CREATURE` (`75`)
/// and `SMART_EVENT_DISTANCE_GAMEOBJECT` (`76`).
#[derive(Clone, Debug, Copy, PartialEq)]
pub struct SmartNearbyObjectSnapshot {
    pub guid: ObjectGuid,
    pub entry: u32,
    pub spawn_id: u64,
    pub distance: f32,
}

/// Snapshot of world/combat context passed into SmartAI event evaluation.
#[derive(Clone, Debug, Default)]
pub struct SmartEventContext {
    pub invoker: Option<ObjectGuid>,
    pub var0: u32,
    pub var1: u32,
    pub string_param: Option<String>,
    pub health_pct: Option<u32>,
    pub mana_pct: Option<u32>,
    pub target_health_pct: Option<u32>,
    pub distance: Option<f32>,
    pub difficulty_id: u32,
    pub is_player_invoker: bool,
    pub is_charmed: bool,
    pub active_auras: Vec<u32>,
    /// Owner's active aura stack counts `(spell_id, stacks)` for `SMART_EVENT_HAS_AURA` (`23`).
    pub active_aura_stacks: Vec<(u32, u32)>,
    /// Victim's active non-melee cast spell ID (`Some(0)` if non-generic cast, `Some(id)` for generic).
    pub target_casting_spell_id: Option<u32>,
    /// Victim's active aura stack counts `(spell_id, stacks)` for `SMART_EVENT_TARGET_BUFFED` (`24`).
    pub target_aura_stacks: Vec<(u32, u32)>,
    /// Lazily populated only when script rows contain `FriendlyHealthPct`/`FriendlyIsCc`/`FriendlyMissingBuff`.
    pub nearby_friendly_units: Vec<SmartNearbyFriendlyUnitSnapshot>,
    /// Lazily populated only when script rows contain `DistanceCreature`.
    pub nearby_creatures: Vec<SmartNearbyObjectSnapshot>,
    /// Lazily populated only when script rows contain `DistanceGameObject`.
    pub nearby_gameobjects: Vec<SmartNearbyObjectSnapshot>,
    /// Optional `CONDITION_SOURCE_TYPE_SMART_EVENT` predicate (`SmartScript.cpp:258, 2546`).
    pub condition_filter: Option<SmartEventConditionFilterLikeCpp>,
}

/// Typed world/entity effect emitted by [`SmartScriptRuntime`] for host execution.
#[derive(Clone, Debug, PartialEq)]
pub enum SmartActionOutput {
    Talk {
        group_id: u32,
        duration_ms: u32,
        use_talk_target: bool,
        simple: bool,
        target: SmartTargetSpec,
    },
    Cast {
        spell_id: u32,
        cast_flags: u32,
        triggered_flags: u32,
        self_cast: bool,
        invoker_cast: bool,
        target: SmartTargetSpec,
    },
    SummonCreature {
        entry: u32,
        summon_type: u32,
        duration_ms: u32,
        attack_invoker: bool,
        flags: u32,
        target: SmartTargetSpec,
    },
    SummonGo {
        entry: u32,
        despawn_secs: u32,
        target: SmartTargetSpec,
    },
    ForceDespawn {
        delay_ms: u32,
        respawn_secs: u32,
        target: SmartTargetSpec,
    },
    FleeForAssist {
        with_emote: bool,
    },
    CallForHelp {
        radius: f32,
        with_emote: bool,
    },
    Evade {
        to_respawn_pos: bool,
    },
    Die {
        target: SmartTargetSpec,
    },
    KillUnit {
        target: SmartTargetSpec,
    },
    SetFaction {
        faction_id: u32,
        target: SmartTargetSpec,
    },
    SetReactState {
        state: SmartReactState,
    },
    SetEmoteState {
        emote_id: u32,
        target: SmartTargetSpec,
    },
    PlayEmote {
        emote_id: u32,
        target: SmartTargetSpec,
    },
    PlaySound {
        sound_id: u32,
        only_self: bool,
        target: SmartTargetSpec,
    },
    Morph {
        entry: u32,
        model_id: u32,
    },
    Mount {
        entry: u32,
        model_id: u32,
    },
    SetSheath {
        sheath: u32,
    },
    SetNpcFlags {
        op: FlagMutationOp,
        flags: u32,
        target: SmartTargetSpec,
    },
    SetUnitFieldBytes1 {
        apply: bool,
        bytes: u32,
        target: SmartTargetSpec,
    },
    OfferQuest {
        quest_id: u32,
        direct_add: bool,
        target: SmartTargetSpec,
    },
    FailQuest {
        quest_id: u32,
        target: SmartTargetSpec,
    },
    CallAreaExploredOrEventHappens {
        quest_id: u32,
        group: bool,
        target: SmartTargetSpec,
    },
    CallKilledMonster {
        creature_entry: u32,
        target: SmartTargetSpec,
    },
    AddItem {
        item_id: u32,
        count: u32,
        target: SmartTargetSpec,
    },
    RemoveItem {
        item_id: u32,
        count: u32,
        target: SmartTargetSpec,
    },
    RemoveAurasFromSpell {
        spell_id: u32,
        charges: u32,
        target: SmartTargetSpec,
    },
    InterruptSpell {
        with_delayed: bool,
        spell_id: u32,
        with_instant: bool,
        target: SmartTargetSpec,
    },
    MoveToPos {
        point_id: u32,
        position: Position,
        transport: bool,
        disable_pathfinding: bool,
    },
    SetHomePos {
        target: SmartTargetSpec,
    },
    SetRun {
        run: bool,
    },
    SetRoot {
        root: bool,
    },
    SetVisibility {
        visible: bool,
    },
    SetHealthPct {
        percent: u32,
        target: SmartTargetSpec,
    },
    SetData {
        field: u32,
        data: u32,
        target: SmartTargetSpec,
    },
    SetInstData {
        field: u32,
        data: u32,
        is_boss_state: bool,
    },
    Teleport {
        map_id: u32,
        position: Position,
        target: SmartTargetSpec,
    },
    CloseGossip,
    SendGossipMenu {
        menu_id: u32,
        option_id: u32,
        target: SmartTargetSpec,
    },
    WpStart {
        run: bool,
        path_id: u32,
        repeat: bool,
        quest_id: u32,
        despawn_time_ms: u32,
        react_state: u32,
    },
    WpPause {
        duration_ms: u32,
    },
    WpStop {
        despawn_time_ms: u32,
        quest_id: u32,
        fail_quest: bool,
    },
    WpResume,
    PlayAnimKit {
        anim_kit_id: u32,
        kit_type: u32,
        target: SmartTargetSpec,
    },
    ActivateGObject {
        target: SmartTargetSpec,
    },
    ResetGObject {
        target: SmartTargetSpec,
    },
    AttackStart {
        target: SmartTargetSpec,
    },
    AttackStop,
    CombatStop,
    SetInCombatWithZone,
    AddThreat {
        add: i32,
        target: SmartTargetSpec,
    },
    GameEventControl {
        event_id: u32,
        start: bool,
    },
    DoAction {
        action_id: u32,
        target: SmartTargetSpec,
    },
    SetDisableGravity {
        disable: bool,
    },
    SetPower {
        power_type: u32,
        amount: u32,
        target: SmartTargetSpec,
    },
    AddPower {
        power_type: u32,
        amount: u32,
        target: SmartTargetSpec,
    },
    RemovePower {
        power_type: u32,
        amount: u32,
        target: SmartTargetSpec,
    },
    CallScriptReset,
    ThreatSinglePct {
        delta_pct: i32,
        target: SmartTargetSpec,
    },
    ThreatAllPct {
        delta_pct: i32,
    },
    SetActive {
        active: bool,
    },
    SetOrientation {
        orientation: Option<f32>,
    },
    JumpToPos {
        position: Position,
        speed_xy: u32,
        speed_z: u32,
    },
    GoSetLootState {
        state: u8,
        target: SmartTargetSpec,
    },
    GoSetGoState {
        state: u8,
        target: SmartTargetSpec,
    },
    SetCorpseDelay {
        timer: u32,
        ignore_decay_ratio: bool,
    },
    SetHover {
        enable: bool,
    },
    SetImmunePc {
        immune: bool,
    },
    SetImmuneNpc {
        immune: bool,
    },
    SetUninteractible {
        uninteractible: bool,
    },
    SetIngamePhaseId {
        phase_id: u32,
        apply: bool,
        target: SmartTargetSpec,
    },
    PlayMovie {
        movie_id: u32,
        target: SmartTargetSpec,
    },
    EnableTempGObj {
        duration: u32,
        target: SmartTargetSpec,
    },
    SetMovementSpeed {
        move_type: u32,
        speed: f32,
        target: SmartTargetSpec,
    },
    PlaySpellVisualKit {
        kit_id: i32,
        kit_type: i32,
        duration: u32,
        target: SmartTargetSpec,
    },
    OverrideWeather {
        zone_id: u32,
        weather_id: u32,
        intensity: f32,
    },
    SetInstData64 {
        field: u32,
        target: SmartTargetSpec,
    },
    SendTargetToTarget {
        id: u32,
        target: SmartTargetSpec,
    },
    SetHealthRegen {
        enabled: bool,
        target: SmartTargetSpec,
    },
    RespawnBySpawnId {
        spawn_type: u32,
        spawn_id: u32,
    },
    PlayCinematic {
        cinematic_id: u32,
        target: SmartTargetSpec,
    },
    OverrideLight {
        zone_id: u32,
        area_light_id: u32,
        override_light_id: u32,
        transition_ms: u32,
    },
    MoveOffset {
        point_id: u32,
        offset: [f32; 3],
        while_charmed: bool,
        target: SmartTargetSpec,
    },
    RandomMove {
        distance: u32,
        target: SmartTargetSpec,
    },
    PauseMovement {
        movement_slot: u32,
        pause_timer_ms: u32,
        force: bool,
        target: SmartTargetSpec,
    },
    SetRangedMovement {
        distance: u32,
        angle_deg: u32,
        target: SmartTargetSpec,
    },
    Equip {
        entry: i8,
        mask: u32,
        slots: [u32; 3],
        target: SmartTargetSpec,
    },
    LoadEquipment {
        id: i8,
        force: bool,
        target: SmartTargetSpec,
    },
    SetIngamePhaseGroup {
        phase_group_id: u32,
        apply: bool,
        target: SmartTargetSpec,
    },
    CrossCast {
        spell_id: u32,
        cast_flags: u32,
        caster_target: SmartTargetSpec,
        target: SmartTargetSpec,
    },
    TriggerGameEvent {
        event_id: u32,
        use_sai_target_as_source: bool,
        target: SmartTargetSpec,
    },
    StartClosestWaypoint {
        path_ids: [u32; 7],
        target: SmartTargetSpec,
    },
    ActivateTaxi {
        taxi_path_id: u32,
        target: SmartTargetSpec,
    },
    UpdateTemplate {
        entry: u32,
        update_level: bool,
        target: SmartTargetSpec,
    },
    SpawnSpawnGroup {
        group_id: u32,
        spawn_flags: u32,
    },
    DespawnSpawnGroup {
        group_id: u32,
        spawn_flags: u32,
    },
    Follow {
        dist: u32,
        angle: u32,
        entry: u32,
        credit: u32,
        credit_type: u32,
        target: SmartTargetSpec,
    },
    SummonCreatureGroup {
        group: u8,
        attack_invoker: bool,
        invoker: Option<ObjectGuid>,
    },
    ScenePlay {
        scene_id: u32,
        target: SmartTargetSpec,
    },
    SceneCancel {
        scene_id: u32,
        target: SmartTargetSpec,
    },
    CreateConversation {
        conversation_id: u32,
        target: SmartTargetSpec,
    },
    BecomePersonalCloneForPlayer {
        summon_type: u32,
        duration_ms: u32,
        entry_or_guid: i64,
        event_id: u32,
        target: SmartTargetSpec,
        position: Position,
        invoker: Option<ObjectGuid>,
    },
    UnhandledAction {
        action_type: u8,
        params: [u32; 7],
        target: SmartTargetSpec,
    },
}
