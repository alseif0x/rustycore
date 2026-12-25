// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.212 live RBAC-gated GM `.command` / `!command` framework
//! (`Chat.cpp:162-198`, `cs_*.cpp`).

mod player_and_combat;
mod tickets;
mod world_and_tele;

use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_data::{
    RBAC_PERM_COMMAND_ADDITEM, RBAC_PERM_COMMAND_APPEAR, RBAC_PERM_COMMAND_AURA,
    RBAC_PERM_COMMAND_CHEAT_CASTTIME, RBAC_PERM_COMMAND_CHEAT_COOLDOWN,
    RBAC_PERM_COMMAND_CHEAT_GOD, RBAC_PERM_COMMAND_CHEAT_POWER, RBAC_PERM_COMMAND_CHEAT_STATUS,
    RBAC_PERM_COMMAND_CHEAT_TAXI, RBAC_PERM_COMMAND_CHEAT_WATERWALK, RBAC_PERM_COMMAND_COMMANDS,
    RBAC_PERM_COMMAND_COOLDOWN, RBAC_PERM_COMMAND_DAMAGE, RBAC_PERM_COMMAND_DIE,
    RBAC_PERM_COMMAND_GM, RBAC_PERM_COMMAND_GM_FLY, RBAC_PERM_COMMAND_GM_VISIBLE,
    RBAC_PERM_COMMAND_GO, RBAC_PERM_COMMAND_GPS, RBAC_PERM_COMMAND_HELP, RBAC_PERM_COMMAND_LEARN,
    RBAC_PERM_COMMAND_LEVELUP, RBAC_PERM_COMMAND_MODIFY_ENERGY, RBAC_PERM_COMMAND_MODIFY_HP,
    RBAC_PERM_COMMAND_MODIFY_MANA, RBAC_PERM_COMMAND_MODIFY_MONEY, RBAC_PERM_COMMAND_MODIFY_RAGE,
    RBAC_PERM_COMMAND_MODIFY_RUNICPOWER, RBAC_PERM_COMMAND_MODIFY_SCALE,
    RBAC_PERM_COMMAND_MODIFY_SPEED, RBAC_PERM_COMMAND_NPC_INFO, RBAC_PERM_COMMAND_QUEST_ADD,
    RBAC_PERM_COMMAND_QUEST_COMPLETE, RBAC_PERM_COMMAND_QUEST_REMOVE, RBAC_PERM_COMMAND_REVIVE,
    RBAC_PERM_COMMAND_SAVE, RBAC_PERM_COMMAND_SERVER_INFO, RBAC_PERM_COMMAND_SUMMON,
    RBAC_PERM_COMMAND_TELE, RBAC_PERM_COMMAND_TICKET_BUG_ASSIGN,
    RBAC_PERM_COMMAND_TICKET_BUG_CLOSE, RBAC_PERM_COMMAND_TICKET_BUG_CLOSEDLIST,
    RBAC_PERM_COMMAND_TICKET_BUG_COMMENT, RBAC_PERM_COMMAND_TICKET_BUG_DELETE,
    RBAC_PERM_COMMAND_TICKET_BUG_LIST, RBAC_PERM_COMMAND_TICKET_BUG_UNASSIGN,
    RBAC_PERM_COMMAND_TICKET_BUG_VIEW, RBAC_PERM_COMMAND_TICKET_COMPLAINT_ASSIGN,
    RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSE, RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSEDLIST,
    RBAC_PERM_COMMAND_TICKET_COMPLAINT_COMMENT, RBAC_PERM_COMMAND_TICKET_COMPLAINT_DELETE,
    RBAC_PERM_COMMAND_TICKET_COMPLAINT_LIST, RBAC_PERM_COMMAND_TICKET_COMPLAINT_UNASSIGN,
    RBAC_PERM_COMMAND_TICKET_COMPLAINT_VIEW, RBAC_PERM_COMMAND_TICKET_RESET_ALL,
    RBAC_PERM_COMMAND_TICKET_RESET_BUG, RBAC_PERM_COMMAND_TICKET_RESET_COMPLAINT,
    RBAC_PERM_COMMAND_TICKET_RESET_SUGGESTION, RBAC_PERM_COMMAND_TICKET_SUGGESTION_ASSIGN,
    RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSE, RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSEDLIST,
    RBAC_PERM_COMMAND_TICKET_SUGGESTION_COMMENT, RBAC_PERM_COMMAND_TICKET_SUGGESTION_DELETE,
    RBAC_PERM_COMMAND_TICKET_SUGGESTION_LIST, RBAC_PERM_COMMAND_TICKET_SUGGESTION_UNASSIGN,
    RBAC_PERM_COMMAND_TICKET_SUGGESTION_VIEW, RBAC_PERM_COMMAND_TICKET_TOGGLESYSTEM,
    RBAC_PERM_COMMAND_UNAURA, RBAC_PERM_COMMAND_UNLEARN,
    RBAC_PERM_COMMAND_WCHANGE, RBAC_PERM_COMMANDS_NOTIFY_COMMAND_NOT_FOUND_ERROR,
};
use wow_packet::packets::chat::{ChatMsg, ChatPkt};
use wow_world_entities::{
    CombatSessionHostLikeCpp, CorpseHostLikeCpp, CreatureSpawnCatalogsLikeCpp,
    PlayerTeleportHostLikeCpp, ResurrectionOperationCatalogs,
};
use wow_world_inventory::{ItemSessionHostLikeCpp, VendorSessionHostLikeCpp};
use wow_world_lifecycle::PlayerSaveHostLikeCpp;
use wow_world_quest::{QuestItemStorageHostLikeCpp, QuestSessionHostLikeCpp};
use wow_world_social::command_parser::{
    GmCommandDescriptorLikeCpp, GmCommandResolutionLikeCpp, escape_sys_message_lines_like_cpp,
    resolve_gm_command_like_cpp, strip_gm_command_prefix_like_cpp,
};
use wow_world_spell::{
    AuraHostLikeCpp, PlayerCastHostLikeCpp, SpellStateHostLikeCpp, SpellbookHostLikeCpp,
    TalentHostLikeCpp,
};

use crate::{
    CreatureDamageHostLikeCpp, LoadedItemModsHostLikeCpp, SessionLifecycleHostLikeCpp,
    TrainerSessionHostLikeCpp,
};

const LANG_UNIVERSAL_SYSTEM_LIKE_CPP: u32 = 0;

/// Borrowed process catalogs required by GM commands.
#[derive(Clone, Copy)]
pub struct GmCommandCatalogsLikeCpp<'a> {
    pub creature_spawns: &'a CreatureSpawnCatalogsLikeCpp,
    pub item_guid_generator: &'a ObjectGuidGenerator,
    pub resurrection: ResurrectionOperationCatalogs<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GmCommandIdLikeCpp {
    Help,
    Commands,
    Gm,
    GmVisible,
    GmFly,
    ServerInfo,
    Gps,
    Tele,
    GoXyz,
    Appear,
    Summon,
    NpcInfo,
    Wchange,
    Save,
    LevelUp,
    ModifyMoney,
    ModifyHp,
    ModifyMana,
    ModifyRage,
    ModifyEnergy,
    ModifyRunicPower,
    ModifySpeed,
    ModifyScale,
    AddItem,
    Learn,
    Unlearn,
    Aura,
    Unaura,
    Cooldown,
    QuestAdd,
    QuestComplete,
    QuestRemove,
    Revive,
    Die,
    Damage,
    CheatGod,
    CheatCasttime,
    CheatCooldown,
    CheatPower,
    CheatTaxi,
    CheatWaterwalk,
    CheatStatus,
    TicketBugList,
    TicketBugClosedList,
    TicketBugView,
    TicketBugAssign,
    TicketBugUnassign,
    TicketBugComment,
    TicketBugClose,
    TicketBugDelete,
    TicketComplaintList,
    TicketComplaintClosedList,
    TicketComplaintView,
    TicketComplaintAssign,
    TicketComplaintUnassign,
    TicketComplaintComment,
    TicketComplaintClose,
    TicketComplaintDelete,
    TicketSuggestionList,
    TicketSuggestionClosedList,
    TicketSuggestionView,
    TicketSuggestionAssign,
    TicketSuggestionUnassign,
    TicketSuggestionComment,
    TicketSuggestionClose,
    TicketSuggestionDelete,
    TicketResetAll,
    TicketResetBug,
    TicketResetComplaint,
    TicketResetSuggestion,
    TicketToggleSystem,
}

const GM_COMMANDS_LIKE_CPP: &[GmCommandDescriptorLikeCpp<GmCommandIdLikeCpp>] = &[
    GmCommandDescriptorLikeCpp {
        path: "help",
        permission: RBAC_PERM_COMMAND_HELP,
        help: ".help [command] - Display usage help for available commands.",
        id: GmCommandIdLikeCpp::Help,
    },
    GmCommandDescriptorLikeCpp {
        path: "commands",
        permission: RBAC_PERM_COMMAND_COMMANDS,
        help: ".commands - List commands available to your account.",
        id: GmCommandIdLikeCpp::Commands,
    },
    GmCommandDescriptorLikeCpp {
        path: "gm",
        permission: RBAC_PERM_COMMAND_GM,
        help: ".gm [on|off] - Display or toggle GameMaster mode.",
        id: GmCommandIdLikeCpp::Gm,
    },
    GmCommandDescriptorLikeCpp {
        path: "gm visible",
        permission: RBAC_PERM_COMMAND_GM_VISIBLE,
        help: ".gm visible [on|off] - Display or toggle GM visibility.",
        id: GmCommandIdLikeCpp::GmVisible,
    },
    GmCommandDescriptorLikeCpp {
        path: "gm fly",
        permission: RBAC_PERM_COMMAND_GM_FLY,
        help: ".gm fly [on|off] - Enable or disable GM flight mode.",
        id: GmCommandIdLikeCpp::GmFly,
    },
    GmCommandDescriptorLikeCpp {
        path: "server info",
        permission: RBAC_PERM_COMMAND_SERVER_INFO,
        help: ".server info - Show server revision and online population.",
        id: GmCommandIdLikeCpp::ServerInfo,
    },
    GmCommandDescriptorLikeCpp {
        path: "gps",
        permission: RBAC_PERM_COMMAND_GPS,
        help: ".gps - Display map, zone, area, and coordinates.",
        id: GmCommandIdLikeCpp::Gps,
    },
    GmCommandDescriptorLikeCpp {
        path: "tele",
        permission: RBAC_PERM_COMMAND_TELE,
        help: ".tele <location> - Teleport to a named world.game_tele location.",
        id: GmCommandIdLikeCpp::Tele,
    },
    GmCommandDescriptorLikeCpp {
        path: "go xyz",
        permission: RBAC_PERM_COMMAND_GO,
        help: ".go xyz <x> <y> <z> [map_id] [orientation] - Teleport to exact coordinates.",
        id: GmCommandIdLikeCpp::GoXyz,
    },
    GmCommandDescriptorLikeCpp {
        path: "appear",
        permission: RBAC_PERM_COMMAND_APPEAR,
        help: ".appear <player> - Teleport to an online player's location.",
        id: GmCommandIdLikeCpp::Appear,
    },
    GmCommandDescriptorLikeCpp {
        path: "summon",
        permission: RBAC_PERM_COMMAND_SUMMON,
        help: ".summon <player> - Summon an online player to your location.",
        id: GmCommandIdLikeCpp::Summon,
    },
    GmCommandDescriptorLikeCpp {
        path: "npc info",
        permission: RBAC_PERM_COMMAND_NPC_INFO,
        help: ".npc info - Inspect the currently selected creature.",
        id: GmCommandIdLikeCpp::NpcInfo,
    },
    GmCommandDescriptorLikeCpp {
        path: "wchange",
        permission: RBAC_PERM_COMMAND_WCHANGE,
        help: ".wchange <type> <intensity> - Override current zone weather.",
        id: GmCommandIdLikeCpp::Wchange,
    },
    GmCommandDescriptorLikeCpp {
        path: "save",
        permission: RBAC_PERM_COMMAND_SAVE,
        help: ".save - Save your character to the database.",
        id: GmCommandIdLikeCpp::Save,
    },
    GmCommandDescriptorLikeCpp {
        path: "levelup",
        permission: RBAC_PERM_COMMAND_LEVELUP,
        help: ".levelup [delta] - Increase or decrease character level.",
        id: GmCommandIdLikeCpp::LevelUp,
    },
    GmCommandDescriptorLikeCpp {
        path: "modify money",
        permission: RBAC_PERM_COMMAND_MODIFY_MONEY,
        help: ".modify money <copper_delta> - Add or remove copper.",
        id: GmCommandIdLikeCpp::ModifyMoney,
    },
    GmCommandDescriptorLikeCpp {
        path: "modify hp",
        permission: RBAC_PERM_COMMAND_MODIFY_HP,
        help: ".modify hp <value> - Set current and max health.",
        id: GmCommandIdLikeCpp::ModifyHp,
    },
    GmCommandDescriptorLikeCpp {
        path: "modify mana",
        permission: RBAC_PERM_COMMAND_MODIFY_MANA,
        help: ".modify mana <value> - Set current and max mana.",
        id: GmCommandIdLikeCpp::ModifyMana,
    },
    GmCommandDescriptorLikeCpp {
        path: "modify rage",
        permission: RBAC_PERM_COMMAND_MODIFY_RAGE,
        help: ".modify rage <value> - Set rage (in points, scaled x10).",
        id: GmCommandIdLikeCpp::ModifyRage,
    },
    GmCommandDescriptorLikeCpp {
        path: "modify energy",
        permission: RBAC_PERM_COMMAND_MODIFY_ENERGY,
        help: ".modify energy <value> - Set current energy.",
        id: GmCommandIdLikeCpp::ModifyEnergy,
    },
    GmCommandDescriptorLikeCpp {
        path: "modify runicpower",
        permission: RBAC_PERM_COMMAND_MODIFY_RUNICPOWER,
        help: ".modify runicpower <value> - Set runic power (in points, scaled x10).",
        id: GmCommandIdLikeCpp::ModifyRunicPower,
    },
    GmCommandDescriptorLikeCpp {
        path: "modify speed",
        permission: RBAC_PERM_COMMAND_MODIFY_SPEED,
        help: ".modify speed <rate> - Set movement speed multiplier (0.1-50.0).",
        id: GmCommandIdLikeCpp::ModifySpeed,
    },
    GmCommandDescriptorLikeCpp {
        path: "modify scale",
        permission: RBAC_PERM_COMMAND_MODIFY_SCALE,
        help: ".modify scale <scale> - Set object scale (0.1-10.0).",
        id: GmCommandIdLikeCpp::ModifyScale,
    },
    GmCommandDescriptorLikeCpp {
        path: "additem",
        permission: RBAC_PERM_COMMAND_ADDITEM,
        help: ".additem <item_id|link> [count] - Add items to your inventory.",
        id: GmCommandIdLikeCpp::AddItem,
    },
    GmCommandDescriptorLikeCpp {
        path: "learn",
        permission: RBAC_PERM_COMMAND_LEARN,
        help: ".learn <spell_id|link> - Learn a spell.",
        id: GmCommandIdLikeCpp::Learn,
    },
    GmCommandDescriptorLikeCpp {
        path: "unlearn",
        permission: RBAC_PERM_COMMAND_UNLEARN,
        help: ".unlearn <spell_id|link> - Unlearn a spell.",
        id: GmCommandIdLikeCpp::Unlearn,
    },
    GmCommandDescriptorLikeCpp {
        path: "aura",
        permission: RBAC_PERM_COMMAND_AURA,
        help: ".aura <spell_id|link> - Apply a spell aura to yourself.",
        id: GmCommandIdLikeCpp::Aura,
    },
    GmCommandDescriptorLikeCpp {
        path: "unaura",
        permission: RBAC_PERM_COMMAND_UNAURA,
        help: ".unaura <spell_id|link|all> - Remove one or all auras.",
        id: GmCommandIdLikeCpp::Unaura,
    },
    GmCommandDescriptorLikeCpp {
        path: "cooldown",
        permission: RBAC_PERM_COMMAND_COOLDOWN,
        help: ".cooldown [spell_id] - Clear all or one spell cooldown.",
        id: GmCommandIdLikeCpp::Cooldown,
    },
    GmCommandDescriptorLikeCpp {
        path: "quest add",
        permission: RBAC_PERM_COMMAND_QUEST_ADD,
        help: ".quest add <quest_id|link> - Add a quest to your quest log.",
        id: GmCommandIdLikeCpp::QuestAdd,
    },
    GmCommandDescriptorLikeCpp {
        path: "quest complete",
        permission: RBAC_PERM_COMMAND_QUEST_COMPLETE,
        help: ".quest complete <quest_id|link> - Mark an active quest complete.",
        id: GmCommandIdLikeCpp::QuestComplete,
    },
    GmCommandDescriptorLikeCpp {
        path: "quest remove",
        permission: RBAC_PERM_COMMAND_QUEST_REMOVE,
        help: ".quest remove <quest_id|link> - Remove a quest from your quest log.",
        id: GmCommandIdLikeCpp::QuestRemove,
    },
    GmCommandDescriptorLikeCpp {
        path: "revive",
        permission: RBAC_PERM_COMMAND_REVIVE,
        help: ".revive - Resurrect yourself at full health.",
        id: GmCommandIdLikeCpp::Revive,
    },
    GmCommandDescriptorLikeCpp {
        path: "die",
        permission: RBAC_PERM_COMMAND_DIE,
        help: ".die - Kill your selected target or yourself.",
        id: GmCommandIdLikeCpp::Die,
    },
    GmCommandDescriptorLikeCpp {
        path: "damage",
        permission: RBAC_PERM_COMMAND_DAMAGE,
        help: ".damage <amount> - Deal damage to your selected target or yourself.",
        id: GmCommandIdLikeCpp::Damage,
    },
    GmCommandDescriptorLikeCpp {
        path: "cheat god",
        permission: RBAC_PERM_COMMAND_CHEAT_GOD,
        help: ".cheat god [on|off] - Toggle invulnerability cheat.",
        id: GmCommandIdLikeCpp::CheatGod,
    },
    GmCommandDescriptorLikeCpp {
        path: "cheat casttime",
        permission: RBAC_PERM_COMMAND_CHEAT_CASTTIME,
        help: ".cheat casttime [on|off] - Toggle instant cast cheat.",
        id: GmCommandIdLikeCpp::CheatCasttime,
    },
    GmCommandDescriptorLikeCpp {
        path: "cheat cooldown",
        permission: RBAC_PERM_COMMAND_CHEAT_COOLDOWN,
        help: ".cheat cooldown [on|off] - Toggle no-cooldown cheat.",
        id: GmCommandIdLikeCpp::CheatCooldown,
    },
    GmCommandDescriptorLikeCpp {
        path: "cheat power",
        permission: RBAC_PERM_COMMAND_CHEAT_POWER,
        help: ".cheat power [on|off] - Toggle zero power cost cheat.",
        id: GmCommandIdLikeCpp::CheatPower,
    },
    GmCommandDescriptorLikeCpp {
        path: "cheat taxi",
        permission: RBAC_PERM_COMMAND_CHEAT_TAXI,
        help: ".cheat taxi [on|off] - Toggle all flight paths cheat.",
        id: GmCommandIdLikeCpp::CheatTaxi,
    },
    GmCommandDescriptorLikeCpp {
        path: "cheat waterwalk",
        permission: RBAC_PERM_COMMAND_CHEAT_WATERWALK,
        help: ".cheat waterwalk [on|off] - Toggle water-walking cheat.",
        id: GmCommandIdLikeCpp::CheatWaterwalk,
    },
    GmCommandDescriptorLikeCpp {
        path: "cheat status",
        permission: RBAC_PERM_COMMAND_CHEAT_STATUS,
        help: ".cheat status - Show active GM cheat flags.",
        id: GmCommandIdLikeCpp::CheatStatus,
    },
    GmCommandDescriptorLikeCpp { path: "ticket bug list", permission: RBAC_PERM_COMMAND_TICKET_BUG_LIST, help: ".ticket bug list - List open bug tickets.", id: GmCommandIdLikeCpp::TicketBugList },
    GmCommandDescriptorLikeCpp { path: "ticket bug closedlist", permission: RBAC_PERM_COMMAND_TICKET_BUG_CLOSEDLIST, help: ".ticket bug closedlist - List closed bug tickets.", id: GmCommandIdLikeCpp::TicketBugClosedList },
    GmCommandDescriptorLikeCpp { path: "ticket bug view", permission: RBAC_PERM_COMMAND_TICKET_BUG_VIEW, help: ".ticket bug view <id> - View bug ticket details.", id: GmCommandIdLikeCpp::TicketBugView },
    GmCommandDescriptorLikeCpp { path: "ticket bug assign", permission: RBAC_PERM_COMMAND_TICKET_BUG_ASSIGN, help: ".ticket bug assign <id> <gm> - Assign bug ticket.", id: GmCommandIdLikeCpp::TicketBugAssign },
    GmCommandDescriptorLikeCpp { path: "ticket bug unassign", permission: RBAC_PERM_COMMAND_TICKET_BUG_UNASSIGN, help: ".ticket bug unassign <id> - Unassign bug ticket.", id: GmCommandIdLikeCpp::TicketBugUnassign },
    GmCommandDescriptorLikeCpp { path: "ticket bug comment", permission: RBAC_PERM_COMMAND_TICKET_BUG_COMMENT, help: ".ticket bug comment <id> <text> - Comment on bug ticket.", id: GmCommandIdLikeCpp::TicketBugComment },
    GmCommandDescriptorLikeCpp { path: "ticket bug close", permission: RBAC_PERM_COMMAND_TICKET_BUG_CLOSE, help: ".ticket bug close <id> - Close bug ticket.", id: GmCommandIdLikeCpp::TicketBugClose },
    GmCommandDescriptorLikeCpp { path: "ticket bug delete", permission: RBAC_PERM_COMMAND_TICKET_BUG_DELETE, help: ".ticket bug delete <id> - Delete closed bug ticket.", id: GmCommandIdLikeCpp::TicketBugDelete },
    GmCommandDescriptorLikeCpp { path: "ticket complaint list", permission: RBAC_PERM_COMMAND_TICKET_COMPLAINT_LIST, help: ".ticket complaint list - List open complaint tickets.", id: GmCommandIdLikeCpp::TicketComplaintList },
    GmCommandDescriptorLikeCpp { path: "ticket complaint closedlist", permission: RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSEDLIST, help: ".ticket complaint closedlist - List closed complaint tickets.", id: GmCommandIdLikeCpp::TicketComplaintClosedList },
    GmCommandDescriptorLikeCpp { path: "ticket complaint view", permission: RBAC_PERM_COMMAND_TICKET_COMPLAINT_VIEW, help: ".ticket complaint view <id> - View complaint ticket details.", id: GmCommandIdLikeCpp::TicketComplaintView },
    GmCommandDescriptorLikeCpp { path: "ticket complaint assign", permission: RBAC_PERM_COMMAND_TICKET_COMPLAINT_ASSIGN, help: ".ticket complaint assign <id> <gm> - Assign complaint ticket.", id: GmCommandIdLikeCpp::TicketComplaintAssign },
    GmCommandDescriptorLikeCpp { path: "ticket complaint unassign", permission: RBAC_PERM_COMMAND_TICKET_COMPLAINT_UNASSIGN, help: ".ticket complaint unassign <id> - Unassign complaint ticket.", id: GmCommandIdLikeCpp::TicketComplaintUnassign },
    GmCommandDescriptorLikeCpp { path: "ticket complaint comment", permission: RBAC_PERM_COMMAND_TICKET_COMPLAINT_COMMENT, help: ".ticket complaint comment <id> <text> - Comment on complaint ticket.", id: GmCommandIdLikeCpp::TicketComplaintComment },
    GmCommandDescriptorLikeCpp { path: "ticket complaint close", permission: RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSE, help: ".ticket complaint close <id> - Close complaint ticket.", id: GmCommandIdLikeCpp::TicketComplaintClose },
    GmCommandDescriptorLikeCpp { path: "ticket complaint delete", permission: RBAC_PERM_COMMAND_TICKET_COMPLAINT_DELETE, help: ".ticket complaint delete <id> - Delete closed complaint ticket.", id: GmCommandIdLikeCpp::TicketComplaintDelete },
    GmCommandDescriptorLikeCpp { path: "ticket suggestion list", permission: RBAC_PERM_COMMAND_TICKET_SUGGESTION_LIST, help: ".ticket suggestion list - List open suggestion tickets.", id: GmCommandIdLikeCpp::TicketSuggestionList },
    GmCommandDescriptorLikeCpp { path: "ticket suggestion closedlist", permission: RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSEDLIST, help: ".ticket suggestion closedlist - List closed suggestion tickets.", id: GmCommandIdLikeCpp::TicketSuggestionClosedList },
    GmCommandDescriptorLikeCpp { path: "ticket suggestion view", permission: RBAC_PERM_COMMAND_TICKET_SUGGESTION_VIEW, help: ".ticket suggestion view <id> - View suggestion ticket details.", id: GmCommandIdLikeCpp::TicketSuggestionView },
    GmCommandDescriptorLikeCpp { path: "ticket suggestion assign", permission: RBAC_PERM_COMMAND_TICKET_SUGGESTION_ASSIGN, help: ".ticket suggestion assign <id> <gm> - Assign suggestion ticket.", id: GmCommandIdLikeCpp::TicketSuggestionAssign },
    GmCommandDescriptorLikeCpp { path: "ticket suggestion unassign", permission: RBAC_PERM_COMMAND_TICKET_SUGGESTION_UNASSIGN, help: ".ticket suggestion unassign <id> - Unassign suggestion ticket.", id: GmCommandIdLikeCpp::TicketSuggestionUnassign },
    GmCommandDescriptorLikeCpp { path: "ticket suggestion comment", permission: RBAC_PERM_COMMAND_TICKET_SUGGESTION_COMMENT, help: ".ticket suggestion comment <id> <text> - Comment on suggestion ticket.", id: GmCommandIdLikeCpp::TicketSuggestionComment },
    GmCommandDescriptorLikeCpp { path: "ticket suggestion close", permission: RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSE, help: ".ticket suggestion close <id> - Close suggestion ticket.", id: GmCommandIdLikeCpp::TicketSuggestionClose },
    GmCommandDescriptorLikeCpp { path: "ticket suggestion delete", permission: RBAC_PERM_COMMAND_TICKET_SUGGESTION_DELETE, help: ".ticket suggestion delete <id> - Delete closed suggestion ticket.", id: GmCommandIdLikeCpp::TicketSuggestionDelete },
    GmCommandDescriptorLikeCpp { path: "ticket reset all", permission: RBAC_PERM_COMMAND_TICKET_RESET_ALL, help: ".ticket reset all - Reset all closed ticket tables.", id: GmCommandIdLikeCpp::TicketResetAll },
    GmCommandDescriptorLikeCpp { path: "ticket reset bug", permission: RBAC_PERM_COMMAND_TICKET_RESET_BUG, help: ".ticket reset bug - Reset closed bug tickets.", id: GmCommandIdLikeCpp::TicketResetBug },
    GmCommandDescriptorLikeCpp { path: "ticket reset complaint", permission: RBAC_PERM_COMMAND_TICKET_RESET_COMPLAINT, help: ".ticket reset complaint - Reset closed complaint tickets.", id: GmCommandIdLikeCpp::TicketResetComplaint },
    GmCommandDescriptorLikeCpp { path: "ticket reset suggestion", permission: RBAC_PERM_COMMAND_TICKET_RESET_SUGGESTION, help: ".ticket reset suggestion - Reset closed suggestion tickets.", id: GmCommandIdLikeCpp::TicketResetSuggestion },
    GmCommandDescriptorLikeCpp { path: "ticket togglesystem", permission: RBAC_PERM_COMMAND_TICKET_TOGGLESYSTEM, help: ".ticket togglesystem - Toggle live customer support ticket system.", id: GmCommandIdLikeCpp::TicketToggleSystem },
];

/// C++ `ChatHandler::ParseCommands` + `ChatHandler::_ParseCommands`
/// (`Chat.cpp:162-198`).
///
/// Returns `true` when the chat message was consumed as a command (either
/// executed or reported as an error to an authorized GM), or `false` when it
/// must pass through as ordinary chat (regular chat text, or unauthorized
/// player lacking `RBAC_PERM_COMMANDS_NOTIFY_COMMAND_NOT_FOUND_ERROR = 33`).
pub async fn try_execute_gm_command_like_cpp<H>(
    host: &mut H,
    catalogs: GmCommandCatalogsLikeCpp<'_>,
    raw_chat_text: &str,
) -> bool
where
    H: PlayerTeleportHostLikeCpp
        + CombatSessionHostLikeCpp
        + CorpseHostLikeCpp
        + PlayerCastHostLikeCpp
        + SpellStateHostLikeCpp
        + SpellbookHostLikeCpp
        + AuraHostLikeCpp
        + TalentHostLikeCpp
        + QuestSessionHostLikeCpp
        + QuestItemStorageHostLikeCpp
        + ItemSessionHostLikeCpp
        + VendorSessionHostLikeCpp
        + PlayerSaveHostLikeCpp
        + SessionLifecycleHostLikeCpp
        + CreatureDamageHostLikeCpp
        + LoadedItemModsHostLikeCpp
        + TrainerSessionHostLikeCpp
        + Send,
{
    let Some(command_line) = strip_gm_command_prefix_like_cpp(raw_chat_text) else {
        return false;
    };

    let resolution = {
        let hub = host.hub_ref();
        resolve_gm_command_like_cpp(command_line, GM_COMMANDS_LIKE_CPP, |perm| {
            hub.has_rbac_permission_like_cpp(perm)
        })
    };

    match resolution {
        GmCommandResolutionLikeCpp::Matched { descriptor, args } => {
            let reply = execute_matched_gm_command_like_cpp(host, catalogs, descriptor.id, &args)
                .await;
            if !reply.is_empty() {
                send_gm_sys_message_like_cpp(host, &reply);
            }
            true
        }
        GmCommandResolutionLikeCpp::Ambiguous { token, candidates } => {
            let msg = format!(
                "Ambiguous command '{token}'. Possible subcommands: {}",
                candidates.join(", ")
            );
            send_gm_sys_message_like_cpp(host, &msg);
            true
        }
        GmCommandResolutionLikeCpp::NotFound => {
            if !host
                .hub_ref()
                .has_rbac_permission_like_cpp(RBAC_PERM_COMMANDS_NOTIFY_COMMAND_NOT_FOUND_ERROR)
            {
                return false;
            }
            send_gm_sys_message_like_cpp(host, "There is no such command.");
            true
        }
    }
}

async fn execute_matched_gm_command_like_cpp<H>(
    host: &mut H,
    catalogs: GmCommandCatalogsLikeCpp<'_>,
    cmd: GmCommandIdLikeCpp,
    args: &str,
) -> String
where
    H: PlayerTeleportHostLikeCpp
        + CombatSessionHostLikeCpp
        + CorpseHostLikeCpp
        + PlayerCastHostLikeCpp
        + SpellStateHostLikeCpp
        + SpellbookHostLikeCpp
        + AuraHostLikeCpp
        + TalentHostLikeCpp
        + QuestSessionHostLikeCpp
        + QuestItemStorageHostLikeCpp
        + ItemSessionHostLikeCpp
        + VendorSessionHostLikeCpp
        + PlayerSaveHostLikeCpp
        + SessionLifecycleHostLikeCpp
        + CreatureDamageHostLikeCpp
        + LoadedItemModsHostLikeCpp
        + TrainerSessionHostLikeCpp
        + Send,
{
    match cmd {
        GmCommandIdLikeCpp::Help => handle_help_command(host, args),
        GmCommandIdLikeCpp::Commands => handle_commands_list(host),
        GmCommandIdLikeCpp::Gm => world_and_tele::handle_gm_mode(host, args),
        GmCommandIdLikeCpp::GmVisible => world_and_tele::handle_gm_visible(host, args),
        GmCommandIdLikeCpp::GmFly => world_and_tele::handle_gm_fly(host, args),
        GmCommandIdLikeCpp::ServerInfo => world_and_tele::handle_server_info(host),
        GmCommandIdLikeCpp::Gps => world_and_tele::handle_gps(host),
        GmCommandIdLikeCpp::Tele => world_and_tele::handle_tele(host, args).await,
        GmCommandIdLikeCpp::GoXyz => world_and_tele::handle_go_xyz(host, args).await,
        GmCommandIdLikeCpp::Appear => world_and_tele::handle_appear(host, args).await,
        GmCommandIdLikeCpp::Summon => world_and_tele::handle_summon(host, args),
        GmCommandIdLikeCpp::NpcInfo => world_and_tele::handle_npc_info(host),
        GmCommandIdLikeCpp::Wchange => {
            wow_world_social::execute_gm_wchange_args_like_cpp(&host.hub_ref(), args)
        }
        GmCommandIdLikeCpp::Save => world_and_tele::handle_save(host, catalogs).await,
        GmCommandIdLikeCpp::LevelUp => player_and_combat::handle_levelup(host, args),
        GmCommandIdLikeCpp::ModifyMoney => player_and_combat::handle_modify_money(host, args),
        GmCommandIdLikeCpp::ModifyHp => player_and_combat::handle_modify_hp(host, args),
        GmCommandIdLikeCpp::ModifyMana => {
            player_and_combat::handle_modify_power(host, wow_constants::PowerType::Mana, 1, args)
        }
        GmCommandIdLikeCpp::ModifyRage => {
            player_and_combat::handle_modify_power(host, wow_constants::PowerType::Rage, 10, args)
        }
        GmCommandIdLikeCpp::ModifyEnergy => {
            player_and_combat::handle_modify_power(host, wow_constants::PowerType::Energy, 1, args)
        }
        GmCommandIdLikeCpp::ModifyRunicPower => player_and_combat::handle_modify_power(
            host,
            wow_constants::PowerType::RunicPower,
            10,
            args,
        ),
        GmCommandIdLikeCpp::ModifySpeed => player_and_combat::handle_modify_speed(host, args),
        GmCommandIdLikeCpp::ModifyScale => player_and_combat::handle_modify_scale(host, args),
        GmCommandIdLikeCpp::AddItem => player_and_combat::handle_additem(host, catalogs, args).await,
        GmCommandIdLikeCpp::Learn => player_and_combat::handle_learn(host, args),
        GmCommandIdLikeCpp::Unlearn => player_and_combat::handle_unlearn(host, args),
        GmCommandIdLikeCpp::Aura => player_and_combat::handle_aura(host, args),
        GmCommandIdLikeCpp::Unaura => player_and_combat::handle_unaura(host, args),
        GmCommandIdLikeCpp::Cooldown => player_and_combat::handle_cooldown(host, args),
        GmCommandIdLikeCpp::QuestAdd => player_and_combat::handle_quest_add(host, args),
        GmCommandIdLikeCpp::QuestComplete => player_and_combat::handle_quest_complete(host, args),
        GmCommandIdLikeCpp::QuestRemove => player_and_combat::handle_quest_remove(host, args),
        GmCommandIdLikeCpp::Revive => player_and_combat::handle_revive(host, catalogs).await,
        GmCommandIdLikeCpp::Die => player_and_combat::handle_die(host, catalogs).await,
        GmCommandIdLikeCpp::Damage => player_and_combat::handle_damage(host, catalogs, args).await,
        GmCommandIdLikeCpp::CheatGod => player_and_combat::handle_cheat_toggle(host, "god", args),
        GmCommandIdLikeCpp::CheatCasttime => {
            player_and_combat::handle_cheat_toggle(host, "casttime", args)
        }
        GmCommandIdLikeCpp::CheatCooldown => {
            player_and_combat::handle_cheat_toggle(host, "cooldown", args)
        }
        GmCommandIdLikeCpp::CheatPower => {
            player_and_combat::handle_cheat_toggle(host, "power", args)
        }
        GmCommandIdLikeCpp::CheatTaxi => player_and_combat::handle_cheat_toggle(host, "taxi", args),
        GmCommandIdLikeCpp::CheatWaterwalk => {
            player_and_combat::handle_cheat_toggle(host, "waterwalk", args)
        }
        GmCommandIdLikeCpp::CheatStatus => player_and_combat::handle_cheat_status(host),
        GmCommandIdLikeCpp::TicketBugList => tickets::handle_ticket_list(wow_persistence::SupportTicketKindLikeCpp::Bug, false),
        GmCommandIdLikeCpp::TicketBugClosedList => tickets::handle_ticket_list(wow_persistence::SupportTicketKindLikeCpp::Bug, true),
        GmCommandIdLikeCpp::TicketBugView => tickets::handle_ticket_view(wow_persistence::SupportTicketKindLikeCpp::Bug, args),
        GmCommandIdLikeCpp::TicketBugAssign => tickets::handle_ticket_assign(host, wow_persistence::SupportTicketKindLikeCpp::Bug, args).await,
        GmCommandIdLikeCpp::TicketBugUnassign => tickets::handle_ticket_unassign(host, wow_persistence::SupportTicketKindLikeCpp::Bug, args).await,
        GmCommandIdLikeCpp::TicketBugComment => tickets::handle_ticket_comment(host, wow_persistence::SupportTicketKindLikeCpp::Bug, args).await,
        GmCommandIdLikeCpp::TicketBugClose => tickets::handle_ticket_close(host, wow_persistence::SupportTicketKindLikeCpp::Bug, args).await,
        GmCommandIdLikeCpp::TicketBugDelete => tickets::handle_ticket_delete(host, wow_persistence::SupportTicketKindLikeCpp::Bug, args).await,
        GmCommandIdLikeCpp::TicketComplaintList => tickets::handle_ticket_list(wow_persistence::SupportTicketKindLikeCpp::Complaint, false),
        GmCommandIdLikeCpp::TicketComplaintClosedList => tickets::handle_ticket_list(wow_persistence::SupportTicketKindLikeCpp::Complaint, true),
        GmCommandIdLikeCpp::TicketComplaintView => tickets::handle_ticket_view(wow_persistence::SupportTicketKindLikeCpp::Complaint, args),
        GmCommandIdLikeCpp::TicketComplaintAssign => tickets::handle_ticket_assign(host, wow_persistence::SupportTicketKindLikeCpp::Complaint, args).await,
        GmCommandIdLikeCpp::TicketComplaintUnassign => tickets::handle_ticket_unassign(host, wow_persistence::SupportTicketKindLikeCpp::Complaint, args).await,
        GmCommandIdLikeCpp::TicketComplaintComment => tickets::handle_ticket_comment(host, wow_persistence::SupportTicketKindLikeCpp::Complaint, args).await,
        GmCommandIdLikeCpp::TicketComplaintClose => tickets::handle_ticket_close(host, wow_persistence::SupportTicketKindLikeCpp::Complaint, args).await,
        GmCommandIdLikeCpp::TicketComplaintDelete => tickets::handle_ticket_delete(host, wow_persistence::SupportTicketKindLikeCpp::Complaint, args).await,
        GmCommandIdLikeCpp::TicketSuggestionList => tickets::handle_ticket_list(wow_persistence::SupportTicketKindLikeCpp::Suggestion, false),
        GmCommandIdLikeCpp::TicketSuggestionClosedList => tickets::handle_ticket_list(wow_persistence::SupportTicketKindLikeCpp::Suggestion, true),
        GmCommandIdLikeCpp::TicketSuggestionView => tickets::handle_ticket_view(wow_persistence::SupportTicketKindLikeCpp::Suggestion, args),
        GmCommandIdLikeCpp::TicketSuggestionAssign => tickets::handle_ticket_assign(host, wow_persistence::SupportTicketKindLikeCpp::Suggestion, args).await,
        GmCommandIdLikeCpp::TicketSuggestionUnassign => tickets::handle_ticket_unassign(host, wow_persistence::SupportTicketKindLikeCpp::Suggestion, args).await,
        GmCommandIdLikeCpp::TicketSuggestionComment => tickets::handle_ticket_comment(host, wow_persistence::SupportTicketKindLikeCpp::Suggestion, args).await,
        GmCommandIdLikeCpp::TicketSuggestionClose => tickets::handle_ticket_close(host, wow_persistence::SupportTicketKindLikeCpp::Suggestion, args).await,
        GmCommandIdLikeCpp::TicketSuggestionDelete => tickets::handle_ticket_delete(host, wow_persistence::SupportTicketKindLikeCpp::Suggestion, args).await,
        GmCommandIdLikeCpp::TicketResetAll => tickets::handle_ticket_reset(host, None).await,
        GmCommandIdLikeCpp::TicketResetBug => tickets::handle_ticket_reset(host, Some(wow_persistence::SupportTicketKindLikeCpp::Bug)).await,
        GmCommandIdLikeCpp::TicketResetComplaint => tickets::handle_ticket_reset(host, Some(wow_persistence::SupportTicketKindLikeCpp::Complaint)).await,
        GmCommandIdLikeCpp::TicketResetSuggestion => tickets::handle_ticket_reset(host, Some(wow_persistence::SupportTicketKindLikeCpp::Suggestion)).await,
        GmCommandIdLikeCpp::TicketToggleSystem => tickets::handle_ticket_togglesystem(),
    }
}

fn handle_help_command<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &H,
    args: &str,
) -> String {
    let hub = host.hub_ref();
    let query = args.trim().to_ascii_lowercase();
    if query.is_empty() {
        return "Use '.commands' to list available commands or '.help <command>' for syntax."
            .to_string();
    }
    let matches: Vec<&str> = GM_COMMANDS_LIKE_CPP
        .iter()
        .filter(|cmd| hub.has_rbac_permission_like_cpp(cmd.permission))
        .filter(|cmd| cmd.path.starts_with(&query))
        .map(|cmd| cmd.help)
        .collect();
    if matches.is_empty() {
        format!("No help available for '{query}'.")
    } else {
        matches.join("\n")
    }
}

fn handle_commands_list<H: wow_world_core::session::SessionHubHostLikeCpp>(host: &H) -> String {
    let hub = host.hub_ref();
    let names: Vec<&str> = GM_COMMANDS_LIKE_CPP
        .iter()
        .filter(|cmd| hub.has_rbac_permission_like_cpp(cmd.permission))
        .map(|cmd| cmd.path)
        .collect();
    if names.is_empty() {
        "No commands available.".to_string()
    } else {
        format!("Commands available to you:\n{}", names.join(", "))
    }
}

/// C++ `ChatHandler::SendSysMessage` (`Chat.cpp:115-135`): escapes `|` to `||`
/// and sends one `SMSG_CHAT(ChatMsg::System)` per newline-delimited line.
pub(crate) fn send_gm_sys_message_like_cpp<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &H,
    message: &str,
) {
    let virtual_realm = host.core().virtual_realm_address();
    let publication = host.core().packet_publication_access_like_cpp();
    for line in escape_sys_message_lines_like_cpp(message) {
        let pkt = ChatPkt {
            msg_type: ChatMsg::System,
            language: LANG_UNIVERSAL_SYSTEM_LIKE_CPP,
            sender_guid: ObjectGuid::EMPTY,
            sender_name: String::new(),
            target_guid: ObjectGuid::EMPTY,
            target_name: String::new(),
            prefix: String::new(),
            channel: String::new(),
            text: line,
            virtual_realm,
        };
        publication.send_packet(&pkt);
    }
}

pub(crate) fn parse_optional_bool_toggle(args: &str) -> Result<Option<bool>, &'static str> {
    let token = args.trim();
    if token.is_empty() {
        return Ok(None);
    }
    match token.to_ascii_lowercase().as_str() {
        "on" | "1" | "true" => Ok(Some(true)),
        "off" | "0" | "false" => Ok(Some(false)),
        _ => Err("Invalid argument; expected 'on' or 'off'."),
    }
}
