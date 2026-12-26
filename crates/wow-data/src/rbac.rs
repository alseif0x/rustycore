// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 Role-Based Access Control (`RBAC.h`, `RBAC.cpp`, `AccountMgr.cpp`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, OnceLock, RwLock};

// ── Core RBAC Permission IDs (`RBAC.h:52-113`) ───────────────────────────────

pub const RBAC_PERM_INSTANT_LOGOUT: u32 = 1;
pub const RBAC_PERM_SKIP_QUEUE: u32 = 2;
pub const RBAC_PERM_JOIN_NORMAL_BG: u32 = 3;
pub const RBAC_PERM_JOIN_RANDOM_BG: u32 = 4;
pub const RBAC_PERM_JOIN_ARENAS: u32 = 5;
pub const RBAC_PERM_JOIN_DUNGEON_FINDER: u32 = 6;
pub const RBAC_PERM_IGNORE_IDLE_CONNECTION: u32 = 7;
pub const RBAC_PERM_CANNOT_EARN_ACHIEVEMENTS: u32 = 8;
pub const RBAC_PERM_CANNOT_EARN_REALM_FIRST_ACHIEVEMENTS: u32 = 9;
pub const RBAC_PERM_USE_CHARACTER_TEMPLATES: u32 = 10;
pub const RBAC_PERM_TWO_SIDE_INTERACTION_CHAT: u32 = 25;
pub const RBAC_PERM_TWO_SIDE_INTERACTION_CHANNEL: u32 = 26;
pub const RBAC_PERM_TWO_SIDE_INTERACTION_MAIL: u32 = 27;
pub const RBAC_PERM_TWO_SIDE_WHO_LIST: u32 = 28;
pub const RBAC_PERM_TWO_SIDE_ADD_FRIEND: u32 = 29;
pub const RBAC_PERM_COMMANDS_SAVE_WITHOUT_DELAY: u32 = 30;
pub const RBAC_PERM_COMMANDS_BE_ASSIGNED_TICKET: u32 = 32;
pub const RBAC_PERM_COMMANDS_NOTIFY_COMMAND_NOT_FOUND_ERROR: u32 = 33;
pub const RBAC_PERM_COMMANDS_APPEAR_IN_GM_LIST: u32 = 34;
pub const RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS: u32 = 35;
pub const RBAC_PERM_CHAT_USE_STAFF_BADGE: u32 = 37;
pub const RBAC_PERM_RESURRECT_WITH_FULL_HPS: u32 = 38;
pub const RBAC_PERM_ALLOW_GM_FRIEND: u32 = 40;
pub const RBAC_PERM_OPCODE_WORLD_TELEPORT: u32 = 42;
pub const RBAC_PERM_OPCODE_WHOIS: u32 = 43;
pub const RBAC_PERM_COMMANDS_PINFO_CHECK_PERSONAL_DATA: u32 = 48;
pub const RBAC_PERM_ALLOW_TWO_SIDE_TRADE: u32 = 51;

// ── Default Security Groups & Roles (`auth_database.sql` & `RBAC.h:109-112`) ─

pub const RBAC_GROUP_ADMINISTRATOR: u32 = 192;
pub const RBAC_GROUP_GAMEMASTER: u32 = 193;
pub const RBAC_GROUP_MODERATOR: u32 = 194;
pub const RBAC_GROUP_PLAYER: u32 = 195;

pub const RBAC_ROLE_ADMINISTRATOR: u32 = 196;
pub const RBAC_ROLE_GAMEMASTER: u32 = 197;
pub const RBAC_ROLE_MODERATOR: u32 = 198;
pub const RBAC_ROLE_PLAYER: u32 = 199;

// ── GM Command RBAC Permission IDs (`RBAC.h:201-756`) ────────────────────────

pub const RBAC_PERM_COMMAND_BAN_ACCOUNT: u32 = 240;
pub const RBAC_PERM_COMMAND_BAN_CHARACTER: u32 = 241;
pub const RBAC_PERM_COMMAND_BAN_PLAYERACCOUNT: u32 = 243;
pub const RBAC_PERM_COMMAND_UNBAN_ACCOUNT: u32 = 253;
pub const RBAC_PERM_COMMAND_UNBAN_CHARACTER: u32 = 254;
pub const RBAC_PERM_COMMAND_UNBAN_PLAYERACCOUNT: u32 = 256;
pub const RBAC_PERM_COMMAND_LEVELUP: u32 = 287;
pub const RBAC_PERM_COMMAND_CHEAT_CASTTIME: u32 = 292;
pub const RBAC_PERM_COMMAND_CHEAT_COOLDOWN: u32 = 293;
pub const RBAC_PERM_COMMAND_CHEAT_EXPLORE: u32 = 294;
pub const RBAC_PERM_COMMAND_CHEAT_GOD: u32 = 295;
pub const RBAC_PERM_COMMAND_CHEAT_POWER: u32 = 296;
pub const RBAC_PERM_COMMAND_CHEAT_STATUS: u32 = 297;
pub const RBAC_PERM_COMMAND_CHEAT_TAXI: u32 = 298;
pub const RBAC_PERM_COMMAND_CHEAT_WATERWALK: u32 = 299;
pub const RBAC_PERM_COMMAND_EVENT_INFO: u32 = 367;
pub const RBAC_PERM_COMMAND_EVENT_ACTIVELIST: u32 = 368;
pub const RBAC_PERM_COMMAND_EVENT_START: u32 = 369;
pub const RBAC_PERM_COMMAND_EVENT_STOP: u32 = 370;
pub const RBAC_PERM_COMMAND_GM: u32 = 371;
pub const RBAC_PERM_COMMAND_GM_CHAT: u32 = 372;
pub const RBAC_PERM_COMMAND_GM_FLY: u32 = 373;
pub const RBAC_PERM_COMMAND_GM_INGAME: u32 = 374;
pub const RBAC_PERM_COMMAND_GM_LIST: u32 = 375;
pub const RBAC_PERM_COMMAND_GM_VISIBLE: u32 = 376;
pub const RBAC_PERM_COMMAND_GO: u32 = 377;
pub const RBAC_PERM_COMMAND_GOBJECT_ACTIVATE: u32 = 388;
pub const RBAC_PERM_COMMAND_GOBJECT_ADD: u32 = 389;
pub const RBAC_PERM_COMMAND_GOBJECT_ADD_TEMP: u32 = 390;
pub const RBAC_PERM_COMMAND_GOBJECT_DELETE: u32 = 391;
pub const RBAC_PERM_COMMAND_GOBJECT_NEAR: u32 = 394;
pub const RBAC_PERM_COMMAND_GOBJECT_TARGET: u32 = 398;
pub const RBAC_PERM_COMMAND_GUILD_CREATE: u32 = 402;
pub const RBAC_PERM_COMMAND_GUILD_DELETE: u32 = 403;
pub const RBAC_PERM_COMMAND_GUILD_INVITE: u32 = 404;
pub const RBAC_PERM_COMMAND_GUILD_UNINVITE: u32 = 405;
pub const RBAC_PERM_COMMAND_GUILD_RANK: u32 = 406;
pub const RBAC_PERM_COMMAND_GUILD_RENAME: u32 = 407;
pub const RBAC_PERM_COMMAND_INSTANCE_LISTBINDS: u32 = 413;
pub const RBAC_PERM_COMMAND_INSTANCE_UNBIND: u32 = 414;
pub const RBAC_PERM_COMMAND_INSTANCE_STATS: u32 = 415;
pub const RBAC_PERM_COMMAND_LEARN: u32 = 417;
pub const RBAC_PERM_COMMAND_UNLEARN: u32 = 429;
pub const RBAC_PERM_COMMAND_LIST_CREATURE: u32 = 437;
pub const RBAC_PERM_COMMAND_LIST_ITEM: u32 = 438;
pub const RBAC_PERM_COMMAND_LIST_OBJECT: u32 = 439;
pub const RBAC_PERM_COMMAND_LIST_AURAS: u32 = 440;
pub const RBAC_PERM_COMMAND_LOOKUP_CREATURE: u32 = 444;
pub const RBAC_PERM_COMMAND_LOOKUP_ITEM: u32 = 447;
pub const RBAC_PERM_COMMAND_LOOKUP_OBJECT: u32 = 449;
pub const RBAC_PERM_COMMAND_LOOKUP_QUEST: u32 = 450;
pub const RBAC_PERM_COMMAND_LOOKUP_SPELL: u32 = 456;
pub const RBAC_PERM_COMMAND_LOOKUP_TELE: u32 = 459;
pub const RBAC_PERM_COMMAND_ANNOUNCE: u32 = 462;
pub const RBAC_PERM_COMMAND_CHANNEL: u32 = 463;
pub const RBAC_PERM_COMMAND_CHANNEL_SET: u32 = 464;
pub const RBAC_PERM_COMMAND_CHANNEL_SET_OWNERSHIP: u32 = 465;
pub const RBAC_PERM_COMMAND_GMANNOUNCE: u32 = 466;
pub const RBAC_PERM_COMMAND_GMNOTIFY: u32 = 468;
pub const RBAC_PERM_COMMAND_NOTIFY: u32 = 470;
pub const RBAC_PERM_COMMAND_SEND_ITEMS: u32 = 484;
pub const RBAC_PERM_COMMAND_SEND_MAIL: u32 = 485;
pub const RBAC_PERM_COMMAND_SEND_MESSAGE: u32 = 486;
pub const RBAC_PERM_COMMAND_SEND_MONEY: u32 = 487;
pub const RBAC_PERM_COMMAND_ADDITEM: u32 = 488;
pub const RBAC_PERM_COMMAND_APPEAR: u32 = 490;
pub const RBAC_PERM_COMMAND_AURA: u32 = 491;
pub const RBAC_PERM_COMMAND_BINDSIGHT: u32 = 493;
pub const RBAC_PERM_COMMAND_COMMANDS: u32 = 496;
pub const RBAC_PERM_COMMAND_COOLDOWN: u32 = 497;
pub const RBAC_PERM_COMMAND_DAMAGE: u32 = 498;
pub const RBAC_PERM_COMMAND_DEV: u32 = 499;
pub const RBAC_PERM_COMMAND_DIE: u32 = 500;
pub const RBAC_PERM_COMMAND_GPS: u32 = 505;
pub const RBAC_PERM_COMMAND_HELP: u32 = 507;
pub const RBAC_PERM_COMMAND_KICK: u32 = 510;
pub const RBAC_PERM_COMMAND_MUTE: u32 = 515;
pub const RBAC_PERM_COMMAND_PINFO: u32 = 517;
pub const RBAC_PERM_COMMAND_POSSESS: u32 = 519;
pub const RBAC_PERM_COMMAND_REVIVE: u32 = 523;
pub const RBAC_PERM_COMMAND_SAVE: u32 = 525;
pub const RBAC_PERM_COMMAND_SUMMON: u32 = 528;
pub const RBAC_PERM_COMMAND_UNAURA: u32 = 529;
pub const RBAC_PERM_COMMAND_UNBINDSIGHT: u32 = 530;
pub const RBAC_PERM_COMMAND_UNMUTE: u32 = 532;
pub const RBAC_PERM_COMMAND_UNPOSSESS: u32 = 533;
pub const RBAC_PERM_COMMAND_UNSTUCK: u32 = 534;
pub const RBAC_PERM_COMMAND_WCHANGE: u32 = 535;
pub const RBAC_PERM_COMMAND_MODIFY: u32 = 544;
pub const RBAC_PERM_COMMAND_MODIFY_ENERGY: u32 = 548;
pub const RBAC_PERM_COMMAND_MODIFY_HP: u32 = 552;
pub const RBAC_PERM_COMMAND_MODIFY_MANA: u32 = 553;
pub const RBAC_PERM_COMMAND_MODIFY_MONEY: u32 = 554;
pub const RBAC_PERM_COMMAND_MODIFY_RAGE: u32 = 557;
pub const RBAC_PERM_COMMAND_MODIFY_RUNICPOWER: u32 = 559;
pub const RBAC_PERM_COMMAND_MODIFY_SCALE: u32 = 560;
pub const RBAC_PERM_COMMAND_MODIFY_SPEED: u32 = 561;
pub const RBAC_PERM_COMMAND_MODIFY_SPEED_ALL: u32 = 562;
pub const RBAC_PERM_COMMAND_MODIFY_SPEED_BACKWALK: u32 = 563;
pub const RBAC_PERM_COMMAND_MODIFY_SPEED_FLY: u32 = 564;
pub const RBAC_PERM_COMMAND_MODIFY_SPEED_WALK: u32 = 565;
pub const RBAC_PERM_COMMAND_MODIFY_SPEED_SWIM: u32 = 566;
pub const RBAC_PERM_COMMAND_NPC_ADD: u32 = 571;
pub const RBAC_PERM_COMMAND_NPC_ADD_TEMP: u32 = 575;
pub const RBAC_PERM_COMMAND_NPC_DELETE: u32 = 576;
pub const RBAC_PERM_COMMAND_NPC_INFO: u32 = 593;
pub const RBAC_PERM_COMMAND_NPC_NEAR: u32 = 594;
pub const RBAC_PERM_COMMAND_QUEST: u32 = 602;
pub const RBAC_PERM_COMMAND_QUEST_ADD: u32 = 603;
pub const RBAC_PERM_COMMAND_QUEST_COMPLETE: u32 = 604;
pub const RBAC_PERM_COMMAND_QUEST_REMOVE: u32 = 605;
pub const RBAC_PERM_COMMAND_QUEST_REWARD: u32 = 606;
pub const RBAC_PERM_COMMAND_MUTEHISTORY: u32 = 632;
pub const RBAC_PERM_COMMAND_RESET: u32 = 710;
pub const RBAC_PERM_COMMAND_RESET_LEVEL: u32 = 713;
pub const RBAC_PERM_COMMAND_RESET_SPELLS: u32 = 714;
pub const RBAC_PERM_COMMAND_RESET_STATS: u32 = 715;
pub const RBAC_PERM_COMMAND_RESET_TALENTS: u32 = 716;
pub const RBAC_PERM_COMMAND_RESET_ALL: u32 = 717;
pub const RBAC_PERM_COMMAND_SERVER: u32 = 718;
pub const RBAC_PERM_COMMAND_SERVER_IDLERESTART: u32 = 721;
pub const RBAC_PERM_COMMAND_SERVER_IDLERESTART_CANCEL: u32 = 722;
pub const RBAC_PERM_COMMAND_SERVER_IDLESHUTDOWN: u32 = 723;
pub const RBAC_PERM_COMMAND_SERVER_IDLESHUTDOWN_CANCEL: u32 = 724;
pub const RBAC_PERM_COMMAND_SERVER_INFO: u32 = 725;
pub const RBAC_PERM_COMMAND_SERVER_RESTART: u32 = 727;
pub const RBAC_PERM_COMMAND_SERVER_RESTART_CANCEL: u32 = 728;
pub const RBAC_PERM_COMMAND_SERVER_SET: u32 = 729;
pub const RBAC_PERM_COMMAND_SERVER_SET_MOTD: u32 = 733;
pub const RBAC_PERM_COMMAND_SERVER_SHUTDOWN: u32 = 734;
pub const RBAC_PERM_COMMAND_SERVER_SHUTDOWN_CANCEL: u32 = 735;
pub const RBAC_PERM_COMMAND_SERVER_MOTD: u32 = 736;
pub const RBAC_PERM_COMMAND_TELE: u32 = 737;
pub const RBAC_PERM_COMMAND_TICKET: u32 = 742;
pub const RBAC_PERM_COMMAND_TICKET_RESET: u32 = 753;
pub const RBAC_PERM_COMMAND_TICKET_TOGGLESYSTEM: u32 = 757;
pub const RBAC_PERM_COMMAND_TICKET_BUG: u32 = 802;
pub const RBAC_PERM_COMMAND_TICKET_COMPLAINT: u32 = 803;
pub const RBAC_PERM_COMMAND_TICKET_SUGGESTION: u32 = 804;
pub const RBAC_PERM_COMMAND_TICKET_BUG_ASSIGN: u32 = 805;
pub const RBAC_PERM_COMMAND_TICKET_BUG_CLOSE: u32 = 806;
pub const RBAC_PERM_COMMAND_TICKET_BUG_CLOSEDLIST: u32 = 807;
pub const RBAC_PERM_COMMAND_TICKET_BUG_COMMENT: u32 = 808;
pub const RBAC_PERM_COMMAND_TICKET_BUG_DELETE: u32 = 809;
pub const RBAC_PERM_COMMAND_TICKET_BUG_LIST: u32 = 810;
pub const RBAC_PERM_COMMAND_TICKET_BUG_UNASSIGN: u32 = 811;
pub const RBAC_PERM_COMMAND_TICKET_BUG_VIEW: u32 = 812;
pub const RBAC_PERM_COMMAND_TICKET_COMPLAINT_ASSIGN: u32 = 813;
pub const RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSE: u32 = 814;
pub const RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSEDLIST: u32 = 815;
pub const RBAC_PERM_COMMAND_TICKET_COMPLAINT_COMMENT: u32 = 816;
pub const RBAC_PERM_COMMAND_TICKET_COMPLAINT_DELETE: u32 = 817;
pub const RBAC_PERM_COMMAND_TICKET_COMPLAINT_LIST: u32 = 818;
pub const RBAC_PERM_COMMAND_TICKET_COMPLAINT_UNASSIGN: u32 = 819;
pub const RBAC_PERM_COMMAND_TICKET_COMPLAINT_VIEW: u32 = 820;
pub const RBAC_PERM_COMMAND_TICKET_SUGGESTION_ASSIGN: u32 = 821;
pub const RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSE: u32 = 822;
pub const RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSEDLIST: u32 = 823;
pub const RBAC_PERM_COMMAND_TICKET_SUGGESTION_COMMENT: u32 = 824;
pub const RBAC_PERM_COMMAND_TICKET_SUGGESTION_DELETE: u32 = 825;
pub const RBAC_PERM_COMMAND_TICKET_SUGGESTION_LIST: u32 = 826;
pub const RBAC_PERM_COMMAND_TICKET_SUGGESTION_UNASSIGN: u32 = 827;
pub const RBAC_PERM_COMMAND_TICKET_SUGGESTION_VIEW: u32 = 828;
pub const RBAC_PERM_COMMAND_TICKET_RESET_ALL: u32 = 829;
pub const RBAC_PERM_COMMAND_TICKET_RESET_BUG: u32 = 831;
pub const RBAC_PERM_COMMAND_TICKET_RESET_COMPLAINT: u32 = 832;
pub const RBAC_PERM_COMMAND_TICKET_RESET_SUGGESTION: u32 = 833;
pub const RBAC_PERM_COMMAND_SERVER_SHUTDOWN_FORCE: u32 = 839;
pub const RBAC_PERM_COMMAND_SERVER_RESTART_FORCE: u32 = 840;

/// Process-wide RBAC definitions loaded from `auth.{rbac_permissions,
/// rbac_linked_permissions, rbac_default_permissions}` (`AccountMgr::LoadRBAC`).
#[derive(Debug, Clone, Default)]
pub struct RbacCatalogLikeCpp {
    permissions: HashMap<u32, String>,
    linked_permissions: HashMap<u32, Vec<u32>>,
    default_permissions: HashMap<u8, Vec<u32>>,
}

static GLOBAL_RBAC_CATALOG_LIKE_CPP: OnceLock<RwLock<Option<Arc<RbacCatalogLikeCpp>>>> =
    OnceLock::new();
static DEFAULT_RBAC_CATALOG_LIKE_CPP: OnceLock<Arc<RbacCatalogLikeCpp>> = OnceLock::new();
static LIVE_ACCOUNT_RBAC_PERMISSIONS_LIKE_CPP: OnceLock<
    RwLock<HashMap<u32, Arc<RbacAccountPermissionsLikeCpp>>>,
> = OnceLock::new();

impl RbacCatalogLikeCpp {
    /// Install a process-wide RBAC catalog (typically loaded from `auth` DB).
    pub fn install_global_live_catalog_like_cpp(catalog: Arc<Self>) {
        let cell = GLOBAL_RBAC_CATALOG_LIKE_CPP.get_or_init(|| RwLock::new(None));
        if let Ok(mut guard) = cell.write() {
            *guard = Some(catalog);
        }
    }

    /// Return the installed process-wide RBAC catalog, falling back to the
    /// built-in TrinityCore 3.4.3 WotLK role hierarchy when no DB catalog was
    /// installed (e.g. unit/integration tests without a live `auth` DB).
    pub fn global_live_catalog_like_cpp() -> Arc<Self> {
        if let Some(cell) = GLOBAL_RBAC_CATALOG_LIKE_CPP.get()
            && let Ok(guard) = cell.read()
            && let Some(catalog) = guard.as_ref()
        {
            return Arc::clone(catalog);
        }
        Arc::clone(
            DEFAULT_RBAC_CATALOG_LIKE_CPP.get_or_init(|| Arc::new(Self::default_wotlk_like_cpp())),
        )
    }

    /// Build from `auth` DB rows (`rbac_permissions`, `rbac_linked_permissions`,
    /// `rbac_default_permissions` filtered for `realmId IN (-1, realm_id)`).
    pub fn from_db_rows_like_cpp(
        permission_rows: impl IntoIterator<Item = (u32, String)>,
        linked_rows: impl IntoIterator<Item = (u32, u32)>,
        default_rows: impl IntoIterator<Item = (u8, u32)>,
    ) -> Self {
        let mut permissions = HashMap::new();
        for (id, name) in permission_rows {
            permissions.insert(id, name);
        }
        let mut linked_permissions: HashMap<u32, Vec<u32>> = HashMap::new();
        for (parent_id, linked_id) in linked_rows {
            linked_permissions
                .entry(parent_id)
                .or_default()
                .push(linked_id);
        }
        let mut default_permissions: HashMap<u8, Vec<u32>> = HashMap::new();
        for (sec_id, perm_id) in default_rows {
            default_permissions
                .entry(sec_id)
                .or_default()
                .push(perm_id);
        }
        Self {
            permissions,
            linked_permissions,
            default_permissions,
        }
    }

    /// Built-in C++ 3.4.3 `auth_database.sql` RBAC hierarchy (`192..=199` groups
    /// and roles) used as fallback when no `auth` database is attached.
    pub fn default_wotlk_like_cpp() -> Self {
        let links: &[(u32, &[u32])] = &[
            (
                RBAC_GROUP_PLAYER,
                &[
                    RBAC_PERM_JOIN_NORMAL_BG,
                    RBAC_PERM_JOIN_RANDOM_BG,
                    RBAC_PERM_JOIN_ARENAS,
                    RBAC_PERM_JOIN_DUNGEON_FINDER,
                    RBAC_ROLE_PLAYER,
                ],
            ),
            (
                RBAC_ROLE_PLAYER,
                &[
                    RBAC_PERM_COMMAND_COMMANDS,
                    RBAC_PERM_COMMAND_HELP,
                    RBAC_PERM_COMMAND_SAVE,
                    RBAC_PERM_COMMAND_UNSTUCK,
                ],
            ),
            (
                RBAC_GROUP_MODERATOR,
                &[
                    RBAC_PERM_INSTANT_LOGOUT,
                    RBAC_PERM_SKIP_QUEUE,
                    RBAC_PERM_TWO_SIDE_INTERACTION_CHAT,
                    RBAC_PERM_TWO_SIDE_INTERACTION_CHANNEL,
                    RBAC_PERM_TWO_SIDE_INTERACTION_MAIL,
                    RBAC_PERM_TWO_SIDE_WHO_LIST,
                    RBAC_PERM_TWO_SIDE_ADD_FRIEND,
                    RBAC_PERM_COMMANDS_SAVE_WITHOUT_DELAY,
                    RBAC_PERM_COMMANDS_NOTIFY_COMMAND_NOT_FOUND_ERROR,
                    RBAC_PERM_COMMANDS_APPEAR_IN_GM_LIST,
                    RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS,
                    RBAC_PERM_CHAT_USE_STAFF_BADGE,
                    RBAC_PERM_RESURRECT_WITH_FULL_HPS,
                    RBAC_PERM_ALLOW_GM_FRIEND,
                    RBAC_PERM_ALLOW_TWO_SIDE_TRADE,
                    RBAC_GROUP_PLAYER,
                    RBAC_ROLE_MODERATOR,
                ],
            ),
            (
                RBAC_ROLE_MODERATOR,
                &[
                    RBAC_PERM_COMMAND_GM,
                    RBAC_PERM_COMMAND_GM_CHAT,
                    RBAC_PERM_COMMAND_GM_INGAME,
                    RBAC_PERM_COMMAND_GM_VISIBLE,
                    RBAC_PERM_COMMAND_GO,
                    RBAC_PERM_COMMAND_APPEAR,
                    RBAC_PERM_COMMAND_SUMMON,
                    RBAC_PERM_COMMAND_MODIFY,
                    RBAC_PERM_COMMAND_MODIFY_ENERGY,
                    RBAC_PERM_COMMAND_MODIFY_HP,
                    RBAC_PERM_COMMAND_MODIFY_MANA,
                    RBAC_PERM_COMMAND_MODIFY_MONEY,
                    RBAC_PERM_COMMAND_MODIFY_RAGE,
                    RBAC_PERM_COMMAND_MODIFY_RUNICPOWER,
                    RBAC_PERM_COMMAND_MODIFY_SCALE,
                    RBAC_PERM_COMMAND_MODIFY_SPEED,
                    RBAC_PERM_COMMAND_MODIFY_SPEED_ALL,
                    RBAC_PERM_COMMAND_MODIFY_SPEED_BACKWALK,
                    RBAC_PERM_COMMAND_MODIFY_SPEED_FLY,
                    RBAC_PERM_COMMAND_MODIFY_SPEED_WALK,
                    RBAC_PERM_COMMAND_MODIFY_SPEED_SWIM,
                    RBAC_PERM_COMMAND_TELE,
                    RBAC_PERM_COMMAND_KICK,
                    RBAC_PERM_COMMAND_MUTE,
                    RBAC_PERM_COMMAND_UNMUTE,
                    RBAC_PERM_COMMAND_LOOKUP_CREATURE,
                    RBAC_PERM_COMMAND_LOOKUP_ITEM,
                    RBAC_PERM_COMMAND_LOOKUP_OBJECT,
                    RBAC_PERM_COMMAND_LOOKUP_QUEST,
                    RBAC_PERM_COMMAND_LOOKUP_SPELL,
                    RBAC_PERM_COMMAND_LOOKUP_TELE,
                    RBAC_PERM_COMMAND_SEND_MESSAGE,
                    RBAC_PERM_COMMAND_ANNOUNCE,
                    RBAC_PERM_COMMAND_GMANNOUNCE,
                    RBAC_PERM_COMMAND_GMNOTIFY,
                    RBAC_PERM_COMMAND_NOTIFY,
                    RBAC_PERM_COMMAND_PINFO,
                    RBAC_PERM_COMMAND_MUTEHISTORY,
                    RBAC_PERM_COMMAND_SERVER_MOTD,
                ],
            ),
            (
                RBAC_GROUP_GAMEMASTER,
                &[
                    RBAC_PERM_COMMANDS_PINFO_CHECK_PERSONAL_DATA,
                    RBAC_GROUP_MODERATOR,
                    RBAC_ROLE_GAMEMASTER,
                ],
            ),
            (
                RBAC_ROLE_GAMEMASTER,
                &[
                    RBAC_PERM_COMMANDS_BE_ASSIGNED_TICKET,
                    RBAC_PERM_COMMAND_LIST_CREATURE,
                    RBAC_PERM_COMMAND_LIST_ITEM,
                    RBAC_PERM_COMMAND_LIST_OBJECT,
                    RBAC_PERM_COMMAND_LIST_AURAS,
                    RBAC_PERM_COMMAND_BINDSIGHT,
                    RBAC_PERM_COMMAND_UNBINDSIGHT,
                    RBAC_PERM_COMMAND_POSSESS,
                    RBAC_PERM_COMMAND_UNPOSSESS,
                    RBAC_PERM_COMMAND_BAN_ACCOUNT,
                    RBAC_PERM_COMMAND_BAN_CHARACTER,
                    RBAC_PERM_COMMAND_BAN_PLAYERACCOUNT,
                    RBAC_PERM_COMMAND_UNBAN_ACCOUNT,
                    RBAC_PERM_COMMAND_UNBAN_CHARACTER,
                    RBAC_PERM_COMMAND_UNBAN_PLAYERACCOUNT,
                    RBAC_PERM_COMMAND_NPC_ADD,
                    RBAC_PERM_COMMAND_NPC_ADD_TEMP,
                    RBAC_PERM_COMMAND_NPC_DELETE,
                    RBAC_PERM_COMMAND_NPC_NEAR,
                    RBAC_PERM_COMMAND_GOBJECT_ACTIVATE,
                    RBAC_PERM_COMMAND_GOBJECT_ADD,
                    RBAC_PERM_COMMAND_GOBJECT_ADD_TEMP,
                    RBAC_PERM_COMMAND_GOBJECT_DELETE,
                    RBAC_PERM_COMMAND_GOBJECT_NEAR,
                    RBAC_PERM_COMMAND_GOBJECT_TARGET,
                    RBAC_PERM_COMMAND_SEND_ITEMS,
                    RBAC_PERM_COMMAND_SEND_MAIL,
                    RBAC_PERM_COMMAND_SEND_MONEY,
                    RBAC_PERM_COMMAND_GUILD_CREATE,
                    RBAC_PERM_COMMAND_GUILD_DELETE,
                    RBAC_PERM_COMMAND_GUILD_INVITE,
                    RBAC_PERM_COMMAND_GUILD_UNINVITE,
                    RBAC_PERM_COMMAND_GUILD_RANK,
                    RBAC_PERM_COMMAND_GUILD_RENAME,
                    RBAC_PERM_COMMAND_EVENT_INFO,
                    RBAC_PERM_COMMAND_EVENT_ACTIVELIST,
                    RBAC_PERM_COMMAND_INSTANCE_LISTBINDS,
                    RBAC_PERM_COMMAND_INSTANCE_UNBIND,
                    RBAC_PERM_COMMAND_INSTANCE_STATS,
                    RBAC_PERM_COMMAND_TICKET,
                    RBAC_PERM_COMMAND_TICKET_BUG,
                    RBAC_PERM_COMMAND_TICKET_BUG_ASSIGN,
                    RBAC_PERM_COMMAND_TICKET_BUG_CLOSE,
                    RBAC_PERM_COMMAND_TICKET_BUG_CLOSEDLIST,
                    RBAC_PERM_COMMAND_TICKET_BUG_COMMENT,
                    RBAC_PERM_COMMAND_TICKET_BUG_DELETE,
                    RBAC_PERM_COMMAND_TICKET_BUG_LIST,
                    RBAC_PERM_COMMAND_TICKET_BUG_UNASSIGN,
                    RBAC_PERM_COMMAND_TICKET_BUG_VIEW,
                    RBAC_PERM_COMMAND_TICKET_COMPLAINT,
                    RBAC_PERM_COMMAND_TICKET_COMPLAINT_ASSIGN,
                    RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSE,
                    RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSEDLIST,
                    RBAC_PERM_COMMAND_TICKET_COMPLAINT_COMMENT,
                    RBAC_PERM_COMMAND_TICKET_COMPLAINT_DELETE,
                    RBAC_PERM_COMMAND_TICKET_COMPLAINT_LIST,
                    RBAC_PERM_COMMAND_TICKET_COMPLAINT_UNASSIGN,
                    RBAC_PERM_COMMAND_TICKET_COMPLAINT_VIEW,
                    RBAC_PERM_COMMAND_TICKET_SUGGESTION,
                    RBAC_PERM_COMMAND_TICKET_SUGGESTION_ASSIGN,
                    RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSE,
                    RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSEDLIST,
                    RBAC_PERM_COMMAND_TICKET_SUGGESTION_COMMENT,
                    RBAC_PERM_COMMAND_TICKET_SUGGESTION_DELETE,
                    RBAC_PERM_COMMAND_TICKET_SUGGESTION_LIST,
                    RBAC_PERM_COMMAND_TICKET_SUGGESTION_UNASSIGN,
                    RBAC_PERM_COMMAND_TICKET_SUGGESTION_VIEW,
                ],
            ),
            (
                RBAC_GROUP_ADMINISTRATOR,
                &[
                    RBAC_PERM_OPCODE_WORLD_TELEPORT,
                    RBAC_PERM_OPCODE_WHOIS,
                    RBAC_GROUP_GAMEMASTER,
                    RBAC_ROLE_ADMINISTRATOR,
                ],
            ),
            (
                RBAC_ROLE_ADMINISTRATOR,
                &[
                    RBAC_PERM_IGNORE_IDLE_CONNECTION,
                    RBAC_PERM_USE_CHARACTER_TEMPLATES,
                    RBAC_PERM_COMMAND_LEVELUP,
                    RBAC_PERM_COMMAND_CHANNEL,
                    RBAC_PERM_COMMAND_CHANNEL_SET,
                    RBAC_PERM_COMMAND_CHANNEL_SET_OWNERSHIP,
                    RBAC_PERM_COMMAND_EVENT_START,
                    RBAC_PERM_COMMAND_EVENT_STOP,
                    RBAC_PERM_COMMAND_CHEAT_CASTTIME,
                    RBAC_PERM_COMMAND_CHEAT_COOLDOWN,
                    RBAC_PERM_COMMAND_CHEAT_EXPLORE,
                    RBAC_PERM_COMMAND_CHEAT_GOD,
                    RBAC_PERM_COMMAND_CHEAT_POWER,
                    RBAC_PERM_COMMAND_CHEAT_STATUS,
                    RBAC_PERM_COMMAND_CHEAT_TAXI,
                    RBAC_PERM_COMMAND_CHEAT_WATERWALK,
                    RBAC_PERM_COMMAND_GM_FLY,
                    RBAC_PERM_COMMAND_GM_LIST,
                    RBAC_PERM_COMMAND_LEARN,
                    RBAC_PERM_COMMAND_UNLEARN,
                    RBAC_PERM_COMMAND_ADDITEM,
                    RBAC_PERM_COMMAND_AURA,
                    RBAC_PERM_COMMAND_COOLDOWN,
                    RBAC_PERM_COMMAND_DAMAGE,
                    RBAC_PERM_COMMAND_DEV,
                    RBAC_PERM_COMMAND_DIE,
                    RBAC_PERM_COMMAND_GPS,
                    RBAC_PERM_COMMAND_REVIVE,
                    RBAC_PERM_COMMAND_UNAURA,
                    RBAC_PERM_COMMAND_WCHANGE,
                    RBAC_PERM_COMMAND_NPC_INFO,
                    RBAC_PERM_COMMAND_QUEST,
                    RBAC_PERM_COMMAND_QUEST_ADD,
                    RBAC_PERM_COMMAND_QUEST_COMPLETE,
                    RBAC_PERM_COMMAND_QUEST_REMOVE,
                    RBAC_PERM_COMMAND_QUEST_REWARD,
                    RBAC_PERM_COMMAND_RESET,
                    RBAC_PERM_COMMAND_RESET_LEVEL,
                    RBAC_PERM_COMMAND_RESET_SPELLS,
                    RBAC_PERM_COMMAND_RESET_STATS,
                    RBAC_PERM_COMMAND_RESET_TALENTS,
                    RBAC_PERM_COMMAND_RESET_ALL,
                    RBAC_PERM_COMMAND_SERVER,
                    RBAC_PERM_COMMAND_SERVER_IDLERESTART,
                    RBAC_PERM_COMMAND_SERVER_IDLERESTART_CANCEL,
                    RBAC_PERM_COMMAND_SERVER_IDLESHUTDOWN,
                    RBAC_PERM_COMMAND_SERVER_IDLESHUTDOWN_CANCEL,
                    RBAC_PERM_COMMAND_SERVER_INFO,
                    RBAC_PERM_COMMAND_SERVER_RESTART,
                    RBAC_PERM_COMMAND_SERVER_RESTART_CANCEL,
                    RBAC_PERM_COMMAND_SERVER_RESTART_FORCE,
                    RBAC_PERM_COMMAND_SERVER_SET,
                    RBAC_PERM_COMMAND_SERVER_SET_MOTD,
                    RBAC_PERM_COMMAND_SERVER_SHUTDOWN,
                    RBAC_PERM_COMMAND_SERVER_SHUTDOWN_CANCEL,
                    RBAC_PERM_COMMAND_SERVER_SHUTDOWN_FORCE,
                    RBAC_PERM_COMMAND_TICKET_RESET,
                    RBAC_PERM_COMMAND_TICKET_RESET_ALL,
                    RBAC_PERM_COMMAND_TICKET_RESET_BUG,
                    RBAC_PERM_COMMAND_TICKET_RESET_COMPLAINT,
                    RBAC_PERM_COMMAND_TICKET_RESET_SUGGESTION,
                    RBAC_PERM_COMMAND_TICKET_TOGGLESYSTEM,
                ],
            ),
        ];

        let mut permissions = HashMap::new();
        let mut linked_permissions: HashMap<u32, Vec<u32>> = HashMap::new();
        for &(parent, children) in links {
            permissions
                .entry(parent)
                .or_insert_with(|| format!("rbac_{parent}"));
            let entry = linked_permissions.entry(parent).or_default();
            for &child in children {
                permissions
                    .entry(child)
                    .or_insert_with(|| format!("rbac_{child}"));
                entry.push(child);
            }
        }
        permissions
            .entry(RBAC_PERM_CANNOT_EARN_ACHIEVEMENTS)
            .or_insert_with(|| "cannot_earn_achievements".to_string());

        let default_permissions = HashMap::from([
            (0_u8, vec![RBAC_GROUP_PLAYER]),
            (1_u8, vec![RBAC_GROUP_MODERATOR]),
            (2_u8, vec![RBAC_GROUP_GAMEMASTER]),
            (3_u8, vec![RBAC_GROUP_ADMINISTRATOR]),
        ]);

        Self {
            permissions,
            linked_permissions,
            default_permissions,
        }
    }

    pub fn permission_name_like_cpp(&self, id: u32) -> Option<&str> {
        self.permissions.get(&id).map(String::as_str)
    }

    pub fn default_permissions_for_security_like_cpp(&self, security: u8) -> &[u32] {
        // C++ `AccountMgr::GetRBACDefaultPermissions(secLevel)` clamps console/higher levels to 3 if unmapped.
        if let Some(perms) = self.default_permissions.get(&security) {
            perms.as_slice()
        } else if security > 3
            && let Some(perms) = self.default_permissions.get(&3)
        {
            perms.as_slice()
        } else {
            &[]
        }
    }

    /// Cycle-safe transitive expansion matching C++ `RBACData::ExpandPermissions`
    /// (`RBAC.cpp:247-281`).
    pub fn expand_permissions_like_cpp(&self, roots: impl IntoIterator<Item = u32>) -> HashSet<u32> {
        let mut queue: VecDeque<u32> = roots.into_iter().collect();
        let mut expanded = HashSet::new();
        while let Some(permission_id) = queue.pop_front() {
            if !expanded.insert(permission_id) {
                continue;
            }
            if let Some(children) = self.linked_permissions.get(&permission_id) {
                for &child in children {
                    if !expanded.contains(&child) {
                        queue.push_back(child);
                    }
                }
            }
        }
        expanded
    }

    pub fn len(&self) -> usize {
        self.permissions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.permissions.is_empty()
    }
}

/// Effective RBAC permissions for a single authenticated session
/// (`RBACData::CalculateNewPermissions`, `RBAC.cpp:200-233`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RbacAccountPermissionsLikeCpp {
    effective: HashSet<u32>,
}

impl RbacAccountPermissionsLikeCpp {
    /// Compute effective permissions matching C++ `RBACData::LoadFromDBCallback`
    /// and `RBACData::CalculateNewPermissions`:
    /// `effective = expand(defaults(security) ∪ explicit_granted) \ expand(explicit_denied)`.
    ///
    /// Explicit rows are expected in C++ SQL order (`ORDER BY permissionId, realmId`):
    /// the first row for a given `permission_id` sets that explicit entry (so
    /// `GrantPermission` / `DenyPermission` no-op on subsequent duplicates for the
    /// same ID, matching `RBAC.cpp:85-139` & `LoadFromDBCallback`).
    pub fn compute_effective_like_cpp(
        security: u8,
        explicit_rows: &[(u32, bool)],
        catalog: &RbacCatalogLikeCpp,
    ) -> Self {
        let mut granted_roots: HashSet<u32> = HashSet::new();
        let mut denied_roots: HashSet<u32> = HashSet::new();

        for &(permission_id, granted) in explicit_rows {
            if granted_roots.contains(&permission_id) || denied_roots.contains(&permission_id) {
                continue;
            }
            if granted {
                granted_roots.insert(permission_id);
            } else {
                denied_roots.insert(permission_id);
            }
        }

        for &default_perm in catalog.default_permissions_for_security_like_cpp(security) {
            if !denied_roots.contains(&default_perm) {
                granted_roots.insert(default_perm);
            }
        }

        let mut effective = catalog.expand_permissions_like_cpp(granted_roots);
        let denied_expanded = catalog.expand_permissions_like_cpp(denied_roots);
        for denied in denied_expanded {
            effective.remove(&denied);
        }
        Self { effective }
    }

    /// Convenience helper computing effective permissions against the process-wide
    /// `RbacCatalogLikeCpp::global_live_catalog_like_cpp()`.
    pub fn compute_global_effective_like_cpp(
        security: u8,
        explicit_rows: &[(u32, bool)],
    ) -> Arc<Self> {
        let catalog = RbacCatalogLikeCpp::global_live_catalog_like_cpp();
        Arc::new(Self::compute_effective_like_cpp(
            security,
            explicit_rows,
            catalog.as_ref(),
        ))
    }

    /// Cache computed effective RBAC permissions for `account_id` at world login
    /// (`DbAccountLookup::lookup_account`) so `HubRef::has_rbac_permission_like_cpp`
    /// honors explicit `auth.rbac_account_permissions` rows without altering
    /// `create_session` wiring.
    pub fn install_account_live_permissions_like_cpp(account_id: u32, perms: Arc<Self>) {
        let map = LIVE_ACCOUNT_RBAC_PERMISSIONS_LIKE_CPP.get_or_init(|| RwLock::new(HashMap::new()));
        if let Ok(mut guard) = map.write() {
            guard.insert(account_id, perms);
        }
    }

    /// Lookup cached live RBAC permissions for `account_id`, if loaded from `auth` DB.
    pub fn account_live_permissions_like_cpp(account_id: u32) -> Option<Arc<Self>> {
        LIVE_ACCOUNT_RBAC_PERMISSIONS_LIKE_CPP
            .get()
            .and_then(|map| map.read().ok())
            .and_then(|guard| guard.get(&account_id).map(Arc::clone))
    }

    /// C++ `WorldSession::HasPermission(uint32 permissionId)`.
    pub fn has_permission_like_cpp(&self, permission_id: u32) -> bool {
        self.effective.contains(&permission_id)
    }

    pub fn effective_permissions_like_cpp(&self) -> &HashSet<u32> {
        &self.effective
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rbac_default_hierarchy_grants_and_isolates_roles_like_cpp() {
        let catalog = RbacCatalogLikeCpp::default_wotlk_like_cpp();

        let player = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(0, &[], &catalog);
        assert!(player.has_permission_like_cpp(RBAC_PERM_JOIN_DUNGEON_FINDER));
        assert!(player.has_permission_like_cpp(RBAC_PERM_COMMAND_HELP));
        assert!(player.has_permission_like_cpp(RBAC_PERM_COMMAND_COMMANDS));
        assert!(player.has_permission_like_cpp(RBAC_PERM_COMMAND_SAVE));
        assert!(!player.has_permission_like_cpp(RBAC_PERM_COMMANDS_NOTIFY_COMMAND_NOT_FOUND_ERROR));
        assert!(!player.has_permission_like_cpp(RBAC_PERM_COMMAND_TELE));
        assert!(!player.has_permission_like_cpp(RBAC_PERM_COMMAND_WCHANGE));

        let moderator = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(1, &[], &catalog);
        assert!(moderator.has_permission_like_cpp(RBAC_PERM_INSTANT_LOGOUT));
        assert!(
            moderator.has_permission_like_cpp(RBAC_PERM_COMMANDS_NOTIFY_COMMAND_NOT_FOUND_ERROR)
        );
        assert!(moderator.has_permission_like_cpp(RBAC_PERM_COMMAND_TELE));
        assert!(moderator.has_permission_like_cpp(RBAC_PERM_COMMAND_GM));
        assert!(!moderator.has_permission_like_cpp(RBAC_PERM_COMMAND_CHEAT_GOD));

        let admin = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(3, &[], &catalog);
        assert!(admin.has_permission_like_cpp(RBAC_PERM_COMMAND_CHEAT_GOD));
        assert!(admin.has_permission_like_cpp(RBAC_PERM_COMMAND_WCHANGE));
        assert!(admin.has_permission_like_cpp(RBAC_PERM_COMMAND_SERVER_INFO));
        assert!(admin.has_permission_like_cpp(RBAC_PERM_COMMAND_TELE));
    }

    #[test]
    fn rbac_explicit_grant_and_deny_precedence_matches_cpp() {
        let catalog = RbacCatalogLikeCpp::default_wotlk_like_cpp();

        // Explicit grant gives a security=0 player `.gps` and `.tele`.
        let granted_player = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(
            0,
            &[
                (RBAC_PERM_COMMAND_GPS, true),
                (RBAC_PERM_COMMAND_TELE, true),
            ],
            &catalog,
        );
        assert!(granted_player.has_permission_like_cpp(RBAC_PERM_COMMAND_GPS));
        assert!(granted_player.has_permission_like_cpp(RBAC_PERM_COMMAND_TELE));
        assert!(!granted_player.has_permission_like_cpp(RBAC_PERM_COMMAND_DIE));

        // Explicit deny on a single permission strips it even from security=3 admin.
        let denied_admin = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(
            3,
            &[(RBAC_PERM_COMMAND_TELE, false)],
            &catalog,
        );
        assert!(!denied_admin.has_permission_like_cpp(RBAC_PERM_COMMAND_TELE));
        assert!(denied_admin.has_permission_like_cpp(RBAC_PERM_COMMAND_GPS));

        // Explicit deny on an entire role expands and removes all linked children.
        let denied_role = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(
            3,
            &[(RBAC_ROLE_MODERATOR, false)],
            &catalog,
        );
        assert!(!denied_role.has_permission_like_cpp(RBAC_PERM_COMMAND_TELE));
        assert!(!denied_role.has_permission_like_cpp(RBAC_PERM_COMMAND_MODIFY_MONEY));
        assert!(denied_role.has_permission_like_cpp(RBAC_PERM_COMMAND_GPS));
    }

    #[test]
    fn rbac_expand_handles_cycles_without_looping() {
        let catalog = RbacCatalogLikeCpp::from_db_rows_like_cpp(
            [(1, "a".into()), (2, "b".into()), (3, "c".into())],
            [(1, 2), (2, 1), (2, 3)],
            [(0, 1)],
        );
        let eff = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(0, &[], &catalog);
        assert!(eff.has_permission_like_cpp(1));
        assert!(eff.has_permission_like_cpp(2));
        assert!(eff.has_permission_like_cpp(3));
    }

    #[test]
    fn rbac_pack3_role_assignments_and_isolation_like_cpp() {
        let catalog = RbacCatalogLikeCpp::default_wotlk_like_cpp();
        let player = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(0, &[], &catalog);
        let moderator = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(1, &[], &catalog);
        let gm = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(2, &[], &catalog);
        let admin = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(3, &[], &catalog);

        let mod_perms = [
            RBAC_PERM_COMMAND_ANNOUNCE,
            RBAC_PERM_COMMAND_GMANNOUNCE,
            RBAC_PERM_COMMAND_GMNOTIFY,
            RBAC_PERM_COMMAND_NOTIFY,
            RBAC_PERM_COMMAND_PINFO,
            RBAC_PERM_COMMAND_MUTEHISTORY,
            RBAC_PERM_COMMAND_SERVER_MOTD,
        ];
        for perm in mod_perms {
            assert!(!player.has_permission_like_cpp(perm));
            assert!(moderator.has_permission_like_cpp(perm));
            assert!(gm.has_permission_like_cpp(perm));
            assert!(admin.has_permission_like_cpp(perm));
        }

        let gm_perms = [
            RBAC_PERM_COMMAND_LIST_CREATURE,
            RBAC_PERM_COMMAND_LIST_ITEM,
            RBAC_PERM_COMMAND_LIST_OBJECT,
            RBAC_PERM_COMMAND_LIST_AURAS,
            RBAC_PERM_COMMAND_BINDSIGHT,
            RBAC_PERM_COMMAND_UNBINDSIGHT,
            RBAC_PERM_COMMAND_POSSESS,
            RBAC_PERM_COMMAND_UNPOSSESS,
        ];
        for perm in gm_perms {
            assert!(!moderator.has_permission_like_cpp(perm));
            assert!(gm.has_permission_like_cpp(perm));
            assert!(admin.has_permission_like_cpp(perm));
        }

        let admin_perms = [
            RBAC_PERM_COMMAND_RESET,
            RBAC_PERM_COMMAND_RESET_LEVEL,
            RBAC_PERM_COMMAND_RESET_SPELLS,
            RBAC_PERM_COMMAND_RESET_STATS,
            RBAC_PERM_COMMAND_RESET_TALENTS,
            RBAC_PERM_COMMAND_RESET_ALL,
            RBAC_PERM_COMMAND_SERVER_IDLERESTART,
            RBAC_PERM_COMMAND_SERVER_IDLERESTART_CANCEL,
            RBAC_PERM_COMMAND_SERVER_IDLESHUTDOWN,
            RBAC_PERM_COMMAND_SERVER_IDLESHUTDOWN_CANCEL,
            RBAC_PERM_COMMAND_SERVER_RESTART,
            RBAC_PERM_COMMAND_SERVER_RESTART_CANCEL,
            RBAC_PERM_COMMAND_SERVER_SET,
            RBAC_PERM_COMMAND_SERVER_SET_MOTD,
            RBAC_PERM_COMMAND_SERVER_SHUTDOWN,
            RBAC_PERM_COMMAND_SERVER_SHUTDOWN_CANCEL,
            RBAC_PERM_COMMAND_SERVER_SHUTDOWN_FORCE,
            RBAC_PERM_COMMAND_SERVER_RESTART_FORCE,
        ];
        for perm in admin_perms {
            assert!(!gm.has_permission_like_cpp(perm));
            assert!(admin.has_permission_like_cpp(perm));
        }
    }
}
