pub use crate::player::PlayerCollectionStateLikeCpp;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use wow_core::{ObjectGuid, Position};

use crate::{
    PlayerAchievementCriteriaRecord, PlayerAchievementRecord, PlayerActionButtonRecord,
    PlayerBattlegroundState, PlayerCinematicStateLikeCpp, PlayerCufProfile,
    PlayerCustomizationChoice, PlayerEquipmentSetsLikeCpp, PlayerGroupState,
    PlayerGroupUpdateSequenceLikeCpp, PlayerGuildState, PlayerItemModifierRuntimeStateLikeCpp,
    PlayerMailRecord, PlayerPersistentCapabilityStateLikeCpp, PlayerQuestGameplayState,
    PlayerRestState, PlayerSkillRecord, PlayerSocialState, PlayerSpellChargeRecord,
    PlayerSpellCooldownRecord, PlayerSpellRuntimeState, PlayerTalentRuntimeState, PlayerTaxiState,
    PlayerTradeStateLikeCpp, PlayerTransportState, PlayerVoidStorageItemLikeCpp,
    PlayerWorldLocalState,
};

/// C++ `ZLiquidStatus` (`MapDefines.h:27-39`).
pub const Z_LIQUID_STATUS_NO_WATER_LIKE_CPP: u32 = 0x0000_0000;
pub const Z_LIQUID_STATUS_ABOVE_WATER_LIKE_CPP: u32 = 0x0000_0001;
pub const Z_LIQUID_STATUS_WATER_WALK_LIKE_CPP: u32 = 0x0000_0002;
pub const Z_LIQUID_STATUS_IN_WATER_LIKE_CPP: u32 = 0x0000_0004;
pub const Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP: u32 = 0x0000_0008;
pub const Z_LIQUID_STATUS_OCEAN_FLOOR_LIKE_CPP: u32 = 0x0000_0010;
pub const Z_LIQUID_STATUS_IN_CONTACT_LIKE_CPP: u32 = Z_LIQUID_STATUS_WATER_WALK_LIKE_CPP
    | Z_LIQUID_STATUS_IN_WATER_LIKE_CPP
    | Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP;

/// C++ `map_liquidHeaderTypeFlags` (`MapDefines.h:15-25`).
pub const LIQUID_HEADER_TYPE_NO_WATER_LIKE_CPP: u8 = 0x00;
pub const LIQUID_HEADER_TYPE_WATER_LIKE_CPP: u8 = 0x01;
pub const LIQUID_HEADER_TYPE_OCEAN_LIKE_CPP: u8 = 0x02;
pub const LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP: u8 = 0x04;
pub const LIQUID_HEADER_TYPE_SLIME_LIKE_CPP: u8 = 0x08;
pub const LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP: u8 = 0x10;
pub const LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP: u8 = LIQUID_HEADER_TYPE_WATER_LIKE_CPP
    | LIQUID_HEADER_TYPE_OCEAN_LIKE_CPP
    | LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP
    | LIQUID_HEADER_TYPE_SLIME_LIKE_CPP;

/// C++ `MirrorTimerType` (`Player.h:204-212`).
pub const MIRROR_TIMER_FATIGUE_LIKE_CPP: usize = 0;
pub const MIRROR_TIMER_BREATH_LIKE_CPP: usize = 1;
pub const MIRROR_TIMER_FIRE_LIKE_CPP: usize = 2;
pub const MAX_MIRROR_TIMERS_LIKE_CPP: usize = 3;
pub const DISABLED_MIRROR_TIMER_LIKE_CPP: i32 = -1;

/// C++ `PlayerUnderwaterState` (`Player.h:220-231`).
pub const UNDERWATER_NONE_LIKE_CPP: u8 = 0x00;
pub const UNDERWATER_INWATER_LIKE_CPP: u8 = 0x01;
pub const UNDERWATER_INLAVA_LIKE_CPP: u8 = 0x02;
pub const UNDERWATER_INSLIME_LIKE_CPP: u8 = 0x04;
pub const UNDERWATER_INDARKWATER_LIKE_CPP: u8 = 0x08;
pub const UNDERWATER_EXIST_TIMERS_LIKE_CPP: u8 = 0x80;

/// C++ `LiquidData` (`TerrainMgr.h`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiquidDataLikeCpp {
    pub entry: u32,
    pub type_flags: u8,
    pub level: f32,
    pub depth_level: f32,
}

/// Canonical Player mirror-timer & liquid-aura state (`Player.h:m_MirrorTimer*`, `Unit::_lastLiquid`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerMirrorTimerStateLikeCpp {
    pub timers: [i32; MAX_MIRROR_TIMERS_LIKE_CPP],
    pub flags: u8,
    pub flags_last: u8,
    pub last_liquid_entry: Option<u32>,
    pub last_liquid_spell_id: u32,
    pub liquid_data: Option<LiquidDataLikeCpp>,
}

impl Default for PlayerMirrorTimerStateLikeCpp {
    fn default() -> Self {
        Self {
            timers: [DISABLED_MIRROR_TIMER_LIKE_CPP; MAX_MIRROR_TIMERS_LIKE_CPP],
            flags: UNDERWATER_NONE_LIKE_CPP,
            flags_last: UNDERWATER_NONE_LIKE_CPP,
            last_liquid_entry: None,
            last_liquid_spell_id: 0,
            liquid_data: None,
        }
    }
}

impl PlayerMirrorTimerStateLikeCpp {
    /// C++ `Player::UpdateMirrorTimers` (`Player.cpp:704-709`): desync `flags_last`
    /// so the next `HandleDrowning` tick re-evaluates client mirror timers.
    pub fn desync_flags_like_cpp(&mut self) {
        if self.flags != 0 {
            self.flags_last = !self.flags;
        }
    }

    /// Clear active timer values (C++ `Player::StopMirrorTimers`, `Player.cpp:711-716`).
    pub fn clear_timers_like_cpp(&mut self) {
        self.timers = [DISABLED_MIRROR_TIMER_LIKE_CPP; MAX_MIRROR_TIMERS_LIKE_CPP];
        self.flags &= !UNDERWATER_EXIST_TIMERS_LIKE_CPP;
        self.flags_last = self.flags;
    }
}

/// C++ `Player::m_summon_*` pending summon request (`Player.cpp:24503-24577`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerPendingSummonLikeCpp {
    pub summoner_guid: ObjectGuid,
    pub map_id: u32,
    pub instance_id: u32,
    pub position: Position,
    pub expire_unix_secs: i64,
    pub spell_id: i32,
}

/// C++ `Player::m_CommandStatus` & GM visibility/fly runtime flags
/// (`Player.h:PLAYER_CHEAT_*`, `cs_cheat.cpp`, `cs_gm.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerGmCheatsLikeCpp {
    pub god: bool,
    pub casttime: bool,
    pub cooldown: bool,
    pub power: bool,
    pub taxi: bool,
    pub waterwalk: bool,
    pub gm_visible: bool,
    pub gm_fly: bool,
}

impl Default for PlayerGmCheatsLikeCpp {
    fn default() -> Self {
        Self {
            god: false,
            casttime: false,
            cooldown: false,
            power: false,
            taxi: false,
            waterwalk: false,
            gm_visible: true,
            gm_fly: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayerGameplayState {
    /// C++ `Player::m_createMode`.
    pub create_mode: u8,
    /// Transitional raw C++ shapeshift-form projection until aura state owns it.
    pub shapeshift_form_id: u32,
    /// C++ `UF::ActivePlayerData::LootSpecID`.
    pub loot_specialization_id: u32,
    pub quests: PlayerQuestGameplayState,
    /// C++ `Player::mSkillStatus` and its corresponding ActivePlayerData skill slots.
    pub skills: Vec<PlayerSkillRecord>,
    pub skills_loaded: bool,
    pub skills_complete: bool,
    pub occupied_skill_slots: Option<u16>,
    pub non_durable_skill_tombstones: BTreeSet<u16>,
    pub spells: PlayerSpellRuntimeState,
    /// C++ `Player::_pendingSpellCastRequest`; independent of the active Unit cast.
    pub(crate) pending_spell_cast: Option<crate::PendingSpellCastRequestLikeCpp>,
    pub talents: PlayerTalentRuntimeState,
    /// C++ `Player::_questRewardedTalentPoints`.
    pub quest_rewarded_talent_points: u32,
    /// C++ `Player::_ApplyItemBonuses` and `Player::ItemSetEff` runtime.
    pub item_modifiers: PlayerItemModifierRuntimeStateLikeCpp,
    pub action_buttons: Vec<PlayerActionButtonRecord>,
    /// C++ `Player::m_actionButtons` has been hydrated from its authoritative
    /// Character DB query. An empty button list is valid and must remain
    /// distinguishable from an unavailable load.
    pub action_buttons_loaded: bool,
    pub taxi: PlayerTaxiState,
    pub social: PlayerSocialState,
    /// C++ `UF::ActivePlayerData::KnownTitles`, represented as bit indices.
    pub known_title_ids: BTreeSet<u32>,
    /// C++ `Player::m_declinedname` (`Player.h:2958`, `Player::_LoadDeclinedNames`).
    pub declined_names: Option<[String; 5]>,
    pub customizations: Vec<PlayerCustomizationChoice>,
    pub gray_level: u8,
    pub liquid_status: u32,
    pub mirror_timers: PlayerMirrorTimerStateLikeCpp,
    pub(crate) dungeon_difficulty_id: u32,
    pub(crate) raid_difficulty_id: u32,
    pub(crate) legacy_raid_difficulty_id: u32,
    /// C++ `Player::m_recentInstances`, keyed by map ID.
    pub recent_instances: HashMap<u32, u32>,
    /// C++ `Player::_pendingBindId` and `_pendingBindTimer`, with the current
    /// represented map and encounter-mask inputs retained for bind confirmation.
    pub(crate) pending_bind: Option<crate::RepresentedPendingBind>,
    /// C++ `Player::_instanceResetTimes`, keyed by instance ID and retained
    /// for the account's instance-entry rate limit until its release time.
    pub instance_reset_times: BTreeMap<u32, u64>,
    pub pass_on_group_loot: bool,
    /// C++ `Player::m_ChampioningFaction`.
    pub championing_faction_id: u32,
    pub transport: Option<PlayerTransportState>,
    pub world_local: PlayerWorldLocalState,
    /// C++ `Unit::m_vehicleKit` for Player mount vehicles.
    pub mount_vehicle_kit: Option<crate::Vehicle>,
    /// Current C++ `VehicleSeatEntry::Flags` and `ID` for the Player passenger.
    pub vehicle_seat_flags: Option<i32>,
    pub vehicle_seat_id: Option<u32>,
    /// C++ `UF::ActivePlayerData::LocalFlags`.
    pub active_local_flags: u32,
    /// C++ `UF::ActivePlayerData::TransportServerTime`.
    pub active_transport_server_time: i32,
    /// C++ `UF::ActivePlayerData::MultiActionBars`.
    pub multi_action_bars: u8,
    pub pet_guid: Option<ObjectGuid>,
    pub mails: Vec<PlayerMailRecord>,
    /// C++ `Player::mMitems`: attached item instances keyed by item low GUID.
    pub mail_items: HashMap<u64, crate::Item>,
    /// C++ `Player::_CUFProfiles`; five stable slots plus load authority.
    pub cuf_profiles: Vec<Option<PlayerCufProfile>>,
    pub cuf_profiles_loaded: bool,
    /// C++ `Player::_equipmentSets` plus its coherent Character DB load marker.
    pub equipment_sets: PlayerEquipmentSetsLikeCpp,
    /// C++ `Player::_voidStorageItems`; normalized to 160 slots by its owner API.
    pub void_storage_items: Vec<Option<PlayerVoidStorageItemLikeCpp>>,
    pub void_storage_loaded: bool,
    pub group: Option<PlayerGroupState>,
    /// C++ `Player::m_groupUpdateSequences`; home and instance categories.
    pub group_update_sequences: [PlayerGroupUpdateSequenceLikeCpp; 2],
    pub guild: PlayerGuildState,
    /// C++ `Player::m_trade`; `None` is the normal no-trade state.
    pub trade: Option<PlayerTradeStateLikeCpp>,
    /// The owning session is logging this Player out (C++
    /// `WorldSession::isLogingOut` read through `pOther->GetSession()`).
    /// Set before the logout `TradeCancel` so no trade can open in between.
    pub trade_session_logging_out: bool,
    pub persistent_capabilities: PlayerPersistentCapabilityStateLikeCpp,
    pub battleground: PlayerBattlegroundState,
    /// C++ `Player::m_bgData.{joinPos,taxiPath,mountSpell}` (`Player.cpp:22863-22904`).
    pub bg_entry_point: Option<crate::PlayerBattlegroundEntryPointLikeCpp>,
    /// C++ `UF::ActivePlayerData::TodayHonorableKills` (`Player.cpp:6607`).
    pub today_honorable_kills: u16,
    /// C++ `UF::ActivePlayerData::LifetimeHonorableKills` (`Player.cpp:6609`).
    pub lifetime_honorable_kills: u32,
    /// C++ `Player::_usePvpItemLevels`.
    pub using_pvp_item_levels: bool,
    pub movement_control: PlayerMovementControlStateLikeCpp,
    pub damage_control: PlayerDamageControlStateLikeCpp,
    pub resurrection: PlayerResurrectionStateLikeCpp,
    pub teleport: PlayerTeleportStateLikeCpp,
    /// C++ `Player::m_summon_expire`, `m_summon_location`, `m_summon_instanceId`.
    pub pending_summon: Option<PlayerPendingSummonLikeCpp>,
    /// C++ `Player::m_DelayedOperations` bitmask (`Player.h:883-892`).
    pub delayed_operations: u32,
    /// C++ `Player::m_homebind` / `m_homebindAreaId`.
    pub homebind: Option<PlayerHomebindLikeCpp>,
    /// C++ `Player::m_cinematic`, `m_movie` and the active `CinematicMgr`
    /// camera cursor.
    pub cinematic: PlayerCinematicStateLikeCpp,
    /// C++ `Player::m_sceneMgr` standalone scene tracking (`SceneMgr.{h,cpp}`).
    pub scenes: crate::PlayerSceneStateLikeCpp,
    pub pet_lifecycle: PlayerPetLifecycleStateLikeCpp,
    /// C++ `Player::PlayerTalkClass` state. The network session services the
    /// menu, but its mutable interaction lifetime belongs to the Player.
    pub menu: PlayerMenuStateLikeCpp,
    /// C++ `Player::m_reputationMgr` (`Player.h:3116`): standings, forced
    /// reactions, rank counters and the pending-increase flag, owned by the
    /// Player for its whole lifetime (#735).
    pub reputation: crate::PlayerReputationStateLikeCpp,
    pub achievements: Vec<PlayerAchievementRecord>,
    pub achievement_criteria: Vec<PlayerAchievementCriteriaRecord>,
    /// C++ `Player::_currencyStorage`, including its per-row persistence state.
    pub currencies: HashMap<u32, PlayerCurrency>,
    /// True only after the matching character currency query completed.
    pub currencies_loaded_like_cpp: bool,
    pub spell_cooldowns: Vec<PlayerSpellCooldownRecord>,
    pub spell_charges: Vec<PlayerSpellChargeRecord>,
    /// C++ `UF::ActivePlayerData::CategoryCooldownMods` (`Player.cpp:28597-28645`):
    /// ordered `(spell_category_id, mod_cooldown)` pairs where `mod_cooldown` stores `-amount`.
    pub category_cooldown_mods: Vec<(i32, i32)>,
    pub rest: PlayerRestState,
    /// C++ `CollectionMgr` state associated with this Player lifetime in the
    /// current single-character Session model. The account-wide persistence
    /// keys remain explicit at the database boundary; mutable collection
    /// decisions no longer live on the protocol Session shell.
    pub collections: PlayerCollectionStateLikeCpp,
    /// C++ `Player::m_CommandStatus` GM cheat toggles & GM visibility/fly state.
    pub gm_cheats: PlayerGmCheatsLikeCpp,
    /// C++ `PlayerSocial::_playerSocialMap` ignored subset (`ignored_char_guid -> wow_account_guid`)
    /// paired with `social_ignored_accounts_like_cpp` (`PlayerSocial::_ignoredAccounts`).
    pub social_ignored_entries_like_cpp: BTreeMap<ObjectGuid, ObjectGuid>,
    /// C++ `PlayerSocial::_ignoredAccounts`: WoW account GUIDs (`HighGuid::WowAccount`) ignored by this player.
    pub social_ignored_accounts_like_cpp: BTreeSet<ObjectGuid>,
    /// C++ `Player::m_IsbgRandomWinner` (`World::ResetRandomBG`, `World.cpp:3761-3774`).
    pub is_random_bg_winner_like_cpp: bool,
    /// Inverted C++ `Player::m_InstanceValid` (`Player.h:2510`, `Player.cpp:271, 17623, 22584`):
    /// `false` (default) means valid; `true` arms the 60s `UpdateHomebindTime` countdown.
    pub instance_invalid_like_cpp: bool,
    /// C++ `Player::m_HomebindTimer` (`Player.h:2509`, `Player.cpp:270, 22581-22611`) in ms.
    pub homebind_timer_ms_like_cpp: u32,
    /// Sub-second millisecond accumulator for C++ `Player::UpdateItemDuration` (`Player.cpp:961-962`).
    pub item_duration_accum_ms_like_cpp: u32,
    /// Sub-second millisecond accumulator for C++ `Player::UpdateSoulboundTradeItems` (`Player.cpp:965-966`).
    pub soulbound_trade_accum_ms_like_cpp: u32,
    /// Login-hydrated `characters.logout_time` (Unix secs) used by offline `ITEM_FLAG_REAL_DURATION` expiry (`Player.cpp:17754`).
    pub login_logout_time_secs_like_cpp: u64,
    /// C++ `Player::m_groupUpdateTimer` elapsed ms (`Player.h:2696`, `Player.cpp:1128-1133`).
    pub group_update_timer_ms_like_cpp: u32,
    /// C++ `Player::m_groupUpdateMask` dirty bitmask (`Player.h:2695`, `Player.cpp:23663-23673`).
    pub group_update_mask_like_cpp: u32,
    /// C++ `Player::m_nextMailDelivereTime` Unix secs (`Player.h:2902`, `Player.cpp:915-922, 2609-2633`).
    pub next_mail_deliver_time_secs_like_cpp: i64,
    /// C++ `Player::m_hostileReferenceCheckTimer` (`Player.cpp:1140-1150`) in ms.
    pub hostile_reference_check_timer_ms_like_cpp: u32,
    /// C++ `Player::m_zoneUpdateTimer` (`Player.cpp:1016-1045`) in ms.
    pub zone_update_timer_ms_like_cpp: u32,
    /// C++ `Player::m_weaponChangeTimer` (`Player.cpp:1008-1014, 10630`) in ms.
    pub weapon_change_timer_ms_like_cpp: u32,
    /// C++ `Player::m_bgData.bgAfkReportedCount` (`Player.cpp:20756-20763`).
    pub bg_afk_reported_count_like_cpp: u8,
    /// C++ `Player::m_bgData.bgAfkReportedTimer` (`Player.cpp:20756-20763`) Unix secs.
    pub bg_afk_reported_timer_secs_like_cpp: i64,
    /// Sub-second ms accumulator for C++ `Player::m_Played_time` (`Player.cpp:1072-1078`).
    pub played_time_accum_ms_like_cpp: u32,
    /// C++ `CinematicMgr` location cursor (`CinematicMgr.{h,cpp}`, `Player.cpp:925-930`).
    pub cinematic_location_like_cpp: crate::PlayerCinematicLocationStateLikeCpp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerFavoriteAppearanceStateLikeCpp {
    New,
    Removed,
    Unchanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerAccountHeirloomDataLikeCpp {
    pub flags: u32,
    pub bonus_id: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerHomebindLikeCpp {
    pub map_id: u32,
    pub area_id: u32,
    pub position: Position,
}

/// C++ `PlayerMenu::InteractionData`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerInteractionDataLikeCpp {
    pub source_guid: ObjectGuid,
    pub trainer_id: u32,
    pub player_choice_id: u32,
}

impl PlayerInteractionDataLikeCpp {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn set_source(&mut self, source_guid: ObjectGuid) {
        *self = Self {
            source_guid,
            ..Self::default()
        };
    }

    pub fn set_trainer(&mut self, source_guid: ObjectGuid, trainer_id: u32) {
        *self = Self {
            source_guid,
            trainer_id,
            player_choice_id: 0,
        };
    }

    pub fn reset_if_source(&mut self, source_guid: ObjectGuid) -> bool {
        if self.source_guid != source_guid {
            return false;
        }
        self.reset();
        true
    }

    pub fn trainer_matches(&self, source_guid: ObjectGuid, trainer_id: i32) -> bool {
        self.trainer_id != 0
            && self.source_guid == source_guid
            && self.trainer_id == trainer_id as u32
    }
}

/// Server-side C++ `GossipMenuItem` projection needed to route a client
/// selection without introducing packet types into the canonical entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerGossipOptionLikeCpp {
    pub gossip_option_id: i32,
    pub menu_id: u32,
    pub order_index: u32,
    pub option_npc: u8,
    pub action_menu_id: u32,
}

/// Mutable subset of C++ `PlayerMenu` represented by the current runtime.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerMenuStateLikeCpp {
    pub interaction: PlayerInteractionDataLikeCpp,
    pub gossip_options: Vec<PlayerGossipOptionLikeCpp>,
}

/// Player-owned movement acknowledgement and fall bookkeeping from C++
/// `Player` (`m_forced_speed_changes`,
/// `m_movementForceModMagnitudeChanges`, `m_lastFallTime`, `m_lastFallZ`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayerMovementControlStateLikeCpp {
    pub forced_speed_changes: [u8; 9],
    pub movement_force_mod_magnitude_changes: u8,
    pub last_fall_time: u32,
    pub last_fall_z: f32,
    /// Server-owned `MOVEMENTFLAG2_CAN_SWIM_TO_FLY_TRANS` state.
    pub can_swim_to_fly_transition: bool,
    /// Whether the vehicle moving this Player has `VEHICLE_FLAG_FIXED_POSITION`.
    pub mover_fixed_position_vehicle: bool,
    /// C++ `UnitData::ScaleDuration` used by collision-height movement packets.
    pub scale_duration: i32,
}

/// Player/Unit-owned damage gates currently represented by the Rust runtime.
/// C++ keeps the god command bit on `Player::_activeCheats`; physical and
/// environmental immunity are evaluated from the target Unit/Player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerDamageControlStateLikeCpp {
    pub cheat_god: bool,
    pub normal_damage_immune: bool,
    pub environmental_damage_immune: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerResurrectionRequestLikeCpp {
    pub resurrecter: ObjectGuid,
    pub map_id: u32,
    pub position: wow_core::Position,
    pub health: u32,
    pub mana: u32,
    pub aura: u32,
}

/// The single Player-owned continuation for C++ resurrection work that crosses
/// a teleport or an async visibility/persistence boundary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerResurrectionContinuation {
    pub operation: PlayerResurrectionOperation,
    pub phase: PlayerResurrectionPhase,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlayerResurrectionOperation {
    RequestData(PlayerResurrectionRequestLikeCpp),
    /// Native `Spell::EffectSelfResurrect` inputs frozen before Player revival.
    SelfRes {
        health: u32,
        mana: u32,
    },
    TeleportRevivePercent {
        map_id: u32,
        position: wow_core::Position,
        restore_percent: f32,
    },
    ReclaimCorpse {
        restore_percent: f32,
    },
    SpiritHealer {
        corpse_graveyard: Option<u32>,
    },
    CorpseLogin {
        validated_corpse_location: Option<(u32, wow_core::Position, bool)>,
    },
    ForcedRepop,
    Repop,
    CreateCorpse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerResurrectionPhase {
    TeleportInFlight,
    AwaitingTeleport,
    TeleportCompleted,
    ResurrectPlayerReady,
    ResurrectPlayerInFlight,
    VisibilityInFlight,
    ObtainSpellsInFlight,
    ApplyRequestValues,
    AuraInFlight,
    BonesInFlight,
    ReadyToSavePlayer,
    SavingPlayer,
    PlayerSaveDeferred,
    /// The exact native save receipt confirmed while this continuation was in
    /// `SavingPlayer`; post-save recovery work still belongs to the operation.
    PlayerSaveApplied,
    RecoveryBonesReady,
    RecoveryCorpseBonesInFlight,
    RecoveryBonesConfirmed,
    SpiritHealerDurabilityInFlight,
    CorpseLoginGhostReady,
    CorpseLoginGhostInFlight,
    ReleaseWispAuraInFlight,
    ReleaseGhostAuraInFlight,
    CorpseBonesInFlight,
    CorpseSaveInFlight,
    CorpsePublished,
    Complete,
}

/// Player-owned resurrection lifecycle state: `_resurrectionData`,
/// `m_deathTimer`, delayed resurrection and spirit-healer queue.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayerResurrectionStateLikeCpp {
    pub request: Option<PlayerResurrectionRequestLikeCpp>,
    pub delayed_after_teleport: Option<PlayerResurrectionContinuation>,
    /// Remaining C++ `Player::m_deathTimer` countdown in milliseconds.
    pub death_timer_remaining_ms: u32,
    /// Monotonic automatic-release deadline. This intentionally preserves the
    /// observable six-minute contract when async Recovery diff is insufficient;
    /// the parent must record that contract in `STATE.md`.
    pub death_timer_deadline: Option<std::time::Instant>,
    pub area_spirit_healer_guid: ObjectGuid,
    /// C++ `Player::_corpseLocation`: the map and position of the Player's
    /// resurrectable corpse; `None` is C++ `MAPID_INVALID` (no corpse).
    pub corpse_location: Option<(u32, wow_core::Position)>,
    /// C++ `Player::m_deathExpireTime` (unix seconds), advanced by
    /// `Player::UpdateCorpseReclaimDelay`.
    pub death_expire_time: i64,
}

/// C++ `Player` teleport bookkeeping (`m_teleport_dest`, teleport options,
/// near/far semaphores and delayed-teleport flags). The state remains owned by
/// the same canonical Player while MapManager marks it detached during a far
/// teleport.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PlayerTeleportStateLikeCpp {
    pub recovery: PlayerTransferRecovery,
    pub far_destination: Option<(u32, wow_core::Position)>,
    pub post_add: Option<PlayerWorldportPostAddLikeCpp>,
    pub can_delay: bool,
    pub has_delayed: bool,
    pub near_pending: bool,
    pub far_pending: bool,
    pub near_destination: Option<(u16, wow_core::Position)>,
    pub delayed: Option<(u32, wow_core::Position, u32)>,
    pub near_destination_zone_area: Option<(u32, u32)>,
}

/// Remaining native work after self CREATE construction, independent of socket delivery.
/// The immutable target belongs to this Player incarnation, not a replacement Session.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerWorldportPostAddLikeCpp {
    pub map_id: u32,
    pub position: wow_core::Position,
    pub phase: PlayerWorldportPostAddPhaseLikeCpp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlayerWorldportPostAddPhaseLikeCpp {
    BeforeZone,
    ZoneApplied,
    ScalingApplied,
}

/// Approved bounded recovery extension; owned by the same Player incarnation.
/// Terminal is not successful entry and must not erase the far semaphore.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayerTransferRecovery {
    #[default]
    None,
    Homebind,
    HomebindWorldportReady,
    Terminal,
}

/// Player-owned C++ pet lifetime bookkeeping. The live `Pet` remains owned by
/// canonical Map/Unit storage; query-holder spell/aura rows remain load staging.
///
/// Mirrors `Player::m_petStable`, `m_temporaryUnsummonedPetNumber`,
/// `m_temporaryPetReactState`, and `m_oldpetspell`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayerPetLifecycleStateLikeCpp {
    pub stable: crate::PetStable,
    /// Active stable master NPC GUID mirrored in `ActivePlayerData::PetStable.StableMaster`
    /// (`Player::SetStableMaster`, `Player.cpp:27723-27739`, `MiscHandler.cpp:1158-1159`).
    pub stable_master: wow_core::ObjectGuid,
    /// Complete empty result from the current Player's `character_pet` query.
    pub character_rows_empty_authority_complete: bool,
    pub temporary_unsummoned_pet_number: u32,
    pub old_pet_spell: u32,
    pub temporary_mount_react_state: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerCurrencyState {
    Unchanged = 0,
    Changed = 1,
    New = 2,
    Removed = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerCurrency {
    pub state: PlayerCurrencyState,
    pub quantity: u32,
    pub weekly_quantity: u32,
    pub tracked_quantity: u32,
    pub increased_cap_quantity: u32,
    pub earned_quantity: u32,
    pub flags: u8,
}

pub fn plan_remove_currency_like_cpp(
    currencies: &mut HashMap<u32, PlayerCurrency>,
    currency_id: u32,
    amount: u32,
) -> bool {
    if amount == 0 {
        return true;
    }
    let Some(currency) = currencies.get_mut(&currency_id) else {
        return false;
    };
    if currency.quantity == 0 {
        return false;
    }
    let removed = amount.min(currency.quantity);
    currency.quantity -= removed;
    if currency.state != PlayerCurrencyState::New {
        currency.state = PlayerCurrencyState::Changed;
    }
    true
}

impl PlayerGameplayState {
    /// Build a gameplay state carrying only the active-player update fields,
    /// for the handle-less represented mirror that has no Player to borrow.
    /// Every other member keeps its default, including the queued spell cast
    /// that #771 closed to this crate.
    #[must_use]
    pub fn with_active_player_update_fields_like_cpp(
        active_local_flags: u32,
        active_transport_server_time: i32,
        multi_action_bars: u8,
    ) -> Self {
        Self {
            active_local_flags,
            active_transport_server_time,
            multi_action_bars,
            ..Self::default()
        }
    }

    /// C++ `PlayerSocial::HasIgnore(ignoreGuid, ignoreAccountGuid)` (`SocialMgr.cpp:189-192`).
    #[must_use]
    pub fn has_ignore_like_cpp(
        &self,
        ignore_guid: ObjectGuid,
        ignore_account_guid: ObjectGuid,
    ) -> bool {
        (!ignore_guid.is_empty()
            && (self
                .social_ignored_entries_like_cpp
                .contains_key(&ignore_guid)
                || self.social.ignore_guids.contains(&ignore_guid)))
            || (!ignore_account_guid.is_empty()
                && self
                    .social_ignored_accounts_like_cpp
                    .contains(&ignore_account_guid))
    }

    /// Hydrate canonical ignore entries (`(ignored_char_guid, wow_account_guid)`) from DB
    /// (`SocialMgr::LoadFromDB`, `SocialMgr.cpp:320-338`), keeping `social.ignore_guids` and
    /// `social_ignored_accounts_like_cpp` synchronized.
    pub fn replace_social_ignores_like_cpp(
        &mut self,
        entries: impl IntoIterator<Item = (ObjectGuid, ObjectGuid)>,
    ) {
        self.social_ignored_entries_like_cpp.clear();
        self.social_ignored_accounts_like_cpp.clear();
        self.social.ignore_guids.clear();
        for (char_guid, account_guid) in entries {
            if char_guid.is_empty() {
                continue;
            }
            self.social_ignored_entries_like_cpp
                .insert(char_guid, account_guid);
            if !account_guid.is_empty() {
                self.social_ignored_accounts_like_cpp.insert(account_guid);
            }
        }
        self.social
            .ignore_guids
            .extend(self.social_ignored_entries_like_cpp.keys().copied());
    }

    /// Record a newly added ignore entry (`PlayerSocial::AddToSocialList`, `SocialMgr.cpp:36-77`).
    pub fn add_social_ignore_like_cpp(
        &mut self,
        ignore_guid: ObjectGuid,
        ignore_account_guid: ObjectGuid,
    ) {
        if ignore_guid.is_empty() {
            return;
        }
        self.social_ignored_entries_like_cpp
            .insert(ignore_guid, ignore_account_guid);
        if !self.social.ignore_guids.contains(&ignore_guid) {
            self.social.ignore_guids.push(ignore_guid);
        }
        if !ignore_account_guid.is_empty() {
            self.social_ignored_accounts_like_cpp
                .insert(ignore_account_guid);
        }
    }

    /// Remove an ignored character (`PlayerSocial::RemoveFromSocialList`, `SocialMgr.cpp:79-125`),
    /// erasing its account from `_ignoredAccounts` only when no other ignored character shares it.
    pub fn remove_social_ignore_like_cpp(&mut self, ignore_guid: ObjectGuid) {
        self.social_ignored_entries_like_cpp.remove(&ignore_guid);
        self.social.ignore_guids.retain(|g| *g != ignore_guid);
        self.social_ignored_accounts_like_cpp.clear();
        for &account_guid in self.social_ignored_entries_like_cpp.values() {
            if !account_guid.is_empty() {
                self.social_ignored_accounts_like_cpp.insert(account_guid);
            }
        }
    }

    /// C++ `Player::ResetCurrencyWeekCap` (`Player.cpp:7137-7141`): zero every currency's
    /// `weekly_quantity` and mark changed rows dirty for next save.
    pub fn reset_currency_weekly_quantities_like_cpp(&mut self) -> usize {
        let mut reset_count = 0usize;
        for currency in self.currencies.values_mut() {
            if currency.weekly_quantity != 0 {
                reset_count += 1;
            }
            currency.weekly_quantity = 0;
            if currency.state != PlayerCurrencyState::New {
                currency.state = PlayerCurrencyState::Changed;
            }
        }
        reset_count
    }

    pub fn is_empty(&self) -> bool {
        // `Player::new` preallocates the fixed C++ void-storage capacity. An
        // all-`None` capacity carries no gameplay state and must remain empty
        // for callers that use this predicate as a load-presence check.
        if self.void_storage_loaded || self.void_storage_items.iter().any(Option::is_some) {
            return false;
        }

        let mut normalized = self.clone();
        normalized.void_storage_items.clear();
        normalized == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::PlayerGameplayState;
    use crate::Player;

    #[test]
    fn gameplay_timer_fields_default_empty_and_affect_is_empty() {
        let mut state = PlayerGameplayState::default();
        assert!(!state.instance_invalid_like_cpp);
        assert_eq!(state.homebind_timer_ms_like_cpp, 0);
        assert_eq!(state.item_duration_accum_ms_like_cpp, 0);
        assert_eq!(state.soulbound_trade_accum_ms_like_cpp, 0);
        assert_eq!(state.group_update_timer_ms_like_cpp, 0);
        assert_eq!(state.group_update_mask_like_cpp, 0);
        assert_eq!(state.next_mail_deliver_time_secs_like_cpp, 0);
        assert_eq!(state.hostile_reference_check_timer_ms_like_cpp, 0);
        assert_eq!(state.zone_update_timer_ms_like_cpp, 0);
        assert_eq!(state.weapon_change_timer_ms_like_cpp, 0);
        assert_eq!(state.bg_afk_reported_count_like_cpp, 0);
        assert_eq!(state.bg_afk_reported_timer_secs_like_cpp, 0);
        assert_eq!(state.played_time_accum_ms_like_cpp, 0);
        assert_eq!(
            state.cinematic_location_like_cpp,
            crate::PlayerCinematicLocationStateLikeCpp::default()
        );
        assert!(state.is_empty());

        state.instance_invalid_like_cpp = true;
        assert!(!state.is_empty());
        state.instance_invalid_like_cpp = false;

        state.homebind_timer_ms_like_cpp = 60_000;
        assert!(!state.is_empty());
        state.homebind_timer_ms_like_cpp = 0;

        state.item_duration_accum_ms_like_cpp = 250;
        assert!(!state.is_empty());
        state.item_duration_accum_ms_like_cpp = 0;

        state.soulbound_trade_accum_ms_like_cpp = 500;
        assert!(!state.is_empty());
        state.soulbound_trade_accum_ms_like_cpp = 0;

        state.group_update_timer_ms_like_cpp = 1_000;
        assert!(!state.is_empty());
        state.group_update_timer_ms_like_cpp = 0;

        state.group_update_mask_like_cpp = 0x0000_0001;
        assert!(!state.is_empty());
        state.group_update_mask_like_cpp = 0;

        state.next_mail_deliver_time_secs_like_cpp = 1_700_000_000;
        assert!(!state.is_empty());
        state.next_mail_deliver_time_secs_like_cpp = 0;

        state.hostile_reference_check_timer_ms_like_cpp = 15_000;
        assert!(!state.is_empty());
        state.hostile_reference_check_timer_ms_like_cpp = 0;

        state.zone_update_timer_ms_like_cpp = 1_000;
        assert!(!state.is_empty());
        state.zone_update_timer_ms_like_cpp = 0;

        state.weapon_change_timer_ms_like_cpp = 1_500;
        assert!(!state.is_empty());
        state.weapon_change_timer_ms_like_cpp = 0;

        state.bg_afk_reported_count_like_cpp = 3;
        assert!(!state.is_empty());
        state.bg_afk_reported_count_like_cpp = 0;

        state.bg_afk_reported_timer_secs_like_cpp = 300;
        assert!(!state.is_empty());
        state.bg_afk_reported_timer_secs_like_cpp = 0;

        state.played_time_accum_ms_like_cpp = 750;
        assert!(!state.is_empty());
        state.played_time_accum_ms_like_cpp = 0;

        state.cinematic_location_like_cpp.cinematic_diff_ms = 500;
        assert!(!state.is_empty());
        state.cinematic_location_like_cpp.reset_like_cpp();

        assert!(state.is_empty());
    }

    #[test]
    fn advance_drunk_timer_matches_cpp_9000ms_strict_gt_and_resets_when_sober() {
        let mut player = Player::new(None, false);
        assert_eq!(player.drunk_timer_ms_like_cpp(), 0);
        assert_eq!(player.advance_drunk_timer_like_cpp(10_000), None);
        assert_eq!(player.drunk_timer_ms_like_cpp(), 0);

        player.set_inebriation_like_cpp(50);
        assert_eq!(player.advance_drunk_timer_like_cpp(5_000), None);
        assert_eq!(player.drunk_timer_ms_like_cpp(), 5_000);
        // C++ `if (m_drunkTimer > 9 * IN_MILLISECONDS)` is strict `>`: 9000 ms is not due yet.
        assert_eq!(player.advance_drunk_timer_like_cpp(4_000), None);
        assert_eq!(player.drunk_timer_ms_like_cpp(), 9_000);
        assert_eq!(player.advance_drunk_timer_like_cpp(1), Some(49));
        assert_eq!(player.drunk_timer_ms_like_cpp(), 0);

        // Saturation safety on large tick delta.
        assert_eq!(player.advance_drunk_timer_like_cpp(u32::MAX), Some(49));
        assert_eq!(player.drunk_timer_ms_like_cpp(), 0);

        // Sobering resets any stale accumulated timer to 0 and returns None.
        assert_eq!(player.advance_drunk_timer_like_cpp(3_500), None);
        assert_eq!(player.drunk_timer_ms_like_cpp(), 3_500);
        player.set_inebriation_like_cpp(0);
        assert_eq!(player.advance_drunk_timer_like_cpp(500), None);
        assert_eq!(player.drunk_timer_ms_like_cpp(), 0);

        // Value 1 sobers down to Some(0).
        player.set_inebriation_like_cpp(1);
        assert_eq!(player.advance_drunk_timer_like_cpp(9_001), Some(0));
        assert_eq!(player.drunk_timer_ms_like_cpp(), 0);
    }
}
