// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Static RBAC-gated GM command registry (`GmCommandIdLikeCpp` & `GM_COMMANDS_LIKE_CPP`).

use wow_data::*;
use wow_world_social::command_parser::GmCommandDescriptorLikeCpp;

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
    NpcAdd,
    NpcAddTemp,
    NpcDelete,
    NpcNear,
    GobjectAdd,
    GobjectAddTemp,
    GobjectDelete,
    GobjectNear,
    GobjectTarget,
    GobjectActivate,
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
    Kick,
    Mute,
    Unmute,
    BanAccount,
    BanCharacter,
    BanPlayerAccount,
    UnbanAccount,
    UnbanCharacter,
    UnbanPlayerAccount,
    LookupCreature,
    LookupItem,
    LookupObject,
    LookupQuest,
    LookupSpell,
    LookupTele,
    SendMessage,
    SendMail,
    SendMoney,
    SendItems,
    GuildCreate,
    GuildDelete,
    GuildInvite,
    GuildUninvite,
    GuildRank,
    GuildRename,
    InstanceListBinds,
    InstanceUnbind,
    InstanceStats,
    EventActiveList,
    EventInfo,
    EventStart,
    EventStop,
    ChannelSetOwnership,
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
    ServerShutdown,
    ServerShutdownCancel,
    ServerShutdownForce,
    ServerRestart,
    ServerRestartCancel,
    ServerRestartForce,
    ServerIdleShutdown,
    ServerIdleShutdownCancel,
    ServerIdleRestart,
    ServerIdleRestartCancel,
    ServerMotd,
    ServerSetMotd,
    Announce,
    GmAnnounce,
    Notify,
    GmNotify,
    ListCreature,
    ListItem,
    ListObject,
    ListAuras,
    ResetLevel,
    ResetSpells,
    ResetStats,
    ResetTalents,
    ResetAll,
    Pinfo,
    MuteHistory,
    Possess,
    Unpossess,
    BindSight,
    UnbindSight,
}

macro_rules! cmd {
    ($path:literal, $perm:ident, $help:literal, $id:ident) => {
        GmCommandDescriptorLikeCpp {
            path: $path,
            permission: $perm,
            help: $help,
            id: GmCommandIdLikeCpp::$id,
        }
    };
}

pub(crate) const GM_COMMANDS_LIKE_CPP: &[GmCommandDescriptorLikeCpp<GmCommandIdLikeCpp>] = &[
    cmd!(
        "help",
        RBAC_PERM_COMMAND_HELP,
        ".help [command] - Display usage help for available commands.",
        Help
    ),
    cmd!(
        "commands",
        RBAC_PERM_COMMAND_COMMANDS,
        ".commands - List commands available to your account.",
        Commands
    ),
    cmd!(
        "gm",
        RBAC_PERM_COMMAND_GM,
        ".gm [on|off] - Display or toggle GameMaster mode.",
        Gm
    ),
    cmd!(
        "gm visible",
        RBAC_PERM_COMMAND_GM_VISIBLE,
        ".gm visible [on|off] - Display or toggle GM visibility.",
        GmVisible
    ),
    cmd!(
        "gm fly",
        RBAC_PERM_COMMAND_GM_FLY,
        ".gm fly [on|off] - Enable or disable GM flight mode.",
        GmFly
    ),
    cmd!(
        "server info",
        RBAC_PERM_COMMAND_SERVER_INFO,
        ".server info - Show server revision and online population.",
        ServerInfo
    ),
    cmd!(
        "gps",
        RBAC_PERM_COMMAND_GPS,
        ".gps - Display map, zone, area, and coordinates.",
        Gps
    ),
    cmd!(
        "tele",
        RBAC_PERM_COMMAND_TELE,
        ".tele <location> - Teleport to a named world.game_tele location.",
        Tele
    ),
    cmd!(
        "go xyz",
        RBAC_PERM_COMMAND_GO,
        ".go xyz <x> <y> <z> [map_id] [orientation] - Teleport to exact coordinates.",
        GoXyz
    ),
    cmd!(
        "appear",
        RBAC_PERM_COMMAND_APPEAR,
        ".appear <player> - Teleport to an online player's location.",
        Appear
    ),
    cmd!(
        "summon",
        RBAC_PERM_COMMAND_SUMMON,
        ".summon <player> - Summon an online player to your location.",
        Summon
    ),
    cmd!(
        "npc info",
        RBAC_PERM_COMMAND_NPC_INFO,
        ".npc info - Inspect the currently selected creature.",
        NpcInfo
    ),
    cmd!(
        "npc add",
        RBAC_PERM_COMMAND_NPC_ADD,
        ".npc add <entry> - Spawn a creature at your location.",
        NpcAdd
    ),
    cmd!(
        "npc add temp",
        RBAC_PERM_COMMAND_NPC_ADD_TEMP,
        ".npc add temp <entry> [duration_secs] - Spawn a temporary creature.",
        NpcAddTemp
    ),
    cmd!(
        "npc delete",
        RBAC_PERM_COMMAND_NPC_DELETE,
        ".npc delete [guid] - Remove selected or specified creature.",
        NpcDelete
    ),
    cmd!(
        "npc near",
        RBAC_PERM_COMMAND_NPC_NEAR,
        ".npc near [distance] - List nearby creatures.",
        NpcNear
    ),
    cmd!(
        "gobject add",
        RBAC_PERM_COMMAND_GOBJECT_ADD,
        ".gobject add <entry> - Spawn a GameObject at your location.",
        GobjectAdd
    ),
    cmd!(
        "gobject add temp",
        RBAC_PERM_COMMAND_GOBJECT_ADD_TEMP,
        ".gobject add temp <entry> [duration_secs] - Spawn a temporary GameObject.",
        GobjectAddTemp
    ),
    cmd!(
        "gobject delete",
        RBAC_PERM_COMMAND_GOBJECT_DELETE,
        ".gobject delete [guid] - Remove specified or nearest GameObject.",
        GobjectDelete
    ),
    cmd!(
        "gobject near",
        RBAC_PERM_COMMAND_GOBJECT_NEAR,
        ".gobject near [distance] - List nearby GameObjects.",
        GobjectNear
    ),
    cmd!(
        "gobject target",
        RBAC_PERM_COMMAND_GOBJECT_TARGET,
        ".gobject target [entry|name] - Locate nearest matching GameObject.",
        GobjectTarget
    ),
    cmd!(
        "gobject activate",
        RBAC_PERM_COMMAND_GOBJECT_ACTIVATE,
        ".gobject activate [guid] - Activate specified or nearest GameObject.",
        GobjectActivate
    ),
    cmd!(
        "wchange",
        RBAC_PERM_COMMAND_WCHANGE,
        ".wchange <type> <intensity> - Override current zone weather.",
        Wchange
    ),
    cmd!(
        "save",
        RBAC_PERM_COMMAND_SAVE,
        ".save - Save your character to the database.",
        Save
    ),
    cmd!(
        "levelup",
        RBAC_PERM_COMMAND_LEVELUP,
        ".levelup [delta] - Increase or decrease character level.",
        LevelUp
    ),
    cmd!(
        "modify money",
        RBAC_PERM_COMMAND_MODIFY_MONEY,
        ".modify money <copper_delta> - Add or remove copper.",
        ModifyMoney
    ),
    cmd!(
        "modify hp",
        RBAC_PERM_COMMAND_MODIFY_HP,
        ".modify hp <value> - Set current and max health.",
        ModifyHp
    ),
    cmd!(
        "modify mana",
        RBAC_PERM_COMMAND_MODIFY_MANA,
        ".modify mana <value> - Set current and max mana.",
        ModifyMana
    ),
    cmd!(
        "modify rage",
        RBAC_PERM_COMMAND_MODIFY_RAGE,
        ".modify rage <value> - Set rage (in points, scaled x10).",
        ModifyRage
    ),
    cmd!(
        "modify energy",
        RBAC_PERM_COMMAND_MODIFY_ENERGY,
        ".modify energy <value> - Set current energy.",
        ModifyEnergy
    ),
    cmd!(
        "modify runicpower",
        RBAC_PERM_COMMAND_MODIFY_RUNICPOWER,
        ".modify runicpower <value> - Set runic power (in points, scaled x10).",
        ModifyRunicPower
    ),
    cmd!(
        "modify speed",
        RBAC_PERM_COMMAND_MODIFY_SPEED,
        ".modify speed <rate> - Set movement speed multiplier (0.1-50.0).",
        ModifySpeed
    ),
    cmd!(
        "modify scale",
        RBAC_PERM_COMMAND_MODIFY_SCALE,
        ".modify scale <scale> - Set object scale (0.1-10.0).",
        ModifyScale
    ),
    cmd!(
        "additem",
        RBAC_PERM_COMMAND_ADDITEM,
        ".additem <item_id|link> [count] - Add items to your inventory.",
        AddItem
    ),
    cmd!(
        "learn",
        RBAC_PERM_COMMAND_LEARN,
        ".learn <spell_id|link> - Learn a spell.",
        Learn
    ),
    cmd!(
        "unlearn",
        RBAC_PERM_COMMAND_UNLEARN,
        ".unlearn <spell_id|link> - Unlearn a spell.",
        Unlearn
    ),
    cmd!(
        "aura",
        RBAC_PERM_COMMAND_AURA,
        ".aura <spell_id|link> - Apply a spell aura to yourself.",
        Aura
    ),
    cmd!(
        "unaura",
        RBAC_PERM_COMMAND_UNAURA,
        ".unaura <spell_id|link|all> - Remove one or all auras.",
        Unaura
    ),
    cmd!(
        "cooldown",
        RBAC_PERM_COMMAND_COOLDOWN,
        ".cooldown [spell_id] - Clear all or one spell cooldown.",
        Cooldown
    ),
    cmd!(
        "quest add",
        RBAC_PERM_COMMAND_QUEST_ADD,
        ".quest add <quest_id|link> - Add a quest to your quest log.",
        QuestAdd
    ),
    cmd!(
        "quest complete",
        RBAC_PERM_COMMAND_QUEST_COMPLETE,
        ".quest complete <quest_id|link> - Mark an active quest complete.",
        QuestComplete
    ),
    cmd!(
        "quest remove",
        RBAC_PERM_COMMAND_QUEST_REMOVE,
        ".quest remove <quest_id|link> - Remove a quest from your quest log.",
        QuestRemove
    ),
    cmd!(
        "revive",
        RBAC_PERM_COMMAND_REVIVE,
        ".revive - Resurrect yourself at full health.",
        Revive
    ),
    cmd!(
        "die",
        RBAC_PERM_COMMAND_DIE,
        ".die - Kill your selected target or yourself.",
        Die
    ),
    cmd!(
        "damage",
        RBAC_PERM_COMMAND_DAMAGE,
        ".damage <amount> - Deal damage to your selected target or yourself.",
        Damage
    ),
    cmd!(
        "cheat god",
        RBAC_PERM_COMMAND_CHEAT_GOD,
        ".cheat god [on|off] - Toggle invulnerability cheat.",
        CheatGod
    ),
    cmd!(
        "cheat casttime",
        RBAC_PERM_COMMAND_CHEAT_CASTTIME,
        ".cheat casttime [on|off] - Toggle instant cast cheat.",
        CheatCasttime
    ),
    cmd!(
        "cheat cooldown",
        RBAC_PERM_COMMAND_CHEAT_COOLDOWN,
        ".cheat cooldown [on|off] - Toggle no-cooldown cheat.",
        CheatCooldown
    ),
    cmd!(
        "cheat power",
        RBAC_PERM_COMMAND_CHEAT_POWER,
        ".cheat power [on|off] - Toggle zero power cost cheat.",
        CheatPower
    ),
    cmd!(
        "cheat taxi",
        RBAC_PERM_COMMAND_CHEAT_TAXI,
        ".cheat taxi [on|off] - Toggle all flight paths cheat.",
        CheatTaxi
    ),
    cmd!(
        "cheat waterwalk",
        RBAC_PERM_COMMAND_CHEAT_WATERWALK,
        ".cheat waterwalk [on|off] - Toggle water-walking cheat.",
        CheatWaterwalk
    ),
    cmd!(
        "cheat status",
        RBAC_PERM_COMMAND_CHEAT_STATUS,
        ".cheat status - Show active GM cheat flags.",
        CheatStatus
    ),
    cmd!(
        "kick",
        RBAC_PERM_COMMAND_KICK,
        ".kick <player> [reason] - Disconnect an online player.",
        Kick
    ),
    cmd!(
        "mute",
        RBAC_PERM_COMMAND_MUTE,
        ".mute <player> <minutes> [reason] - Mute a player's account.",
        Mute
    ),
    cmd!(
        "unmute",
        RBAC_PERM_COMMAND_UNMUTE,
        ".unmute <player> - Remove an active account mute.",
        Unmute
    ),
    cmd!(
        "ban account",
        RBAC_PERM_COMMAND_BAN_ACCOUNT,
        ".ban account <account> <duration> <reason> - Ban a game account.",
        BanAccount
    ),
    cmd!(
        "ban character",
        RBAC_PERM_COMMAND_BAN_CHARACTER,
        ".ban character <character> <duration> <reason> - Ban character's account.",
        BanCharacter
    ),
    cmd!(
        "ban playeraccount",
        RBAC_PERM_COMMAND_BAN_PLAYERACCOUNT,
        ".ban playeraccount <character> <duration> <reason> - Ban character's account.",
        BanPlayerAccount
    ),
    cmd!(
        "unban account",
        RBAC_PERM_COMMAND_UNBAN_ACCOUNT,
        ".unban account <account> - Unban a game account.",
        UnbanAccount
    ),
    cmd!(
        "unban character",
        RBAC_PERM_COMMAND_UNBAN_CHARACTER,
        ".unban character <character> - Unban character's account.",
        UnbanCharacter
    ),
    cmd!(
        "unban playeraccount",
        RBAC_PERM_COMMAND_UNBAN_PLAYERACCOUNT,
        ".unban playeraccount <character> - Unban character's account.",
        UnbanPlayerAccount
    ),
    cmd!(
        "lookup creature",
        RBAC_PERM_COMMAND_LOOKUP_CREATURE,
        ".lookup creature <name> - Search creature templates by name.",
        LookupCreature
    ),
    cmd!(
        "lookup item",
        RBAC_PERM_COMMAND_LOOKUP_ITEM,
        ".lookup item <name> - Search item templates by name.",
        LookupItem
    ),
    cmd!(
        "lookup object",
        RBAC_PERM_COMMAND_LOOKUP_OBJECT,
        ".lookup object <name> - Search GameObject templates by name.",
        LookupObject
    ),
    cmd!(
        "lookup quest",
        RBAC_PERM_COMMAND_LOOKUP_QUEST,
        ".lookup quest <name> - Search quest templates by title.",
        LookupQuest
    ),
    cmd!(
        "lookup spell",
        RBAC_PERM_COMMAND_LOOKUP_SPELL,
        ".lookup spell <name> - Search spells by name.",
        LookupSpell
    ),
    cmd!(
        "lookup tele",
        RBAC_PERM_COMMAND_LOOKUP_TELE,
        ".lookup tele <name> - Search teleport locations by name.",
        LookupTele
    ),
    cmd!(
        "send message",
        RBAC_PERM_COMMAND_SEND_MESSAGE,
        ".send message <player> <text> - Send a screen notification to an online player.",
        SendMessage
    ),
    cmd!(
        "send mail",
        RBAC_PERM_COMMAND_SEND_MAIL,
        ".send mail <player> \"<subject>\" \"<text>\" - Send a mail to a player.",
        SendMail
    ),
    cmd!(
        "send money",
        RBAC_PERM_COMMAND_SEND_MONEY,
        ".send money <player> \"<subject>\" \"<text>\" <copper> - Send mail with copper.",
        SendMoney
    ),
    cmd!(
        "send items",
        RBAC_PERM_COMMAND_SEND_ITEMS,
        ".send items <player> \"<subject>\" \"<text>\" <itemId[:count]>... - Send mail with items.",
        SendItems
    ),
    cmd!(
        "guild create",
        RBAC_PERM_COMMAND_GUILD_CREATE,
        ".guild create <leader> \"<name>\" - Create a guild for an online leader.",
        GuildCreate
    ),
    cmd!(
        "guild delete",
        RBAC_PERM_COMMAND_GUILD_DELETE,
        ".guild delete \"<name>\" - Disband a guild by name.",
        GuildDelete
    ),
    cmd!(
        "guild invite",
        RBAC_PERM_COMMAND_GUILD_INVITE,
        ".guild invite <player> \"<guild>\" - Add an online player to a guild.",
        GuildInvite
    ),
    cmd!(
        "guild uninvite",
        RBAC_PERM_COMMAND_GUILD_UNINVITE,
        ".guild uninvite <player> - Remove an online player from their guild.",
        GuildUninvite
    ),
    cmd!(
        "guild rank",
        RBAC_PERM_COMMAND_GUILD_RANK,
        ".guild rank <player> <rank_order> - Change a guild member's rank.",
        GuildRank
    ),
    cmd!(
        "guild rename",
        RBAC_PERM_COMMAND_GUILD_RENAME,
        ".guild rename \"<old_name>\" \"<new_name>\" - Rename an existing guild.",
        GuildRename
    ),
    cmd!(
        "instance listbinds",
        RBAC_PERM_COMMAND_INSTANCE_LISTBINDS,
        ".instance listbinds - List your active instance lockouts.",
        InstanceListBinds
    ),
    cmd!(
        "instance unbind",
        RBAC_PERM_COMMAND_INSTANCE_UNBIND,
        ".instance unbind <all|map_id> [difficulty] - Unbind instance lockouts.",
        InstanceUnbind
    ),
    cmd!(
        "instance stats",
        RBAC_PERM_COMMAND_INSTANCE_STATS,
        ".instance stats - Show active loaded map and instance statistics.",
        InstanceStats
    ),
    cmd!(
        "event activelist",
        RBAC_PERM_COMMAND_EVENT_ACTIVELIST,
        ".event activelist - List currently active game events.",
        EventActiveList
    ),
    cmd!(
        "event info",
        RBAC_PERM_COMMAND_EVENT_INFO,
        ".event info <event_id> - Show schedule and state of a game event.",
        EventInfo
    ),
    cmd!(
        "event start",
        RBAC_PERM_COMMAND_EVENT_START,
        ".event start <event_id> - Manually start a game event.",
        EventStart
    ),
    cmd!(
        "event stop",
        RBAC_PERM_COMMAND_EVENT_STOP,
        ".event stop <event_id> - Manually stop an active game event.",
        EventStop
    ),
    cmd!(
        "channel set ownership",
        RBAC_PERM_COMMAND_CHANNEL_SET_OWNERSHIP,
        ".channel set ownership <channel> <on|off> - Grant or revoke ownership of a custom channel.",
        ChannelSetOwnership
    ),
    cmd!(
        "ticket bug list",
        RBAC_PERM_COMMAND_TICKET_BUG_LIST,
        ".ticket bug list - List open bug tickets.",
        TicketBugList
    ),
    cmd!(
        "ticket bug closedlist",
        RBAC_PERM_COMMAND_TICKET_BUG_CLOSEDLIST,
        ".ticket bug closedlist - List closed bug tickets.",
        TicketBugClosedList
    ),
    cmd!(
        "ticket bug view",
        RBAC_PERM_COMMAND_TICKET_BUG_VIEW,
        ".ticket bug view <id> - View bug ticket details.",
        TicketBugView
    ),
    cmd!(
        "ticket bug assign",
        RBAC_PERM_COMMAND_TICKET_BUG_ASSIGN,
        ".ticket bug assign <id> <gm> - Assign bug ticket.",
        TicketBugAssign
    ),
    cmd!(
        "ticket bug unassign",
        RBAC_PERM_COMMAND_TICKET_BUG_UNASSIGN,
        ".ticket bug unassign <id> - Unassign bug ticket.",
        TicketBugUnassign
    ),
    cmd!(
        "ticket bug comment",
        RBAC_PERM_COMMAND_TICKET_BUG_COMMENT,
        ".ticket bug comment <id> <text> - Comment on bug ticket.",
        TicketBugComment
    ),
    cmd!(
        "ticket bug close",
        RBAC_PERM_COMMAND_TICKET_BUG_CLOSE,
        ".ticket bug close <id> - Close bug ticket.",
        TicketBugClose
    ),
    cmd!(
        "ticket bug delete",
        RBAC_PERM_COMMAND_TICKET_BUG_DELETE,
        ".ticket bug delete <id> - Delete closed bug ticket.",
        TicketBugDelete
    ),
    cmd!(
        "ticket complaint list",
        RBAC_PERM_COMMAND_TICKET_COMPLAINT_LIST,
        ".ticket complaint list - List open complaint tickets.",
        TicketComplaintList
    ),
    cmd!(
        "ticket complaint closedlist",
        RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSEDLIST,
        ".ticket complaint closedlist - List closed complaint tickets.",
        TicketComplaintClosedList
    ),
    cmd!(
        "ticket complaint view",
        RBAC_PERM_COMMAND_TICKET_COMPLAINT_VIEW,
        ".ticket complaint view <id> - View complaint ticket details.",
        TicketComplaintView
    ),
    cmd!(
        "ticket complaint assign",
        RBAC_PERM_COMMAND_TICKET_COMPLAINT_ASSIGN,
        ".ticket complaint assign <id> <gm> - Assign complaint ticket.",
        TicketComplaintAssign
    ),
    cmd!(
        "ticket complaint unassign",
        RBAC_PERM_COMMAND_TICKET_COMPLAINT_UNASSIGN,
        ".ticket complaint unassign <id> - Unassign complaint ticket.",
        TicketComplaintUnassign
    ),
    cmd!(
        "ticket complaint comment",
        RBAC_PERM_COMMAND_TICKET_COMPLAINT_COMMENT,
        ".ticket complaint comment <id> <text> - Comment on complaint ticket.",
        TicketComplaintComment
    ),
    cmd!(
        "ticket complaint close",
        RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSE,
        ".ticket complaint close <id> - Close complaint ticket.",
        TicketComplaintClose
    ),
    cmd!(
        "ticket complaint delete",
        RBAC_PERM_COMMAND_TICKET_COMPLAINT_DELETE,
        ".ticket complaint delete <id> - Delete closed complaint ticket.",
        TicketComplaintDelete
    ),
    cmd!(
        "ticket suggestion list",
        RBAC_PERM_COMMAND_TICKET_SUGGESTION_LIST,
        ".ticket suggestion list - List open suggestion tickets.",
        TicketSuggestionList
    ),
    cmd!(
        "ticket suggestion closedlist",
        RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSEDLIST,
        ".ticket suggestion closedlist - List closed suggestion tickets.",
        TicketSuggestionClosedList
    ),
    cmd!(
        "ticket suggestion view",
        RBAC_PERM_COMMAND_TICKET_SUGGESTION_VIEW,
        ".ticket suggestion view <id> - View suggestion ticket details.",
        TicketSuggestionView
    ),
    cmd!(
        "ticket suggestion assign",
        RBAC_PERM_COMMAND_TICKET_SUGGESTION_ASSIGN,
        ".ticket suggestion assign <id> <gm> - Assign suggestion ticket.",
        TicketSuggestionAssign
    ),
    cmd!(
        "ticket suggestion unassign",
        RBAC_PERM_COMMAND_TICKET_SUGGESTION_UNASSIGN,
        ".ticket suggestion unassign <id> - Unassign suggestion ticket.",
        TicketSuggestionUnassign
    ),
    cmd!(
        "ticket suggestion comment",
        RBAC_PERM_COMMAND_TICKET_SUGGESTION_COMMENT,
        ".ticket suggestion comment <id> <text> - Comment on suggestion ticket.",
        TicketSuggestionComment
    ),
    cmd!(
        "ticket suggestion close",
        RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSE,
        ".ticket suggestion close <id> - Close suggestion ticket.",
        TicketSuggestionClose
    ),
    cmd!(
        "ticket suggestion delete",
        RBAC_PERM_COMMAND_TICKET_SUGGESTION_DELETE,
        ".ticket suggestion delete <id> - Delete closed suggestion ticket.",
        TicketSuggestionDelete
    ),
    cmd!(
        "ticket reset all",
        RBAC_PERM_COMMAND_TICKET_RESET_ALL,
        ".ticket reset all - Reset all closed ticket tables.",
        TicketResetAll
    ),
    cmd!(
        "ticket reset bug",
        RBAC_PERM_COMMAND_TICKET_RESET_BUG,
        ".ticket reset bug - Reset closed bug tickets.",
        TicketResetBug
    ),
    cmd!(
        "ticket reset complaint",
        RBAC_PERM_COMMAND_TICKET_RESET_COMPLAINT,
        ".ticket reset complaint - Reset closed complaint tickets.",
        TicketResetComplaint
    ),
    cmd!(
        "ticket reset suggestion",
        RBAC_PERM_COMMAND_TICKET_RESET_SUGGESTION,
        ".ticket reset suggestion - Reset closed suggestion tickets.",
        TicketResetSuggestion
    ),
    cmd!(
        "ticket togglesystem",
        RBAC_PERM_COMMAND_TICKET_TOGGLESYSTEM,
        ".ticket togglesystem - Toggle live customer support ticket system.",
        TicketToggleSystem
    ),
    cmd!(
        "server shutdown",
        RBAC_PERM_COMMAND_SERVER_SHUTDOWN,
        ".server shutdown <delay_secs|cancel> [exit_code] [reason] - Schedule server shutdown.",
        ServerShutdown
    ),
    cmd!(
        "server shutdown cancel",
        RBAC_PERM_COMMAND_SERVER_SHUTDOWN_CANCEL,
        ".server shutdown cancel - Cancel active server shutdown.",
        ServerShutdownCancel
    ),
    cmd!(
        "server shutdown force",
        RBAC_PERM_COMMAND_SERVER_SHUTDOWN_FORCE,
        ".server shutdown force <delay_secs> [exit_code] [reason] - Force-schedule server shutdown.",
        ServerShutdownForce
    ),
    cmd!(
        "server restart",
        RBAC_PERM_COMMAND_SERVER_RESTART,
        ".server restart <delay_secs|cancel> [exit_code] [reason] - Schedule server restart.",
        ServerRestart
    ),
    cmd!(
        "server restart cancel",
        RBAC_PERM_COMMAND_SERVER_RESTART_CANCEL,
        ".server restart cancel - Cancel active server restart.",
        ServerRestartCancel
    ),
    cmd!(
        "server restart force",
        RBAC_PERM_COMMAND_SERVER_RESTART_FORCE,
        ".server restart force <delay_secs> [exit_code] [reason] - Force-schedule server restart.",
        ServerRestartForce
    ),
    cmd!(
        "server idleshutdown",
        RBAC_PERM_COMMAND_SERVER_IDLESHUTDOWN,
        ".server idleshutdown <delay_secs> [reason] - Schedule idle server shutdown.",
        ServerIdleShutdown
    ),
    cmd!(
        "server idleshutdown cancel",
        RBAC_PERM_COMMAND_SERVER_IDLESHUTDOWN_CANCEL,
        ".server idleshutdown cancel - Cancel active idle shutdown.",
        ServerIdleShutdownCancel
    ),
    cmd!(
        "server idlerestart",
        RBAC_PERM_COMMAND_SERVER_IDLERESTART,
        ".server idlerestart <delay_secs> [reason] - Schedule idle server restart.",
        ServerIdleRestart
    ),
    cmd!(
        "server idlerestart cancel",
        RBAC_PERM_COMMAND_SERVER_IDLERESTART_CANCEL,
        ".server idlerestart cancel - Cancel active idle restart.",
        ServerIdleRestartCancel
    ),
    cmd!(
        "server motd",
        RBAC_PERM_COMMAND_SERVER_MOTD,
        ".server motd - Display current Message of the Day.",
        ServerMotd
    ),
    cmd!(
        "server set motd",
        RBAC_PERM_COMMAND_SERVER_SET_MOTD,
        ".server set motd <text> - Set and broadcast Message of the Day.",
        ServerSetMotd
    ),
    cmd!(
        "announce",
        RBAC_PERM_COMMAND_ANNOUNCE,
        ".announce <text> - Broadcast a system announcement to all online players.",
        Announce
    ),
    cmd!(
        "gmannounce",
        RBAC_PERM_COMMAND_GMANNOUNCE,
        ".gmannounce <text> - Broadcast a system announcement to online GMs.",
        GmAnnounce
    ),
    cmd!(
        "notify",
        RBAC_PERM_COMMAND_NOTIFY,
        ".notify <text> - Broadcast an on-screen notification to all online players.",
        Notify
    ),
    cmd!(
        "gmnotify",
        RBAC_PERM_COMMAND_GMNOTIFY,
        ".gmnotify <text> - Broadcast an on-screen notification to online GMs.",
        GmNotify
    ),
    cmd!(
        "list creature",
        RBAC_PERM_COMMAND_LIST_CREATURE,
        ".list creature <entry> [max_count] - List spawned creatures matching entry.",
        ListCreature
    ),
    cmd!(
        "list item",
        RBAC_PERM_COMMAND_LIST_ITEM,
        ".list item <item_id|link> [max_count] - List matching items held by online players.",
        ListItem
    ),
    cmd!(
        "list object",
        RBAC_PERM_COMMAND_LIST_OBJECT,
        ".list object <entry> [max_count] - List spawned GameObjects matching entry.",
        ListObject
    ),
    cmd!(
        "list auras",
        RBAC_PERM_COMMAND_LIST_AURAS,
        ".list auras [id <spell_id>|name <part>] - List active auras on selected unit or self.",
        ListAuras
    ),
    cmd!(
        "reset level",
        RBAC_PERM_COMMAND_RESET_LEVEL,
        ".reset level [player] - Reset target player or self to level 1.",
        ResetLevel
    ),
    cmd!(
        "reset spells",
        RBAC_PERM_COMMAND_RESET_SPELLS,
        ".reset spells [player] - Clear learned spells on target player or self.",
        ResetSpells
    ),
    cmd!(
        "reset stats",
        RBAC_PERM_COMMAND_RESET_STATS,
        ".reset stats [player] - Recalculate base stats and vitals for target player or self.",
        ResetStats
    ),
    cmd!(
        "reset talents",
        RBAC_PERM_COMMAND_RESET_TALENTS,
        ".reset talents [player] - Reset active talents and refund points for target player or self.",
        ResetTalents
    ),
    cmd!(
        "reset all",
        RBAC_PERM_COMMAND_RESET_ALL,
        ".reset all <spells|talents> - Reset spells or talents across online players.",
        ResetAll
    ),
    cmd!(
        "pinfo",
        RBAC_PERM_COMMAND_PINFO,
        ".pinfo [player] - Inspect player character and account summary.",
        Pinfo
    ),
    cmd!(
        "mutehistory",
        RBAC_PERM_COMMAND_MUTEHISTORY,
        ".mutehistory <account_or_player> - Show account mute history.",
        MuteHistory
    ),
    cmd!(
        "possess",
        RBAC_PERM_COMMAND_POSSESS,
        ".possess - Possess the currently selected unit.",
        Possess
    ),
    cmd!(
        "unpossess",
        RBAC_PERM_COMMAND_UNPOSSESS,
        ".unpossess - Release active possession.",
        Unpossess
    ),
    cmd!(
        "bindsight",
        RBAC_PERM_COMMAND_BINDSIGHT,
        ".bindsight - Bind camera viewpoint to the currently selected unit.",
        BindSight
    ),
    cmd!(
        "unbindsight",
        RBAC_PERM_COMMAND_UNBINDSIGHT,
        ".unbindsight - Restore camera viewpoint to yourself.",
        UnbindSight
    ),
];
