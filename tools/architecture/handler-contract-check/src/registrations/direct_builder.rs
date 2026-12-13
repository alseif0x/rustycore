// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Exact source grammar for finitely declared owner-specific `RegistryBuilder` registrars.

use std::collections::BTreeSet;
use std::path::Path;

use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use syn::visit::Visit;
use syn::{
    Attribute, Expr, FnArg, Item, ItemFn, Lit, Meta, Pat, Stmt, Type, TypeParamBound, UseTree,
    Visibility, WherePredicate,
};

use super::{
    builder_registration_macro_invocation_opcode, builder_registration_macro_shape, ident_is,
};

mod analyzer;
mod tail_contracts;
pub(crate) use self::analyzer::*;
pub(crate) use self::tail_contracts::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RegistrarFacadeContract {
    pub(crate) module: &'static str,
    pub(crate) child: &'static str,
    pub(crate) exports: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DirectRegistrarContract {
    pub(crate) owner: &'static str,
    pub(crate) package: &'static str,
    pub(crate) module: &'static str,
    pub(crate) registrar: &'static str,
    pub(crate) host_trait: &'static str,
    pub(crate) production_type_args: &'static [&'static str],
    pub(crate) facades: &'static [RegistrarFacadeContract],
}

const INVENTORY_ROOT_EXPORTS: &[&str] = &[
    "AuctionHandlerCxLikeCpp",
    "ItemTextQueryHandlerCxLikeCpp",
    "EquipmentSetsHandlerCxLikeCpp",
    "InventoryHandlerHostLikeCpp",
    "EquipmentSetsSaveCxLikeCpp",
    "register_inventory_handlers_like_cpp",
];
const INVENTORY_HANDLER_EXPORTS: &[&str] = &[
    "ItemTextQueryHandlerCxLikeCpp",
    "EquipmentSetsHandlerCxLikeCpp",
    "InventoryHandlerHostLikeCpp",
    "register_inventory_handlers_like_cpp",
];
const INVENTORY_FACADES: &[RegistrarFacadeContract] = &[
    RegistrarFacadeContract {
        module: "crate",
        child: "handlers",
        exports: INVENTORY_ROOT_EXPORTS,
    },
    RegistrarFacadeContract {
        module: "crate::handlers",
        child: "equipment_sets",
        exports: INVENTORY_HANDLER_EXPORTS,
    },
];

pub(crate) const INVENTORY_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "Inventory",
    package: "wow-world-inventory",
    module: "crate::handlers::equipment_sets",
    registrar: "register_inventory_handlers_like_cpp",
    host_trait: "InventoryHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: INVENTORY_FACADES,
};

const INSTANCES_ROOT_EXPORTS: &[&str] = &[
    "handle_instance_lock_response_like_cpp",
    "handle_request_raid_info_like_cpp",
    "handle_reset_instances_like_cpp",
    "handle_set_difficulty_id_like_cpp",
    "handle_set_dungeon_difficulty_like_cpp",
    "handle_set_raid_difficulty_like_cpp",
    "handle_set_saved_instance_extend_like_cpp",
    "handle_toggle_difficulty_like_cpp",
    "register_instance_handlers_like_cpp",
    "reset_represented_instances_like_cpp",
    "InstanceDifficultyHandlerCxLikeCpp",
    "InstanceLockOperationsHandlerCxLikeCpp",
    "InstanceLockResponseOutcomeLikeCpp",
    "InstanceRaidInfoHandlerCxLikeCpp",
    "InstanceResetMethodLikeCpp",
    "InstancesHandlerHostLikeCpp",
];
const INSTANCES_REGISTRATION_EXPORTS: &[&str] = &["register_instance_handlers_like_cpp"];
const INSTANCES_FACADES: &[RegistrarFacadeContract] = &[
    RegistrarFacadeContract {
        module: "crate",
        child: "handlers",
        exports: INSTANCES_ROOT_EXPORTS,
    },
    RegistrarFacadeContract {
        module: "crate::handlers",
        child: "registration",
        exports: INSTANCES_REGISTRATION_EXPORTS,
    },
];

pub(crate) const INSTANCES_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationInstances",
    package: "wow-world-instances",
    module: "crate::handlers::registration",
    registrar: "register_instance_handlers_like_cpp",
    host_trait: "InstancesHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: INSTANCES_FACADES,
};

const EQUIPMENT_SET_USE_ROOT_EXPORTS: &[&str] = &[
    "register_equipment_set_use_handler_like_cpp",
    "EquipmentSetUseContextLikeCpp",
    "EquipmentSetUseHandlerHostLikeCpp",
    "EquipmentSetUseItemModsStoresLikeCpp",
];
// #1363 slice Q2: the registrar moved to inventory, whose `equipment_set_use`
// module already holds the slot/plan helpers, so it lives in
// `equipment_set_use_handlers` (as `bank_handlers`). The owner label is unchanged.
const EQUIPMENT_SET_USE_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "equipment_set_use_handlers",
    exports: EQUIPMENT_SET_USE_ROOT_EXPORTS,
}];

pub(crate) const EQUIPMENT_SET_USE_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationEquipmentSetUse",
    package: "wow-world-inventory",
    module: "crate::equipment_set_use_handlers",
    registrar: "register_equipment_set_use_handler_like_cpp",
    host_trait: "EquipmentSetUseHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: EQUIPMENT_SET_USE_FACADES,
};

const BANK_ROOT_EXPORTS: &[&str] = &[
    "BankSlotFlagApplicationCxLikeCpp",
    "BankHandlerHostLikeCpp",
    "can_use_current_bank_with_access_like_cpp",
    "register_bank_handlers_like_cpp",
];
const BANK_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "bank_handlers",
    exports: BANK_ROOT_EXPORTS,
}];

pub(crate) const BANK_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationBank",
    package: "wow-world-inventory",
    module: "crate::bank_handlers",
    registrar: "register_bank_handlers_like_cpp",
    host_trait: "BankHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: BANK_FACADES,
};

const SOCIAL_INSPECT_ROOT_EXPORTS: &[&str] = &[
    "InspectHandlerCxLikeCpp",
    "SocialInspectHandlerHostLikeCpp",
    "register_social_inspect_handlers_like_cpp",
];
const SOCIAL_INSPECT_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "handlers",
    exports: SOCIAL_INSPECT_ROOT_EXPORTS,
}];

pub(crate) const SOCIAL_INSPECT_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "SocialInspect",
    package: "wow-world-social",
    module: "crate::handlers",
    registrar: "register_social_inspect_handlers_like_cpp",
    host_trait: "SocialInspectHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: SOCIAL_INSPECT_FACADES,
};

const ACCOUNT_DATA_ROOT_EXPORTS: &[&str] = &[
    "AccountDataHandlerCxLikeCpp",
    "AccountDataHandlerHostLikeCpp",
    "register_account_data_handlers_like_cpp",
];
const ACCOUNT_DATA_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "handlers",
    exports: ACCOUNT_DATA_ROOT_EXPORTS,
}];

pub(crate) const ACCOUNT_DATA_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "LifecycleAccountData",
    package: "wow-world-lifecycle",
    module: "crate::handlers",
    registrar: "register_account_data_handlers_like_cpp",
    host_trait: "AccountDataHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: ACCOUNT_DATA_FACADES,
};

const REPUTATION_ROOT_EXPORTS: &[&str] = &[
    "ReputationHandlerCxLikeCpp",
    "ReputationHandlerHostLikeCpp",
    "register_reputation_handlers_like_cpp",
];
const REPUTATION_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "reputation",
    exports: REPUTATION_ROOT_EXPORTS,
}];

pub(crate) const REPUTATION_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationReputation",
    package: "wow-world-social",
    module: "crate::reputation",
    registrar: "register_reputation_handlers_like_cpp",
    host_trait: "ReputationHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: REPUTATION_FACADES,
};

const SUPPORT_ROOT_EXPORTS: &[&str] = &[
    "SupportHandlerCxLikeCpp",
    "SupportHandlerHostLikeCpp",
    "register_support_handlers_like_cpp",
];
const SUPPORT_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "support",
    exports: SUPPORT_ROOT_EXPORTS,
}];

pub(crate) const SUPPORT_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "LifecycleSupport",
    package: "wow-world-lifecycle",
    module: "crate::support",
    registrar: "register_support_handlers_like_cpp",
    host_trait: "SupportHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: SUPPORT_FACADES,
};

const CLIENT_STATE_ROOT_EXPORTS: &[&str] = &[
    "ClientStateHandlerCxLikeCpp",
    "ClientStateHandlerHostLikeCpp",
    "register_client_state_handlers_like_cpp",
];
const CLIENT_STATE_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "client_state",
    exports: CLIENT_STATE_ROOT_EXPORTS,
}];

pub(crate) const CLIENT_STATE_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationClientState",
    package: "wow-world-lifecycle",
    module: "crate::client_state",
    registrar: "register_client_state_handlers_like_cpp",
    host_trait: "ClientStateHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: CLIENT_STATE_FACADES,
};

const CALENDAR_ROOT_EXPORTS: &[&str] = &[
    "CalendarHandlerCxLikeCpp",
    "CalendarHandlerHostLikeCpp",
    "register_calendar_handlers_like_cpp",
];
const CALENDAR_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "calendar_handlers",
    exports: CALENDAR_ROOT_EXPORTS,
}];

pub(crate) const CALENDAR_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "SocialCalendar",
    package: "wow-world-social",
    module: "crate::calendar_handlers",
    registrar: "register_calendar_handlers_like_cpp",
    host_trait: "CalendarHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: CALENDAR_FACADES,
};

const CHAT_ROOT_EXPORTS: &[&str] = &[
    "ChatHandlerCxLikeCpp",
    "ChatHandlerHostLikeCpp",
    "register_chat_handlers_like_cpp",
];
const CHAT_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "chat_handlers",
    exports: CHAT_ROOT_EXPORTS,
}];

pub(crate) const CHAT_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "SocialChat",
    package: "wow-world-social",
    module: "crate::chat_handlers",
    registrar: "register_chat_handlers_like_cpp",
    host_trait: "ChatHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: CHAT_FACADES,
};

const SOCIAL_CONTACTS_ROOT_EXPORTS: &[&str] = &[
    "SocialContactsHandlerCxLikeCpp",
    "SocialContactsHandlerHostLikeCpp",
    "register_social_contacts_handlers_like_cpp",
];
const SOCIAL_CONTACTS_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "social_contacts_handlers",
    exports: SOCIAL_CONTACTS_ROOT_EXPORTS,
}];

pub(crate) const SOCIAL_CONTACTS_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "SocialContacts",
    package: "wow-world-social",
    module: "crate::social_contacts_handlers",
    registrar: "register_social_contacts_handlers_like_cpp",
    host_trait: "SocialContactsHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: SOCIAL_CONTACTS_FACADES,
};

const ARENA_TEAM_ROOT_EXPORTS: &[&str] = &[
    "ArenaTeamHandlerCxLikeCpp",
    "ArenaTeamHandlerHostLikeCpp",
    "register_arena_team_handlers_like_cpp",
];
const ARENA_TEAM_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "arena_team_handlers",
    exports: ARENA_TEAM_ROOT_EXPORTS,
}];

pub(crate) const ARENA_TEAM_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "SocialArenaTeam",
    package: "wow-world-social",
    module: "crate::arena_team_handlers",
    registrar: "register_arena_team_handlers_like_cpp",
    host_trait: "ArenaTeamHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: ARENA_TEAM_FACADES,
};

const BATTLENET_ROOT_EXPORTS: &[&str] = &[
    "BattlenetHandlerCxLikeCpp",
    "BattlenetHandlerHostLikeCpp",
    "register_battlenet_handlers_like_cpp",
];
const BATTLENET_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "battlenet_handlers",
    exports: BATTLENET_ROOT_EXPORTS,
}];

pub(crate) const BATTLENET_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "LifecycleBattlenet",
    package: "wow-world-lifecycle",
    module: "crate::battlenet_handlers",
    registrar: "register_battlenet_handlers_like_cpp",
    host_trait: "BattlenetHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: BATTLENET_FACADES,
};

const DATA_SERVICE_ROOT_EXPORTS: &[&str] = &[
    "DataServiceHandlerCxLikeCpp",
    "DataServiceHandlerHostLikeCpp",
    "register_data_service_handlers_like_cpp",
];
const DATA_SERVICE_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "data_service_handlers",
    exports: DATA_SERVICE_ROOT_EXPORTS,
}];

pub(crate) const DATA_SERVICE_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationDataService",
    package: "wow-world-lifecycle",
    module: "crate::data_service_handlers",
    registrar: "register_data_service_handlers_like_cpp",
    host_trait: "DataServiceHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: DATA_SERVICE_FACADES,
};

const SOCIAL_GROUP_ROOT_EXPORTS: &[&str] = &[
    "SocialGroupHandlerCxLikeCpp",
    "SocialGroupHandlerHostLikeCpp",
    "register_social_group_handlers_like_cpp",
];
const SOCIAL_GROUP_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "group_handlers",
    exports: SOCIAL_GROUP_ROOT_EXPORTS,
}];

pub(crate) const SOCIAL_GROUP_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "SocialGroup",
    package: "wow-world-social",
    module: "crate::group_handlers",
    registrar: "register_social_group_handlers_like_cpp",
    host_trait: "SocialGroupHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: SOCIAL_GROUP_FACADES,
};

const APPLICATION_GROUP_ROOT_EXPORTS: &[&str] = &[
    "GroupHandlerCxLikeCpp",
    "GroupHandlerHostLikeCpp",
    "register_group_handlers_like_cpp",
];
const APPLICATION_GROUP_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "group_handlers",
    exports: APPLICATION_GROUP_ROOT_EXPORTS,
}];

pub(crate) const APPLICATION_GROUP_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationGroup",
    package: "wow-world-instances",
    module: "crate::group_handlers",
    registrar: "register_group_handlers_like_cpp",
    host_trait: "GroupHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: APPLICATION_GROUP_FACADES,
};

const GUILD_ROOT_EXPORTS: &[&str] = &[
    "GuildHandlerCxLikeCpp",
    "GuildHandlerHostLikeCpp",
    "register_guild_handlers_like_cpp",
];
const GUILD_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "guild_handlers",
    exports: GUILD_ROOT_EXPORTS,
}];

pub(crate) const GUILD_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "SocialGuild",
    package: "wow-world-social",
    module: "crate::guild_handlers",
    registrar: "register_guild_handlers_like_cpp",
    host_trait: "GuildHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: GUILD_FACADES,
};

const QUEST_QUERY_ROOT_EXPORTS: &[&str] = &[
    "QuestQueryHandlerCxLikeCpp",
    "QuestQueryHandlerHostLikeCpp",
    "register_quest_query_handlers_like_cpp",
];
const QUEST_QUERY_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "quest_query_handlers",
    exports: QUEST_QUERY_ROOT_EXPORTS,
}];

pub(crate) const QUEST_QUERY_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationQuestQuery",
    package: "wow-world-quest",
    module: "crate::quest_query_handlers",
    registrar: "register_quest_query_handlers_like_cpp",
    host_trait: "QuestQueryHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: QUEST_QUERY_FACADES,
};

const COMBAT_ROOT_EXPORTS: &[&str] = &[
    "CombatHandlerCxLikeCpp",
    "CombatHandlerHostLikeCpp",
    "register_combat_handlers_like_cpp",
];
const COMBAT_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "combat_handlers",
    exports: COMBAT_ROOT_EXPORTS,
}];

pub(crate) const COMBAT_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationCombat",
    package: "wow-world-entities",
    module: "crate::combat_handlers",
    registrar: "register_combat_handlers_like_cpp",
    host_trait: "CombatHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: COMBAT_FACADES,
};

const PLAYER_ROOT_EXPORTS: &[&str] = &[
    "PlayerHandlerCxLikeCpp",
    "PlayerHandlerHostLikeCpp",
    "register_player_handlers_like_cpp",
];
const PLAYER_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "player_handlers",
    exports: PLAYER_ROOT_EXPORTS,
}];

pub(crate) const PLAYER_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationPlayer",
    package: "wow-world-application",
    module: "crate::player_handlers",
    registrar: "register_player_handlers_like_cpp",
    host_trait: "PlayerHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: PLAYER_FACADES,
};

const COLLECTIONS_ROOT_EXPORTS: &[&str] = &[
    "CollectionsHandlerCxLikeCpp",
    "CollectionsHandlerHostLikeCpp",
    "register_collections_handlers_like_cpp",
];
const COLLECTIONS_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "collections_handlers",
    exports: COLLECTIONS_ROOT_EXPORTS,
}];

pub(crate) const COLLECTIONS_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationCollections",
    package: "wow-world-inventory",
    module: "crate::collections_handlers",
    registrar: "register_collections_handlers_like_cpp",
    host_trait: "CollectionsHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: COLLECTIONS_FACADES,
};

const TRAVEL_ROOT_EXPORTS: &[&str] = &[
    "TravelHandlerCxLikeCpp",
    "TravelHandlerHostLikeCpp",
    "register_travel_handlers_like_cpp",
];
const TRAVEL_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "travel_handlers",
    exports: TRAVEL_ROOT_EXPORTS,
}];

pub(crate) const TRAVEL_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationTravel",
    package: "wow-world-entities",
    module: "crate::travel_handlers",
    registrar: "register_travel_handlers_like_cpp",
    host_trait: "TravelHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: TRAVEL_FACADES,
};

const BATTLEGROUND_ROOT_EXPORTS: &[&str] = &[
    "BattlegroundHandlerCxLikeCpp",
    "BattlegroundHandlerHostLikeCpp",
    "register_battleground_handlers_like_cpp",
];
const BATTLEGROUND_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "battleground_handlers",
    exports: BATTLEGROUND_ROOT_EXPORTS,
}];

pub(crate) const BATTLEGROUND_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationBattleground",
    package: "wow-world-instances",
    module: "crate::battleground_handlers",
    registrar: "register_battleground_handlers_like_cpp",
    host_trait: "BattlegroundHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: BATTLEGROUND_FACADES,
};

const DUNGEON_FINDING_ROOT_EXPORTS: &[&str] = &[
    "DungeonFindingHandlerCxLikeCpp",
    "DungeonFindingHandlerHostLikeCpp",
    "register_dungeon_finding_handlers_like_cpp",
];
const DUNGEON_FINDING_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "dungeon_finding_handlers",
    exports: DUNGEON_FINDING_ROOT_EXPORTS,
}];

pub(crate) const DUNGEON_FINDING_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationDungeonFinding",
    package: "wow-world-instances",
    module: "crate::dungeon_finding_handlers",
    registrar: "register_dungeon_finding_handlers_like_cpp",
    host_trait: "DungeonFindingHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: DUNGEON_FINDING_FACADES,
};

const GAMEOBJECT_ROOT_EXPORTS: &[&str] = &[
    "GameObjectHandlerCxLikeCpp",
    "GameObjectHandlerHostLikeCpp",
    "register_gameobject_handlers_like_cpp",
];
const GAMEOBJECT_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "gameobject_handlers",
    exports: GAMEOBJECT_ROOT_EXPORTS,
}];

pub(crate) const GAMEOBJECT_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationGameObject",
    package: "wow-world-entities",
    module: "crate::gameobject_handlers",
    registrar: "register_gameobject_handlers_like_cpp",
    host_trait: "GameObjectHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: GAMEOBJECT_FACADES,
};

const VEHICLE_ROOT_EXPORTS: &[&str] = &[
    "VehicleHandlerCxLikeCpp",
    "VehicleHandlerHostLikeCpp",
    "register_vehicle_handlers_like_cpp",
];
const VEHICLE_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "vehicle_handlers",
    exports: VEHICLE_ROOT_EXPORTS,
}];

pub(crate) const VEHICLE_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationVehicle",
    package: "wow-world-entities",
    module: "crate::vehicle_handlers",
    registrar: "register_vehicle_handlers_like_cpp",
    host_trait: "VehicleHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: VEHICLE_FACADES,
};

const LOOT_ROOT_EXPORTS: &[&str] = &[
    "LootHandlerCxLikeCpp",
    "LootHandlerHostLikeCpp",
    "register_loot_handlers_like_cpp",
];
const LOOT_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "loot_handlers",
    exports: LOOT_ROOT_EXPORTS,
}];

pub(crate) const LOOT_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationLoot",
    package: "wow-world-loot-ops",
    module: "crate::loot_handlers",
    registrar: "register_loot_handlers_like_cpp",
    host_trait: "LootHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: LOOT_FACADES,
};

const CHARACTER_QUERY_ROOT_EXPORTS: &[&str] = &[
    "CharacterQueryHandlerCxLikeCpp",
    "CharacterQueryHandlerHostLikeCpp",
    "register_character_query_handlers_like_cpp",
];
const CHARACTER_QUERY_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "character_query_handlers",
    exports: CHARACTER_QUERY_ROOT_EXPORTS,
}];

pub(crate) const CHARACTER_QUERY_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationCharacterQuery",
    package: "wow-world-character",
    module: "crate::character_query_handlers",
    registrar: "register_character_query_handlers_like_cpp",
    host_trait: "CharacterQueryHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: CHARACTER_QUERY_FACADES,
};

const TRADE_ROOT_EXPORTS: &[&str] = &[
    "TradeHandlerCxLikeCpp",
    "TradeHandlerHostLikeCpp",
    "register_trade_handlers_like_cpp",
];
const TRADE_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "trade_handlers",
    exports: TRADE_ROOT_EXPORTS,
}];

pub(crate) const TRADE_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationTrade",
    package: "wow-world-social",
    module: "crate::trade_handlers",
    registrar: "register_trade_handlers_like_cpp",
    host_trait: "TradeHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: TRADE_FACADES,
};

const SPELL_ROOT_EXPORTS: &[&str] = &[
    "SpellHandlerCxLikeCpp",
    "SpellHandlerHostLikeCpp",
    "register_spell_handlers_like_cpp",
];
const SPELL_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "spell_handlers",
    exports: SPELL_ROOT_EXPORTS,
}];

pub(crate) const SPELL_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationSpell",
    package: "wow-world-application",
    module: "crate::spell_handlers",
    registrar: "register_spell_handlers_like_cpp",
    host_trait: "SpellHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: SPELL_FACADES,
};

const GUILD_BANK_ROOT_EXPORTS: &[&str] = &[
    "GuildBankHandlerCxLikeCpp",
    "GuildBankHandlerHostLikeCpp",
    "register_guild_bank_handlers_like_cpp",
];
const GUILD_BANK_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "guild_bank_handlers",
    exports: GUILD_BANK_ROOT_EXPORTS,
}];

pub(crate) const GUILD_BANK_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationGuildBank",
    package: "wow-world-social",
    module: "crate::guild_bank_handlers",
    registrar: "register_guild_bank_handlers_like_cpp",
    host_trait: "GuildBankHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: GUILD_BANK_FACADES,
};
