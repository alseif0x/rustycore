// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI types, enums, and script store anchored in TrinityCore 3.4.3
//! `src/server/game/AI/SmartScripts/SmartScriptMgr.h`.

use std::collections::HashMap;

/// C++ `SmartScriptType` (`SmartScriptMgr.h:1447-1463`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SmartScriptType {
    Creature = 0,
    GameObject = 1,
    AreaTrigger = 2,
    Event = 3,
    Gossip = 4,
    Quest = 5,
    Spell = 6,
    Transport = 7,
    Instance = 8,
    TimedActionList = 9,
    Scene = 10,
    AreaTriggerEntity = 11,
    AreaTriggerEntityCustom = 12,
}

impl SmartScriptType {
    #[must_use]
    pub const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Creature),
            1 => Some(Self::GameObject),
            2 => Some(Self::AreaTrigger),
            3 => Some(Self::Event),
            4 => Some(Self::Gossip),
            5 => Some(Self::Quest),
            6 => Some(Self::Spell),
            7 => Some(Self::Transport),
            8 => Some(Self::Instance),
            9 => Some(Self::TimedActionList),
            10 => Some(Self::Scene),
            11 => Some(Self::AreaTriggerEntity),
            12 => Some(Self::AreaTriggerEntityCustom),
            _ => None,
        }
    }
}

/// C++ `SMART_EVENT_FLAGS` (`SmartScriptMgr.h:1590-1603`).
pub mod smart_event_flags {
    pub const NOT_REPEATABLE: u32 = 0x001;
    pub const DIFFICULTY_0: u32 = 0x002;
    pub const DIFFICULTY_1: u32 = 0x004;
    pub const DIFFICULTY_2: u32 = 0x008;
    pub const DIFFICULTY_3: u32 = 0x010;
    pub const DEBUG_ONLY: u32 = 0x080;
    pub const DONT_RESET: u32 = 0x100;
    pub const WHILE_CHARMED: u32 = 0x200;
}

/// C++ `SMART_EVENT` (`SmartScriptMgr.h:101-193`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SmartEventType {
    UpdateIc = 0,
    UpdateOoc = 1,
    HealthPct = 2,
    ManaPct = 3,
    Aggro = 4,
    Kill = 5,
    Death = 6,
    Evade = 7,
    SpellHit = 8,
    Range = 9,
    OocLos = 10,
    Respawn = 11,
    TargetHealthPct = 12,
    VictimCasting = 13,
    FriendlyHealth = 14,
    FriendlyIsCc = 15,
    FriendlyMissingBuff = 16,
    SummonedUnit = 17,
    TargetManaPct = 18,
    AcceptedQuest = 19,
    RewardQuest = 20,
    ReachedHome = 21,
    ReceiveEmote = 22,
    HasAura = 23,
    TargetBuffed = 24,
    Reset = 25,
    IcLos = 26,
    PassengerBoarded = 27,
    PassengerRemoved = 28,
    Charmed = 29,
    CharmedTarget = 30,
    SpellHitTarget = 31,
    Damaged = 32,
    DamagedTarget = 33,
    MovementInform = 34,
    SummonDespawned = 35,
    CorpseRemoved = 36,
    AiInit = 37,
    DataSet = 38,
    WaypointStart = 39,
    WaypointReached = 40,
    TransportAddPlayer = 41,
    TransportAddCreature = 42,
    TransportRemovePlayer = 43,
    TransportRelocate = 44,
    InstancePlayerEnter = 45,
    AreaTriggerOnTrigger = 46,
    QuestAccepted = 47,
    QuestObjCompletion = 48,
    QuestCompletion = 49,
    QuestRewarded = 50,
    QuestFail = 51,
    TextOver = 52,
    ReceiveHeal = 53,
    JustSummoned = 54,
    WaypointPaused = 55,
    WaypointResumed = 56,
    WaypointStopped = 57,
    WaypointEnded = 58,
    TimedEventTriggered = 59,
    Update = 60,
    Link = 61,
    GossipSelect = 62,
    JustCreated = 63,
    GossipHello = 64,
    FollowCompleted = 65,
    EventPhaseChange = 66,
    IsBehindTarget = 67,
    GameEventStart = 68,
    GameEventEnd = 69,
    GoLootStateChanged = 70,
    GoEventInform = 71,
    ActionDone = 72,
    OnSpellClick = 73,
    FriendlyHealthPct = 74,
    DistanceCreature = 75,
    DistanceGameObject = 76,
    CounterSet = 77,
    SceneStart = 78,
    SceneTrigger = 79,
    SceneCancel = 80,
    SceneComplete = 81,
    SummonedUnitDies = 82,
    OnSpellCast = 83,
    OnSpellFailed = 84,
    OnSpellStart = 85,
    OnDespawn = 86,
    SendEventTrigger = 87,
}

impl SmartEventType {
    #[must_use]
    pub const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::UpdateIc),
            1 => Some(Self::UpdateOoc),
            2 => Some(Self::HealthPct),
            3 => Some(Self::ManaPct),
            4 => Some(Self::Aggro),
            5 => Some(Self::Kill),
            6 => Some(Self::Death),
            7 => Some(Self::Evade),
            8 => Some(Self::SpellHit),
            9 => Some(Self::Range),
            10 => Some(Self::OocLos),
            11 => Some(Self::Respawn),
            12 => Some(Self::TargetHealthPct),
            13 => Some(Self::VictimCasting),
            14 => Some(Self::FriendlyHealth),
            15 => Some(Self::FriendlyIsCc),
            16 => Some(Self::FriendlyMissingBuff),
            17 => Some(Self::SummonedUnit),
            18 => Some(Self::TargetManaPct),
            19 => Some(Self::AcceptedQuest),
            20 => Some(Self::RewardQuest),
            21 => Some(Self::ReachedHome),
            22 => Some(Self::ReceiveEmote),
            23 => Some(Self::HasAura),
            24 => Some(Self::TargetBuffed),
            25 => Some(Self::Reset),
            26 => Some(Self::IcLos),
            27 => Some(Self::PassengerBoarded),
            28 => Some(Self::PassengerRemoved),
            29 => Some(Self::Charmed),
            30 => Some(Self::CharmedTarget),
            31 => Some(Self::SpellHitTarget),
            32 => Some(Self::Damaged),
            33 => Some(Self::DamagedTarget),
            34 => Some(Self::MovementInform),
            35 => Some(Self::SummonDespawned),
            36 => Some(Self::CorpseRemoved),
            37 => Some(Self::AiInit),
            38 => Some(Self::DataSet),
            39 => Some(Self::WaypointStart),
            40 => Some(Self::WaypointReached),
            41 => Some(Self::TransportAddPlayer),
            42 => Some(Self::TransportAddCreature),
            43 => Some(Self::TransportRemovePlayer),
            44 => Some(Self::TransportRelocate),
            45 => Some(Self::InstancePlayerEnter),
            46 => Some(Self::AreaTriggerOnTrigger),
            47 => Some(Self::QuestAccepted),
            48 => Some(Self::QuestObjCompletion),
            49 => Some(Self::QuestCompletion),
            50 => Some(Self::QuestRewarded),
            51 => Some(Self::QuestFail),
            52 => Some(Self::TextOver),
            53 => Some(Self::ReceiveHeal),
            54 => Some(Self::JustSummoned),
            55 => Some(Self::WaypointPaused),
            56 => Some(Self::WaypointResumed),
            57 => Some(Self::WaypointStopped),
            58 => Some(Self::WaypointEnded),
            59 => Some(Self::TimedEventTriggered),
            60 => Some(Self::Update),
            61 => Some(Self::Link),
            62 => Some(Self::GossipSelect),
            63 => Some(Self::JustCreated),
            64 => Some(Self::GossipHello),
            65 => Some(Self::FollowCompleted),
            66 => Some(Self::EventPhaseChange),
            67 => Some(Self::IsBehindTarget),
            68 => Some(Self::GameEventStart),
            69 => Some(Self::GameEventEnd),
            70 => Some(Self::GoLootStateChanged),
            71 => Some(Self::GoEventInform),
            72 => Some(Self::ActionDone),
            73 => Some(Self::OnSpellClick),
            74 => Some(Self::FriendlyHealthPct),
            75 => Some(Self::DistanceCreature),
            76 => Some(Self::DistanceGameObject),
            77 => Some(Self::CounterSet),
            78 => Some(Self::SceneStart),
            79 => Some(Self::SceneTrigger),
            80 => Some(Self::SceneCancel),
            81 => Some(Self::SceneComplete),
            82 => Some(Self::SummonedUnitDies),
            83 => Some(Self::OnSpellCast),
            84 => Some(Self::OnSpellFailed),
            85 => Some(Self::OnSpellStart),
            86 => Some(Self::OnDespawn),
            87 => Some(Self::SendEventTrigger),
            _ => None,
        }
    }
}

/// C++ `SMART_ACTION` (`SmartScriptMgr.h:458-613`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SmartActionType {
    None = 0,
    Talk = 1,
    SetFaction = 2,
    MorphToEntryOrModel = 3,
    Sound = 4,
    PlayEmote = 5,
    FailQuest = 6,
    OfferQuest = 7,
    SetReactState = 8,
    ActivateGObject = 9,
    RandomEmote = 10,
    Cast = 11,
    SummonCreature = 12,
    ThreatSinglePct = 13,
    ThreatAllPct = 14,
    CallAreaExploredOrEventHappens = 15,
    SetIngamePhaseGroup = 16,
    SetEmoteState = 17,
    AutoAttack = 20,
    AllowCombatMovement = 21,
    SetEventPhase = 22,
    IncEventPhase = 23,
    Evade = 24,
    FleeForAssist = 25,
    CallGroupEventHappens = 26,
    CombatStop = 27,
    RemoveAurasFromSpell = 28,
    Follow = 29,
    RandomPhase = 30,
    RandomPhaseRange = 31,
    ResetGObject = 32,
    CallKilledMonster = 33,
    SetInstData = 34,
    SetInstData64 = 35,
    UpdateTemplate = 36,
    Die = 37,
    SetInCombatWithZone = 38,
    CallForHelp = 39,
    SetSheath = 40,
    ForceDespawn = 41,
    SetInvincibilityHpLevel = 42,
    MountToEntryOrModel = 43,
    SetIngamePhaseId = 44,
    SetData = 45,
    AttackStop = 46,
    SetVisibility = 47,
    SetActive = 48,
    AttackStart = 49,
    SummonGo = 50,
    KillUnit = 51,
    ActivateTaxi = 52,
    WpStart = 53,
    WpPause = 54,
    WpStop = 55,
    AddItem = 56,
    RemoveItem = 57,
    SetRun = 59,
    SetDisableGravity = 60,
    Teleport = 62,
    SetCounter = 63,
    StoreTargetList = 64,
    WpResume = 65,
    SetOrientation = 66,
    CreateTimedEvent = 67,
    PlayMovie = 68,
    MoveToPos = 69,
    EnableTempGObj = 70,
    Equip = 71,
    CloseGossip = 72,
    TriggerTimedEvent = 73,
    RemoveTimedEvent = 74,
    CallScriptReset = 78,
    SetRangedMovement = 79,
    CallTimedActionList = 80,
    SetNpcFlag = 81,
    AddNpcFlag = 82,
    RemoveNpcFlag = 83,
    SimpleTalk = 84,
    SelfCast = 85,
    CrossCast = 86,
    CallRandomTimedActionList = 87,
    CallRandomRangeTimedActionList = 88,
    RandomMove = 89,
    SetUnitFieldBytes1 = 90,
    RemoveUnitFieldBytes1 = 91,
    InterruptSpell = 92,
    JumpToPos = 97,
    SendGossipMenu = 98,
    GoSetLootState = 99,
    SendTargetToTarget = 100,
    SetHomePos = 101,
    SetHealthRegen = 102,
    SetRoot = 103,
    SummonCreatureGroup = 107,
    SetPower = 108,
    AddPower = 109,
    RemovePower = 110,
    GameEventStop = 111,
    GameEventStart = 112,
    StartClosestWaypoint = 113,
    MoveOffset = 114,
    RandomSound = 115,
    SetCorpseDelay = 116,
    DisableEvade = 117,
    GoSetGoState = 118,
    AddThreat = 123,
    LoadEquipment = 124,
    TriggerRandomTimedEvent = 125,
    PauseMovement = 127,
    PlayAnimKit = 128,
    ScenePlay = 129,
    SceneCancel = 130,
    SpawnSpawnGroup = 131,
    DespawnSpawnGroup = 132,
    RespawnBySpawnId = 133,
    InvokerCast = 134,
    PlayCinematic = 135,
    SetMovementSpeed = 136,
    PlaySpellVisualKit = 137,
    OverrideLight = 138,
    OverrideWeather = 139,
    SetHover = 141,
    SetHealthPct = 142,
    CreateConversation = 143,
    SetImmunePc = 144,
    SetImmuneNpc = 145,
    SetUninteractible = 146,
    ActivateGameObject = 147,
    AddToStoredTargetList = 148,
    BecomePersonalCloneForPlayer = 149,
    TriggerGameEvent = 150,
    DoAction = 151,
}

impl SmartActionType {
    #[must_use]
    pub const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::Talk),
            2 => Some(Self::SetFaction),
            3 => Some(Self::MorphToEntryOrModel),
            4 => Some(Self::Sound),
            5 => Some(Self::PlayEmote),
            6 => Some(Self::FailQuest),
            7 => Some(Self::OfferQuest),
            8 => Some(Self::SetReactState),
            9 => Some(Self::ActivateGObject),
            10 => Some(Self::RandomEmote),
            11 => Some(Self::Cast),
            12 => Some(Self::SummonCreature),
            13 => Some(Self::ThreatSinglePct),
            14 => Some(Self::ThreatAllPct),
            15 => Some(Self::CallAreaExploredOrEventHappens),
            16 => Some(Self::SetIngamePhaseGroup),
            17 => Some(Self::SetEmoteState),
            20 => Some(Self::AutoAttack),
            21 => Some(Self::AllowCombatMovement),
            22 => Some(Self::SetEventPhase),
            23 => Some(Self::IncEventPhase),
            24 => Some(Self::Evade),
            25 => Some(Self::FleeForAssist),
            26 => Some(Self::CallGroupEventHappens),
            27 => Some(Self::CombatStop),
            28 => Some(Self::RemoveAurasFromSpell),
            29 => Some(Self::Follow),
            30 => Some(Self::RandomPhase),
            31 => Some(Self::RandomPhaseRange),
            32 => Some(Self::ResetGObject),
            33 => Some(Self::CallKilledMonster),
            34 => Some(Self::SetInstData),
            35 => Some(Self::SetInstData64),
            36 => Some(Self::UpdateTemplate),
            37 => Some(Self::Die),
            38 => Some(Self::SetInCombatWithZone),
            39 => Some(Self::CallForHelp),
            40 => Some(Self::SetSheath),
            41 => Some(Self::ForceDespawn),
            42 => Some(Self::SetInvincibilityHpLevel),
            43 => Some(Self::MountToEntryOrModel),
            44 => Some(Self::SetIngamePhaseId),
            45 => Some(Self::SetData),
            46 => Some(Self::AttackStop),
            47 => Some(Self::SetVisibility),
            48 => Some(Self::SetActive),
            49 => Some(Self::AttackStart),
            50 => Some(Self::SummonGo),
            51 => Some(Self::KillUnit),
            52 => Some(Self::ActivateTaxi),
            53 => Some(Self::WpStart),
            54 => Some(Self::WpPause),
            55 => Some(Self::WpStop),
            56 => Some(Self::AddItem),
            57 => Some(Self::RemoveItem),
            59 => Some(Self::SetRun),
            60 => Some(Self::SetDisableGravity),
            62 => Some(Self::Teleport),
            63 => Some(Self::SetCounter),
            64 => Some(Self::StoreTargetList),
            65 => Some(Self::WpResume),
            66 => Some(Self::SetOrientation),
            67 => Some(Self::CreateTimedEvent),
            68 => Some(Self::PlayMovie),
            69 => Some(Self::MoveToPos),
            70 => Some(Self::EnableTempGObj),
            71 => Some(Self::Equip),
            72 => Some(Self::CloseGossip),
            73 => Some(Self::TriggerTimedEvent),
            74 => Some(Self::RemoveTimedEvent),
            78 => Some(Self::CallScriptReset),
            79 => Some(Self::SetRangedMovement),
            80 => Some(Self::CallTimedActionList),
            81 => Some(Self::SetNpcFlag),
            82 => Some(Self::AddNpcFlag),
            83 => Some(Self::RemoveNpcFlag),
            84 => Some(Self::SimpleTalk),
            85 => Some(Self::SelfCast),
            86 => Some(Self::CrossCast),
            87 => Some(Self::CallRandomTimedActionList),
            88 => Some(Self::CallRandomRangeTimedActionList),
            89 => Some(Self::RandomMove),
            90 => Some(Self::SetUnitFieldBytes1),
            91 => Some(Self::RemoveUnitFieldBytes1),
            92 => Some(Self::InterruptSpell),
            97 => Some(Self::JumpToPos),
            98 => Some(Self::SendGossipMenu),
            99 => Some(Self::GoSetLootState),
            100 => Some(Self::SendTargetToTarget),
            101 => Some(Self::SetHomePos),
            102 => Some(Self::SetHealthRegen),
            103 => Some(Self::SetRoot),
            107 => Some(Self::SummonCreatureGroup),
            108 => Some(Self::SetPower),
            109 => Some(Self::AddPower),
            110 => Some(Self::RemovePower),
            111 => Some(Self::GameEventStop),
            112 => Some(Self::GameEventStart),
            113 => Some(Self::StartClosestWaypoint),
            114 => Some(Self::MoveOffset),
            115 => Some(Self::RandomSound),
            116 => Some(Self::SetCorpseDelay),
            117 => Some(Self::DisableEvade),
            118 => Some(Self::GoSetGoState),
            123 => Some(Self::AddThreat),
            124 => Some(Self::LoadEquipment),
            125 => Some(Self::TriggerRandomTimedEvent),
            127 => Some(Self::PauseMovement),
            128 => Some(Self::PlayAnimKit),
            129 => Some(Self::ScenePlay),
            130 => Some(Self::SceneCancel),
            131 => Some(Self::SpawnSpawnGroup),
            132 => Some(Self::DespawnSpawnGroup),
            133 => Some(Self::RespawnBySpawnId),
            134 => Some(Self::InvokerCast),
            135 => Some(Self::PlayCinematic),
            136 => Some(Self::SetMovementSpeed),
            137 => Some(Self::PlaySpellVisualKit),
            138 => Some(Self::OverrideLight),
            139 => Some(Self::OverrideWeather),
            141 => Some(Self::SetHover),
            142 => Some(Self::SetHealthPct),
            143 => Some(Self::CreateConversation),
            144 => Some(Self::SetImmunePc),
            145 => Some(Self::SetImmuneNpc),
            146 => Some(Self::SetUninteractible),
            147 => Some(Self::ActivateGameObject),
            148 => Some(Self::AddToStoredTargetList),
            149 => Some(Self::BecomePersonalCloneForPlayer),
            150 => Some(Self::TriggerGameEvent),
            151 => Some(Self::DoAction),
            _ => None,
        }
    }
}

/// C++ `SMARTAI_TARGETS` (`SmartScriptMgr.h:1270-1305`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SmartTargetType {
    None = 0,
    Self_ = 1,
    Victim = 2,
    HostileSecondAggro = 3,
    HostileLastAggro = 4,
    HostileRandom = 5,
    HostileRandomNotTop = 6,
    ActionInvoker = 7,
    Position = 8,
    CreatureRange = 9,
    CreatureGuid = 10,
    CreatureDistance = 11,
    Stored = 12,
    GameObjectRange = 13,
    GameObjectGuid = 14,
    GameObjectDistance = 15,
    InvokerParty = 16,
    PlayerRange = 17,
    PlayerDistance = 18,
    ClosestCreature = 19,
    ClosestGameObject = 20,
    ClosestPlayer = 21,
    ActionInvokerVehicle = 22,
    OwnerOrSummoner = 23,
    ThreatList = 24,
    ClosestEnemy = 25,
    ClosestFriendly = 26,
    LootRecipients = 27,
    Farthest = 28,
    VehiclePassenger = 29,
    ClosestUnspawnedGameObject = 30,
}

impl SmartTargetType {
    #[must_use]
    pub const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::Self_),
            2 => Some(Self::Victim),
            3 => Some(Self::HostileSecondAggro),
            4 => Some(Self::HostileLastAggro),
            5 => Some(Self::HostileRandom),
            6 => Some(Self::HostileRandomNotTop),
            7 => Some(Self::ActionInvoker),
            8 => Some(Self::Position),
            9 => Some(Self::CreatureRange),
            10 => Some(Self::CreatureGuid),
            11 => Some(Self::CreatureDistance),
            12 => Some(Self::Stored),
            13 => Some(Self::GameObjectRange),
            14 => Some(Self::GameObjectGuid),
            15 => Some(Self::GameObjectDistance),
            16 => Some(Self::InvokerParty),
            17 => Some(Self::PlayerRange),
            18 => Some(Self::PlayerDistance),
            19 => Some(Self::ClosestCreature),
            20 => Some(Self::ClosestGameObject),
            21 => Some(Self::ClosestPlayer),
            22 => Some(Self::ActionInvokerVehicle),
            23 => Some(Self::OwnerOrSummoner),
            24 => Some(Self::ThreatList),
            25 => Some(Self::ClosestEnemy),
            26 => Some(Self::ClosestFriendly),
            27 => Some(Self::LootRecipients),
            28 => Some(Self::Farthest),
            29 => Some(Self::VehiclePassenger),
            30 => Some(Self::ClosestUnspawnedGameObject),
            _ => None,
        }
    }
}

/// C++ `ReactStates` (`UnitDefines.h`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SmartReactState {
    Passive = 0,
    Defensive = 1,
    #[default]
    Aggressive = 2,
    Assist = 3,
}

impl SmartReactState {
    #[must_use]
    pub const fn from_raw(raw: u32) -> Self {
        match raw {
            0 => Self::Passive,
            1 => Self::Defensive,
            3 => Self::Assist,
            _ => Self::Aggressive,
        }
    }
}

/// Complete `smart_scripts` row (`SmartScriptHolder`, `SmartScriptMgr.h:1622-1695`).
#[derive(Clone, Debug, PartialEq)]
pub struct SmartScriptHolder {
    pub entry_or_guid: i64,
    pub source_type: SmartScriptType,
    pub event_id: u32,
    pub link: u32,
    pub difficulties: Vec<u32>,
    pub event_type: u8,
    pub event_phase_mask: u32,
    pub event_chance: u32,
    pub event_flags: u32,
    pub event_params: [u32; 5],
    pub event_param_string: String,
    pub action_type: u8,
    pub action_params: [u32; 7],
    pub target_type: u8,
    pub target_params: [u32; 4],
    pub target_x: f32,
    pub target_y: f32,
    pub target_z: f32,
    pub target_o: f32,
}

impl SmartScriptHolder {
    /// Construct a holder from decoded 32-column `world.smart_scripts` fields.
    /// Returns `None` if `source_type` is outside `SmartScriptType::from_raw`.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn from_raw_columns(
        entry_or_guid: i64,
        source_type: u8,
        event_id: u32,
        link: u32,
        difficulties: Vec<u32>,
        event_type: u8,
        event_phase_mask: u32,
        event_chance: u32,
        event_flags: u32,
        event_params: [u32; 5],
        event_param_string: String,
        action_type: u8,
        action_params: [u32; 7],
        target_type: u8,
        target_params: [u32; 4],
        target_x: f32,
        target_y: f32,
        target_z: f32,
        target_o: f32,
    ) -> Option<Self> {
        Some(Self {
            entry_or_guid,
            source_type: SmartScriptType::from_raw(source_type)?,
            event_id,
            link,
            difficulties,
            event_type,
            event_phase_mask,
            event_chance,
            event_flags,
            event_params,
            event_param_string,
            action_type,
            action_params,
            target_type,
            target_params,
            target_x,
            target_y,
            target_z,
            target_o,
        })
    }

    #[must_use]
    pub fn event(&self) -> Option<SmartEventType> {
        SmartEventType::from_raw(self.event_type)
    }

    #[must_use]
    pub fn action(&self) -> Option<SmartActionType> {
        SmartActionType::from_raw(self.action_type)
    }

    #[must_use]
    pub fn target(&self) -> Option<SmartTargetType> {
        SmartTargetType::from_raw(self.target_type)
    }
}

/// Immutable startup-loaded `smart_scripts` catalog (`SmartAIMgr::mEventMap`).
#[derive(Clone, Debug, Default)]
pub struct SmartScriptStore {
    scripts: HashMap<(i64, SmartScriptType), Vec<SmartScriptHolder>>,
    total_rows: usize,
}

impl SmartScriptStore {
    #[must_use]
    pub fn from_rows(rows: Vec<SmartScriptHolder>) -> Self {
        let total_rows = rows.len();
        let mut scripts: HashMap<(i64, SmartScriptType), Vec<SmartScriptHolder>> = HashMap::new();
        for row in rows {
            scripts
                .entry((row.entry_or_guid, row.source_type))
                .or_default()
                .push(row);
        }
        for list in scripts.values_mut() {
            list.sort_by_key(|r| (r.event_id, r.link));
        }
        Self {
            scripts,
            total_rows,
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.total_rows
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.total_rows == 0
    }

    #[must_use]
    pub fn script_count(&self) -> usize {
        self.scripts.len()
    }

    #[must_use]
    pub fn get_script(
        &self,
        entry_or_guid: i64,
        source_type: SmartScriptType,
    ) -> &[SmartScriptHolder] {
        self.scripts
            .get(&(entry_or_guid, source_type))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// C++ `SmartScript::InstallTemplate`: prefer per-spawn negative GUID script over entry template.
    #[must_use]
    pub fn get_script_for_creature(&self, entry: u32, spawn_id: u64) -> &[SmartScriptHolder] {
        if let Ok(neg_guid) = i64::try_from(spawn_id).map(|g| -g)
            && neg_guid < 0
        {
            let per_guid = self.get_script(neg_guid, SmartScriptType::Creature);
            if !per_guid.is_empty() {
                return per_guid;
            }
        }
        self.get_script(i64::from(entry), SmartScriptType::Creature)
    }

    #[must_use]
    pub fn has_script_for_creature(&self, entry: u32, spawn_id: u64) -> bool {
        !self.get_script_for_creature(entry, spawn_id).is_empty()
    }

    /// C++ `SmartScript::InstallTemplate` for GameObjects.
    #[must_use]
    pub fn get_script_for_gameobject(&self, entry: u32, spawn_id: u64) -> &[SmartScriptHolder] {
        if let Ok(neg_guid) = i64::try_from(spawn_id).map(|g| -g)
            && neg_guid < 0
        {
            let per_guid = self.get_script(neg_guid, SmartScriptType::GameObject);
            if !per_guid.is_empty() {
                return per_guid;
            }
        }
        self.get_script(i64::from(entry), SmartScriptType::GameObject)
    }

    /// C++ `SmartTrigger::OnTrigger` (`SmartAI.cpp:1120-1122`, `SMART_SCRIPT_TYPE_AREATRIGGER = 2`).
    #[must_use]
    pub fn get_script_for_areatrigger(&self, trigger_id: u32) -> &[SmartScriptHolder] {
        self.get_script(i64::from(trigger_id), SmartScriptType::AreaTrigger)
    }

    /// C++ `SmartEventTrigger::OnTrigger` (`SmartAI.cpp:1245-1248`, `SMART_SCRIPT_TYPE_EVENT = 3`).
    #[must_use]
    pub fn get_script_for_event(&self, event_id: u32) -> &[SmartScriptHolder] {
        self.get_script(i64::from(event_id), SmartScriptType::Event)
    }
}
