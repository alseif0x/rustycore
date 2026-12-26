// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.251 TrinityCore 3.4.3 `zone_wintergrasp.cpp` non-spell scripts
//! (`AddSC_wintergrasp()`: 3 `CreatureScript`s, 1 `GameObjectScript`,
//! 1 `AchievementCriteriaScript`, and 2 `ConditionScript`s).
//!
//! C++ 3.4.3 oracle (`/home/server/woltk-trinity-legacy`):
//! `src/server/scripts/Northrend/zone_wintergrasp.cpp`,
//! `src/server/scripts/Battlefield/BattlefieldWG.{h,cpp}`,
//! `src/server/game/Battlefield/Battlefield.{h,cpp}`.

mod world_objects;

use wow_core::{ObjectGuid, Position};
use wow_data::WorldSafeLocStore;

use crate::bg_match_tracker::BgTeamLikeCpp;
use crate::wintergrasp::{
    WG_MAP_ID_LIKE_CPP, WG_ZONE_ID_LIKE_CPP, WgWorkshopLikeCpp, WintergraspStateLikeCpp,
};

pub use world_objects::{
    GO_WG_VEHICLE_TELEPORTER_LIKE_CPP, NPC_WG_CONTROL_ARMS_LIKE_CPP,
    NPC_WG_GNOMISH_ENGINEER_LIKE_CPP, NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
    NPC_WG_TOWER_CANNON_LIKE_CPP, WG_CONTROL_ARMS_SEARCH_RANGE_LIKE_CPP,
    WG_FACTION_ALLIANCE_GENERIC_LIKE_CPP, WG_FACTION_HORDE_GENERIC_LIKE_CPP,
    WG_GOSSIP_ACTION_BUILD_CATAPULT_LIKE_CPP, WG_GOSSIP_ACTION_BUILD_DEMOLISHER_LIKE_CPP,
    WG_GOSSIP_ACTION_BUILD_SIEGE_ENGINE_LIKE_CPP, WG_GOSSIP_ACTION_CANNOT_BUILD_MORE_LIKE_CPP,
    WG_GOSSIP_HELLO_DEMO1_LIKE_CPP, WG_GOSSIP_HELLO_DEMO2_LIKE_CPP, WG_GOSSIP_HELLO_DEMO3_LIKE_CPP,
    WG_GOSSIP_HELLO_DEMO4_LIKE_CPP, WG_SPELL_ACTIVATE_CONTROL_ARMS_LIKE_CPP,
    WG_SPELL_BUILD_CATAPULT_FORCE_LIKE_CPP, WG_SPELL_BUILD_DEMOLISHER_FORCE_LIKE_CPP,
    WG_SPELL_BUILD_SIEGE_ALLIANCE_LIKE_CPP, WG_SPELL_BUILD_SIEGE_HORDE_LIKE_CPP,
    WG_SPELL_VEHICLE_TELEPORT_LIKE_CPP, WG_TEAM_FACTION_ALLIANCE_LIKE_CPP,
    WG_TEAM_FACTION_HORDE_LIKE_CPP, WG_TELEPORTER_CHECK_INTERVAL_MS_LIKE_CPP,
    WG_TELEPORTER_DEST_X_OFFSET_LIKE_CPP, WG_TELEPORTER_DEST_Z_OFFSET_LIKE_CPP,
    WG_TELEPORTER_SEARCH_RANGE_LIKE_CPP, WG_TELEPORTER_TRIGGER_DESPAWN_MS_LIKE_CPP,
    WG_VEHICLE_ID_TOWER_CANNON_LIKE_CPP, WG_VEHICLES_LIST_LIKE_CPP, WgConditionCtxLikeCpp,
    WgControlArmsCandidateLikeCpp, WgDidntStandCtxLikeCpp, WgDidntStandVictimLikeCpp,
    WgEngineerHelloCtxLikeCpp, WgEngineerSelectCtxLikeCpp, WgEngineerSelectOutcomeLikeCpp,
    WgTeleporterPassengerLikeCpp, WgTeleporterStateLikeCpp, WgTeleporterVehicleLikeCpp,
    WgVehicleTeleportActionLikeCpp, achievement_wg_didnt_stand_a_chance_on_check_like_cpp,
    condition_is_wintergrasp_alliance_on_check_like_cpp,
    condition_is_wintergrasp_horde_on_check_like_cpp,
    go_wg_vehicle_teleporter_get_valid_vehicle_like_cpp,
    go_wg_vehicle_teleporter_is_friendly_like_cpp,
    go_wg_vehicle_teleporter_on_gossip_hello_like_cpp,
    npc_wg_demolisher_engineer_gossip_hello_like_cpp,
    npc_wg_demolisher_engineer_gossip_select_like_cpp, wg_demolisher_engineer_can_build_like_cpp,
    wg_demolisher_engineer_team_like_cpp, wg_rank_from_auras_like_cpp,
};

// ── Registration Table (`AddSC_wintergrasp`, `zone_wintergrasp.cpp:537-551`) ─

/// Exact non-spell `ScriptName`s from `AddSC_wintergrasp()` in C++ registration order
/// (the 5 `RegisterSpellScript` entries are ported separately in Wave `P2.253`).
pub const WINTERGRASP_NON_SPELL_SCRIPT_NAMES: &[&str] = &[
    "npc_wg_queue",
    "npc_wg_spirit_guide",
    "npc_wg_demolisher_engineer",
    "go_wg_vehicle_teleporter",
    "achievement_wg_didnt_stand_a_chance",
    "condition_is_wintergrasp_horde",
    "condition_is_wintergrasp_alliance",
];

/// Script category for each non-spell Wintergrasp script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WgNonSpellScriptKindLikeCpp {
    Creature,
    GameObject,
    AchievementCriteria,
    Condition,
}

/// Resolve the C++ script category for one of the 7 Wintergrasp non-spell `ScriptName`s.
#[must_use]
pub fn wg_non_spell_script_kind_like_cpp(script_name: &str) -> Option<WgNonSpellScriptKindLikeCpp> {
    match script_name {
        "npc_wg_queue" | "npc_wg_spirit_guide" | "npc_wg_demolisher_engineer" => {
            Some(WgNonSpellScriptKindLikeCpp::Creature)
        }
        "go_wg_vehicle_teleporter" => Some(WgNonSpellScriptKindLikeCpp::GameObject),
        "achievement_wg_didnt_stand_a_chance" => {
            Some(WgNonSpellScriptKindLikeCpp::AchievementCriteria)
        }
        "condition_is_wintergrasp_horde" | "condition_is_wintergrasp_alliance" => {
            Some(WgNonSpellScriptKindLikeCpp::Condition)
        }
        _ => None,
    }
}

// ── Shared Gossip & Battlefield Types ────────────────────────────────────────

/// Shared gossip (`GossipDef.h`, `ScriptedGossip.h`) and war-join spell IDs (`BattlefieldWG.h`).
pub const WG_GOSSIP_OPTION_NPC_NONE_LIKE_CPP: u8 = 0;
pub const WG_GOSSIP_SENDER_MAIN_LIKE_CPP: u32 = 1;
pub const WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP: u32 = 1_000;
pub const WG_SPELL_RECRUIT_LIKE_CPP: u32 = 37_795;
pub const WG_SPELL_TOWER_CONTROL_LIKE_CPP: u32 = 62_064;

/// A single gossip menu item emitted by a Wintergrasp creature script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgGossipOptionLikeCpp {
    pub option_npc: u8,
    pub text_id: Option<u32>,
    pub text: Option<&'static str>,
    pub sender: u32,
    pub action: u32,
}

impl WgGossipOptionLikeCpp {
    const fn trinity_string(text_id: u32, action: u32) -> Self {
        Self {
            option_npc: WG_GOSSIP_OPTION_NPC_NONE_LIKE_CPP,
            text_id: Some(text_id),
            text: None,
            sender: WG_GOSSIP_SENDER_MAIN_LIKE_CPP,
            action,
        }
    }

    const fn literal(text: &'static str, action: u32) -> Self {
        Self {
            option_npc: WG_GOSSIP_OPTION_NPC_NONE_LIKE_CPP,
            text_id: None,
            text: Some(text),
            sender: WG_GOSSIP_SENDER_MAIN_LIKE_CPP,
            action,
        }
    }
}

/// Shared output of Wintergrasp creature `OnGossipHello` handlers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgGossipHelloOutcomeLikeCpp {
    pub prepare_quest_menu: bool,
    pub world_state_update: Option<(u32, u64)>,
    pub gossip_options: Vec<WgGossipOptionLikeCpp>,
    pub send_gossip_text_id: Option<u32>,
}

/// World teleport destination (`map_id` + `Position`), matching C++ `WorldLocation`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WgWorldLocationLikeCpp {
    pub map_id: u32,
    pub position: Position,
}

// ── 1. `npc_wg_queue` (`zone_wintergrasp.cpp:42-51, 228-306`) ────────────────

/// C++ `WGqueuenpctext`, `WGQueue`, worldstate `4354`, and `World.cpp:1646-1648` defaults.
pub const WG_NPCQUEUE_TEXT_H_NOWAR_LIKE_CPP: u32 = 14_775;
pub const WG_NPCQUEUE_TEXT_H_QUEUE_LIKE_CPP: u32 = 14_790;
pub const WG_NPCQUEUE_TEXT_H_WAR_LIKE_CPP: u32 = 14_777;
pub const WG_NPCQUEUE_TEXT_A_NOWAR_LIKE_CPP: u32 = 14_782;
pub const WG_NPCQUEUE_TEXT_A_QUEUE_LIKE_CPP: u32 = 14_791;
pub const WG_NPCQUEUE_TEXT_A_WAR_LIKE_CPP: u32 = 14_781;
pub const WG_NPCQUEUE_TEXTOPTION_JOIN_LIKE_CPP: u32 = 20_077;
pub const WG_SPELL_FROST_ARMOR_LIKE_CPP: u32 = 12_544;
pub const WG_QUEUE_FROST_ARMOR_INTERVAL_MS_LIKE_CPP: u32 = 180_000;
pub const WG_WS_TIME_NEXT_BATTLE_LIKE_CPP: u32 = 4_354;
pub const WG_START_GROUPING_SECS_LIKE_CPP: u32 = 15 * 60;
pub const WG_DEFAULT_MIN_LEVEL_LIKE_CPP: u8 = 77;
pub const WG_DEFAULT_MAX_PLAYERS_PER_TEAM_LIKE_CPP: usize = 100;
pub const WG_DEFAULT_MIN_PLAYERS_PER_TEAM_LIKE_CPP: usize = 0;

/// Per-NPC `npc_wg_queue` AI timer (`FrostArmor_Timer`, `zone_wintergrasp.cpp:235-257`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WgQueueAiStateLikeCpp {
    pub frost_armor_timer_ms: u32,
}

impl WgQueueAiStateLikeCpp {
    pub fn reset_like_cpp(&mut self) {
        self.frost_armor_timer_ms = 0;
    }

    #[must_use]
    pub fn update_ai_like_cpp(&mut self, diff_ms: u32) -> Option<u32> {
        if self.frost_armor_timer_ms <= diff_ms {
            self.frost_armor_timer_ms = WG_QUEUE_FROST_ARMOR_INTERVAL_MS_LIKE_CPP;
            Some(WG_SPELL_FROST_ARMOR_LIKE_CPP)
        } else {
            self.frost_armor_timer_ms -= diff_ms;
            None
        }
    }
}

/// Input context for `npc_wg_queue::OnGossipHello` (`zone_wintergrasp.cpp:259-286`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgQueueHelloCtxLikeCpp {
    pub creature_is_quest_giver: bool,
    pub game_time_secs: u64,
}

/// Exact C++ `npc_wg_queue::OnGossipHello` (`zone_wintergrasp.cpp:259-286`).
#[must_use]
pub fn npc_wg_queue_gossip_hello_like_cpp(
    wg: Option<&WintergraspStateLikeCpp>,
    ctx: &WgQueueHelloCtxLikeCpp,
) -> WgGossipHelloOutcomeLikeCpp {
    let mut out = WgGossipHelloOutcomeLikeCpp {
        prepare_quest_menu: ctx.creature_is_quest_giver,
        world_state_update: None,
        gossip_options: Vec::new(),
        send_gossip_text_id: None,
    };
    let Some(wg) = wg else {
        return out;
    };

    let join = WgGossipOptionLikeCpp::trinity_string(
        WG_NPCQUEUE_TEXTOPTION_JOIN_LIKE_CPP,
        WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP,
    );
    let is_horde = wg.defender == BgTeamLikeCpp::Horde;
    if wg.war_time {
        out.gossip_options.push(join);
        let text = if is_horde {
            WG_NPCQUEUE_TEXT_H_WAR_LIKE_CPP
        } else {
            WG_NPCQUEUE_TEXT_A_WAR_LIKE_CPP
        };
        out.send_gossip_text_id = Some(text);
    } else {
        let secs = wg.timer_ms / 1_000;
        let next_ts = ctx.game_time_secs.saturating_add(u64::from(secs));
        out.world_state_update = Some((WG_WS_TIME_NEXT_BATTLE_LIKE_CPP, next_ts));
        if secs < WG_START_GROUPING_SECS_LIKE_CPP {
            out.gossip_options.push(join);
            let text = if is_horde {
                WG_NPCQUEUE_TEXT_H_QUEUE_LIKE_CPP
            } else {
                WG_NPCQUEUE_TEXT_A_QUEUE_LIKE_CPP
            };
            out.send_gossip_text_id = Some(text);
        } else {
            let text = if is_horde {
                WG_NPCQUEUE_TEXT_H_NOWAR_LIKE_CPP
            } else {
                WG_NPCQUEUE_TEXT_A_NOWAR_LIKE_CPP
            };
            out.send_gossip_text_id = Some(text);
        }
    }
    out
}

/// Current Wintergrasp enrollment state of a player clicking `npc_wg_queue`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WgPlayerQueueStatusLikeCpp {
    #[default]
    NotEnrolled,
    InQueue,
    InvitedToWar,
    InWar,
}

/// Input context for `npc_wg_queue::OnGossipSelect` (`zone_wintergrasp.cpp:288-305`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgQueueSelectCtxLikeCpp {
    pub player_guid: ObjectGuid,
    pub player_team: BgTeamLikeCpp,
    pub player_level: u8,
    pub player_zone_id: u32,
    pub player_in_flight: bool,
    pub player_in_arena_or_bg: bool,
    pub queue_status: WgPlayerQueueStatusLikeCpp,
    pub team_queued_count: usize,
    pub other_team_queued_count: usize,
    pub min_level: u8,
    pub min_players_per_team: usize,
    pub max_players_per_team: usize,
}

impl WgQueueSelectCtxLikeCpp {
    #[must_use]
    pub const fn new_like_cpp(
        player_guid: ObjectGuid,
        player_team: BgTeamLikeCpp,
        player_level: u8,
        player_zone_id: u32,
    ) -> Self {
        Self {
            player_guid,
            player_team,
            player_level,
            player_zone_id,
            player_in_flight: false,
            player_in_arena_or_bg: false,
            queue_status: WgPlayerQueueStatusLikeCpp::NotEnrolled,
            team_queued_count: 0,
            other_team_queued_count: 0,
            min_level: WG_DEFAULT_MIN_LEVEL_LIKE_CPP,
            min_players_per_team: WG_DEFAULT_MIN_PLAYERS_PER_TEAM_LIKE_CPP,
            max_players_per_team: WG_DEFAULT_MAX_PLAYERS_PER_TEAM_LIKE_CPP,
        }
    }
}

/// Rejection reason for `npc_wg_queue::OnGossipSelect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WgQueueRejectLikeCpp {
    NoBattlefield,
    QueueWindowClosed,
    InFlight,
    InArenaOrBattleground,
    BelowMinLevel,
    AlreadyInWarOrInvited,
    TeamFull,
    AlreadyInQueue,
    QueueImbalanced,
}

/// Resulting action of `npc_wg_queue::OnGossipSelect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WgQueueActionLikeCpp {
    JoinedWar {
        teleport_dest: Option<WgWorldLocationLikeCpp>,
        recruit_spell_id: u32,
        tower_control_stacks: u8,
    },
    JoinedQueue,
    Rejected(WgQueueRejectLikeCpp),
}

/// Full outcome of `npc_wg_queue::OnGossipSelect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WgQueueSelectOutcomeLikeCpp {
    pub close_gossip_menu: bool,
    pub remove_from_queue: bool,
    pub schedule_kick_out: bool,
    pub action: WgQueueActionLikeCpp,
}

const fn wg_queue_reject(
    reason: WgQueueRejectLikeCpp,
    remove_from_queue: bool,
    schedule_kick_out: bool,
) -> WgQueueSelectOutcomeLikeCpp {
    WgQueueSelectOutcomeLikeCpp {
        close_gossip_menu: true,
        remove_from_queue,
        schedule_kick_out,
        action: WgQueueActionLikeCpp::Rejected(reason),
    }
}

/// Exact C++ `BattlefieldWG::OnPlayerJoinWar` landing coords (`BattlefieldWG.cpp:1055-1063`).
#[must_use]
pub fn wg_war_join_teleport_dest_like_cpp(
    defender: BgTeamLikeCpp,
    player_team: BgTeamLikeCpp,
) -> WgWorldLocationLikeCpp {
    let position = if player_team == defender {
        Position::new(5345.0, 2842.0, 410.0, 3.14)
    } else if player_team == BgTeamLikeCpp::Horde {
        Position::new(5025.8574, 3674.629, 362.737_12, 4.135_169)
    } else {
        Position::new(5101.284, 2186.564, 373.549, 3.812)
    };
    WgWorldLocationLikeCpp {
        map_id: u32::from(WG_MAP_ID_LIKE_CPP),
        position,
    }
}

fn invite_player_to_war_like_cpp(
    wg: &mut WintergraspStateLikeCpp,
    ctx: &WgQueueSelectCtxLikeCpp,
) -> WgQueueSelectOutcomeLikeCpp {
    use WgPlayerQueueStatusLikeCpp::{InWar, InvitedToWar};
    use WgQueueRejectLikeCpp as Rej;

    if ctx.player_in_flight {
        return wg_queue_reject(Rej::InFlight, false, false);
    }
    if ctx.player_in_arena_or_bg {
        return wg_queue_reject(Rej::InArenaOrBattleground, true, false);
    }
    if ctx.player_level < ctx.min_level {
        return wg_queue_reject(Rej::BelowMinLevel, false, true);
    }
    let idx = ctx.player_team.index();
    if matches!(ctx.queue_status, InvitedToWar | InWar)
        || wg.players_in_war[idx].contains(&ctx.player_guid)
    {
        return wg_queue_reject(Rej::AlreadyInWarOrInvited, false, false);
    }
    if wg.players_in_war[idx].len() >= ctx.max_players_per_team {
        return wg_queue_reject(Rej::TeamFull, false, false);
    }

    wg.set_player_in_war_like_cpp(ctx.player_guid, ctx.player_team, true);
    let teleport_dest = (ctx.player_zone_id != WG_ZONE_ID_LIKE_CPP)
        .then(|| wg_war_join_teleport_dest_like_cpp(wg.defender, ctx.player_team));
    let broken_south = wg.broken_south_towers();
    let stacks = if ctx.player_team == wg.attacker() {
        3_u8.saturating_sub(broken_south)
    } else {
        broken_south
    };
    WgQueueSelectOutcomeLikeCpp {
        close_gossip_menu: true,
        remove_from_queue: false,
        schedule_kick_out: false,
        action: WgQueueActionLikeCpp::JoinedWar {
            teleport_dest,
            recruit_spell_id: WG_SPELL_RECRUIT_LIKE_CPP,
            tower_control_stacks: stacks,
        },
    }
}

/// Exact C++ `npc_wg_queue::OnGossipSelect` (`zone_wintergrasp.cpp:288-305`),
/// `Battlefield::InvitePlayerToWar` (`Battlefield.cpp:237-267`), and
/// `Battlefield::InvitePlayerToQueue` (`Battlefield.cpp:184-191`).
pub fn npc_wg_queue_gossip_select_like_cpp(
    wg: Option<&mut WintergraspStateLikeCpp>,
    ctx: &WgQueueSelectCtxLikeCpp,
) -> WgQueueSelectOutcomeLikeCpp {
    use WgQueueRejectLikeCpp as Rej;
    let Some(wg) = wg else {
        return wg_queue_reject(Rej::NoBattlefield, false, false);
    };
    if wg.war_time {
        return invite_player_to_war_like_cpp(wg, ctx);
    }
    if wg.timer_ms / 1_000 >= WG_START_GROUPING_SECS_LIKE_CPP {
        return wg_queue_reject(Rej::QueueWindowClosed, false, false);
    }
    if ctx.queue_status == WgPlayerQueueStatusLikeCpp::InQueue {
        return wg_queue_reject(Rej::AlreadyInQueue, false, false);
    }
    if ctx.team_queued_count <= ctx.min_players_per_team
        || ctx.other_team_queued_count >= ctx.min_players_per_team
    {
        WgQueueSelectOutcomeLikeCpp {
            close_gossip_menu: true,
            remove_from_queue: false,
            schedule_kick_out: false,
            action: WgQueueActionLikeCpp::JoinedQueue,
        }
    } else {
        wg_queue_reject(Rej::QueueImbalanced, false, false)
    }
}

// ── 2. `npc_wg_spirit_guide` (`zone_wintergrasp.cpp:188-226`) ────────────────

/// C++ `BATTLEFIELD_WG_GRAVEYARD_MAX` & `WGGossipText` (`BattlefieldWG.h:148-160`).
pub const WG_GRAVEYARD_COUNT_LIKE_CPP: usize = 7;
pub const WG_GOSSIPTEXT_GY_KEEP_LIKE_CPP: u32 = 20_070;
pub const WG_GOSSIPTEXT_GY_NE_LIKE_CPP: u32 = 20_071;
pub const WG_GOSSIPTEXT_GY_NW_LIKE_CPP: u32 = 20_072;
pub const WG_GOSSIPTEXT_GY_SW_LIKE_CPP: u32 = 20_073;
pub const WG_GOSSIPTEXT_GY_SE_LIKE_CPP: u32 = 20_074;
pub const WG_GOSSIPTEXT_GY_HORDE_LIKE_CPP: u32 = 20_075;
pub const WG_GOSSIPTEXT_GY_ALLIANCE_LIKE_CPP: u32 = 20_076;

/// C++ `WGGraveyardId` (`BattlefieldWG.h:139-149`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum WgGraveyardIdLikeCpp {
    WorkshopNe = 0,
    WorkshopNw = 1,
    WorkshopSe = 2,
    WorkshopSw = 3,
    Keep = 4,
    Horde = 5,
    Alliance = 6,
}

/// Static Wintergrasp graveyard entry (`BfWGCoordGY`, `BattlefieldWG.cpp:42-60`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WgGraveyardSpecLikeCpp {
    pub id: WgGraveyardIdLikeCpp,
    pub graveyard_id: u32,
    pub gossip_text_id: u32,
    pub default_position: Position,
}

const fn gy(
    id: WgGraveyardIdLikeCpp,
    graveyard_id: u32,
    gossip_text_id: u32,
    pos: [f32; 4],
) -> WgGraveyardSpecLikeCpp {
    WgGraveyardSpecLikeCpp {
        id,
        graveyard_id,
        gossip_text_id,
        default_position: Position {
            x: pos[0],
            y: pos[1],
            z: pos[2],
            orientation: pos[3],
        },
    }
}

/// Exact C++ `WGGraveyard[BATTLEFIELD_WG_GRAVEYARD_MAX]` (`BattlefieldWG.cpp:51-60`).
pub const WG_GRAVEYARDS_LIKE_CPP: [WgGraveyardSpecLikeCpp; WG_GRAVEYARD_COUNT_LIKE_CPP] = [
    gy(
        WgGraveyardIdLikeCpp::WorkshopNe,
        1_329,
        WG_GOSSIPTEXT_GY_NE_LIKE_CPP,
        [5104.75, 2300.94, 368.579, 0.733_038],
    ),
    gy(
        WgGraveyardIdLikeCpp::WorkshopNw,
        1_330,
        WG_GOSSIPTEXT_GY_NW_LIKE_CPP,
        [5099.12, 3466.036, 368.484, 5.317_802],
    ),
    gy(
        WgGraveyardIdLikeCpp::WorkshopSe,
        1_333,
        WG_GOSSIPTEXT_GY_SE_LIKE_CPP,
        [4314.648, 2408.522, 392.642, 6.268_125],
    ),
    gy(
        WgGraveyardIdLikeCpp::WorkshopSw,
        1_334,
        WG_GOSSIPTEXT_GY_SW_LIKE_CPP,
        [4331.716, 3235.695, 390.251, 0.0085],
    ),
    gy(
        WgGraveyardIdLikeCpp::Keep,
        1_285,
        WG_GOSSIPTEXT_GY_KEEP_LIKE_CPP,
        [5537.986, 2897.493, 517.057, 4.819_249],
    ),
    gy(
        WgGraveyardIdLikeCpp::Horde,
        1_331,
        WG_GOSSIPTEXT_GY_HORDE_LIKE_CPP,
        [5032.454, 3711.382, 372.468, 3.971_623],
    ),
    gy(
        WgGraveyardIdLikeCpp::Alliance,
        1_332,
        WG_GOSSIPTEXT_GY_ALLIANCE_LIKE_CPP,
        [5140.79, 2179.12, 390.95, 1.972_22],
    ),
];

/// Resolve the team currently controlling `graveyard` (`BattlefieldWG.cpp:463-475, 670-672, 1127`).
#[must_use]
pub fn wg_graveyard_control_team_like_cpp(
    wg: &WintergraspStateLikeCpp,
    graveyard: WgGraveyardIdLikeCpp,
) -> BgTeamLikeCpp {
    let ws = match graveyard {
        WgGraveyardIdLikeCpp::Horde => return BgTeamLikeCpp::Horde,
        WgGraveyardIdLikeCpp::Alliance => return BgTeamLikeCpp::Alliance,
        WgGraveyardIdLikeCpp::Keep => return wg.defender,
        WgGraveyardIdLikeCpp::WorkshopNe => WgWorkshopLikeCpp::SunkenRingNe,
        WgGraveyardIdLikeCpp::WorkshopNw => WgWorkshopLikeCpp::BrokenTempleNw,
        WgGraveyardIdLikeCpp::WorkshopSe => WgWorkshopLikeCpp::EastsparkSe,
        WgGraveyardIdLikeCpp::WorkshopSw => WgWorkshopLikeCpp::WestsparkSw,
    };
    if wg.war_time {
        wg.workshops[ws as usize]
    } else {
        wg.defender
    }
}

/// Input context for `npc_wg_spirit_guide::OnGossipHello` (`zone_wintergrasp.cpp:192-208`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgSpiritGuideHelloCtxLikeCpp {
    pub creature_is_quest_giver: bool,
    pub player_team: BgTeamLikeCpp,
    pub default_gossip_text_id: u32,
}

/// Exact C++ `npc_wg_spirit_guide::OnGossipHello` (`zone_wintergrasp.cpp:192-208`).
#[must_use]
pub fn npc_wg_spirit_guide_gossip_hello_like_cpp(
    wg: Option<&WintergraspStateLikeCpp>,
    ctx: &WgSpiritGuideHelloCtxLikeCpp,
) -> WgGossipHelloOutcomeLikeCpp {
    let mut out = WgGossipHelloOutcomeLikeCpp {
        prepare_quest_menu: ctx.creature_is_quest_giver,
        world_state_update: None,
        gossip_options: Vec::new(),
        send_gossip_text_id: None,
    };
    let Some(wg) = wg else {
        return out;
    };
    for (idx, spec) in WG_GRAVEYARDS_LIKE_CPP.iter().enumerate() {
        if wg_graveyard_control_team_like_cpp(wg, spec.id) == ctx.player_team {
            out.gossip_options
                .push(WgGossipOptionLikeCpp::trinity_string(
                    spec.gossip_text_id,
                    WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP + idx as u32,
                ));
        }
    }
    out.send_gossip_text_id = Some(ctx.default_gossip_text_id);
    out
}

/// Outcome of `npc_wg_spirit_guide::OnGossipSelect` (`zone_wintergrasp.cpp:210-225`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WgSpiritGuideSelectOutcomeLikeCpp {
    pub close_gossip_menu: bool,
    pub teleport_dest: Option<WgWorldLocationLikeCpp>,
}

/// Exact C++ `npc_wg_spirit_guide::OnGossipSelect` (`zone_wintergrasp.cpp:210-225`).
/// When `world_safe_locs` is `Some(store)`, resolves `graveyard_id` strictly via `store`
/// (returning `None` if absent); when `None`, uses static `WG_GRAVEYARDS_LIKE_CPP` coordinates.
#[must_use]
pub fn npc_wg_spirit_guide_gossip_select_like_cpp(
    wg: Option<&WintergraspStateLikeCpp>,
    player_team: BgTeamLikeCpp,
    action: u32,
    world_safe_locs: Option<&WorldSafeLocStore>,
) -> WgSpiritGuideSelectOutcomeLikeCpp {
    let none = WgSpiritGuideSelectOutcomeLikeCpp {
        close_gossip_menu: true,
        teleport_dest: None,
    };
    let Some(wg) = wg else {
        return none;
    };
    let Some(idx) = action
        .checked_sub(WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP)
        .map(|o| o as usize)
    else {
        return none;
    };
    let Some(spec) = WG_GRAVEYARDS_LIKE_CPP.get(idx) else {
        return none;
    };
    if wg_graveyard_control_team_like_cpp(wg, spec.id) != player_team {
        return none;
    }
    let teleport_dest = match world_safe_locs {
        Some(store) => store
            .get(spec.graveyard_id)
            .map(|l| WgWorldLocationLikeCpp {
                map_id: l.map_id,
                position: l.position,
            }),
        None => Some(WgWorldLocationLikeCpp {
            map_id: u32::from(WG_MAP_ID_LIKE_CPP),
            position: spec.default_position,
        }),
    };
    WgSpiritGuideSelectOutcomeLikeCpp {
        close_gossip_menu: true,
        teleport_dest,
    }
}

#[cfg(test)]
#[path = "../unit_tests/wintergrasp_scripts_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "../unit_tests/wintergrasp_scripts_world_tests.rs"]
mod world_tests;
