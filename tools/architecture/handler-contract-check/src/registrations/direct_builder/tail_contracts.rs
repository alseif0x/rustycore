use super::*;

const CHARACTER_ROOT_EXPORTS: &[&str] = &[
    "CharacterHandlerCxLikeCpp",
    "CharacterHandlerHostLikeCpp",
    "register_character_handlers_like_cpp",
];
const CHARACTER_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "character_handlers",
    exports: CHARACTER_ROOT_EXPORTS,
}];

pub(crate) const CHARACTER_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationCharacter",
    package: "wow-world-character",
    module: "crate::character_handlers",
    registrar: "register_character_handlers_like_cpp",
    host_trait: "CharacterHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: CHARACTER_FACADES,
};

const BATTLE_PET_ROOT_EXPORTS: &[&str] = &[
    "BattlePetHandlerCxLikeCpp",
    "BattlePetHandlerHostLikeCpp",
    "register_battle_pet_handlers_like_cpp",
];
const BATTLE_PET_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "battle_pet_handlers",
    exports: BATTLE_PET_ROOT_EXPORTS,
}];

pub(crate) const BATTLE_PET_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationBattlePet",
    package: "wow-world-inventory",
    module: "crate::battle_pet_handlers",
    registrar: "register_battle_pet_handlers_like_cpp",
    host_trait: "BattlePetHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: BATTLE_PET_FACADES,
};

const NPC_ROOT_EXPORTS: &[&str] = &[
    "NpcHandlerCxLikeCpp",
    "NpcHandlerHostLikeCpp",
    "register_npc_handlers_like_cpp",
];
const NPC_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "npc_handlers",
    exports: NPC_ROOT_EXPORTS,
}];

const MOVEMENT_ROOT_EXPORTS: &[&str] = &[
    "MovementHandlerCxLikeCpp",
    "MovementHandlerHostLikeCpp",
    "register_movement_handlers_like_cpp",
];
const MOVEMENT_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "movement_handlers",
    exports: MOVEMENT_ROOT_EXPORTS,
}];

pub(crate) const MOVEMENT_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationMovement",
    package: "wow-world-entities",
    module: "crate::movement_handlers",
    registrar: "register_movement_handlers_like_cpp",
    host_trait: "MovementHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: MOVEMENT_FACADES,
};

/// The exact owner module of the mechanical movement registration tail (#1263 F5).
pub(crate) const MOVEMENT_TAIL_OWNER_MODULE: &str = "crate::movement_handlers::tail_registrations";

/// The exact registrar of the mechanical movement registration tail.
pub(crate) const MOVEMENT_TAIL_REGISTRAR_NAME: &str = "register_movement_tail_handlers_like_cpp";

/// The three statement macros the movement tail is allowed to declare.
///
/// They are discovered structurally (one unconditional arm whose expansion is
/// exactly one `$builder.register(PacketHandlerEntry { .. })?`) and this closed
/// set is the only accepted declaration set; no other builder registration
/// macro may exist anywhere in the scanned sources.
pub(crate) const MOVEMENT_TAIL_REGISTRATION_MACROS: &[&str] =
    super::super::EXPECTED_REGISTRATION_MACROS;

const MOVEMENT_TAIL_ROOT_EXPORTS: &[&str] = &[MOVEMENT_TAIL_REGISTRAR_NAME];
const MOVEMENT_TAIL_FACADES: &[RegistrarFacadeContract] = &[
    RegistrarFacadeContract {
        module: "crate",
        child: "movement_handlers",
        exports: MOVEMENT_TAIL_ROOT_EXPORTS,
    },
    RegistrarFacadeContract {
        module: "crate::movement_handlers",
        child: "tail_registrations",
        exports: MOVEMENT_TAIL_ROOT_EXPORTS,
    },
];

pub(crate) const MOVEMENT_TAIL_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationMovementTail",
    package: "wow-world-entities",
    module: MOVEMENT_TAIL_OWNER_MODULE,
    registrar: MOVEMENT_TAIL_REGISTRAR_NAME,
    host_trait: "MovementHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: MOVEMENT_TAIL_FACADES,
};

const TRAINER_ROOT_EXPORTS: &[&str] = &[
    "TrainerHandlerHostLikeCpp",
    "register_trainer_handlers_like_cpp",
];
const TRAINER_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "trainer_handlers",
    exports: TRAINER_ROOT_EXPORTS,
}];

pub(crate) const TRAINER_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationTrainer",
    package: "wow-world-application",
    module: "crate::trainer_handlers",
    registrar: "register_trainer_handlers_like_cpp",
    host_trait: "TrainerHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: TRAINER_FACADES,
};

const CHARACTER_ACCOUNT_ROOT_EXPORTS: &[&str] = &[
    "CharacterAccountHandlerHostLikeCpp",
    "register_character_account_handlers_like_cpp",
];
const CHARACTER_ACCOUNT_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "character_account_handlers",
    exports: CHARACTER_ACCOUNT_ROOT_EXPORTS,
}];

/// The character/account registration family (#1263 F5 remaining families).
///
/// It is the only direct owner that carries the session's catalog view into its
/// host contract, because the legacy `inventory::submit!` closures it replaces
/// destructured that view (`id_generators.item`, `creature_spawns`,
/// `bank_bag_slot_prices`, `quest_info`) at the registration site.
pub(crate) const CHARACTER_ACCOUNT_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationCharacterAccount",
    package: "wow-world-application",
    module: "crate::character_account_handlers",
    registrar: "register_character_account_handlers_like_cpp",
    host_trait: "CharacterAccountHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: CHARACTER_ACCOUNT_FACADES,
};

const QUEST_ROOT_EXPORTS: &[&str] = &[
    "QuestHandlerHostLikeCpp",
    "register_quest_handlers_like_cpp",
];
const QUEST_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "quest_handlers",
    exports: QUEST_ROOT_EXPORTS,
}];

/// The quest-giver interaction registration family (#1263 F5 remaining
/// families).
///
/// Like the character/account family it carries the session's catalog view into
/// its host contract, because the legacy `inventory::submit!` closures it
/// replaces destructured that view (`adventure_map_pois`, `quest_info`,
/// `id_generators.item`) at the registration site.
pub(crate) const QUEST_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationQuest",
    package: "wow-world-quest",
    module: "crate::quest_handlers",
    registrar: "register_quest_handlers_like_cpp",
    host_trait: "QuestHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: QUEST_FACADES,
};

const VOID_STORAGE_ROOT_EXPORTS: &[&str] = &[
    "VoidStorageHandlerHostLikeCpp",
    "register_void_storage_handlers_like_cpp",
];
const VOID_STORAGE_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "void_storage_handlers",
    exports: VOID_STORAGE_ROOT_EXPORTS,
}];

/// The void-storage registration family (#1263 F5 deferred families).
///
/// Its host contract keeps inventory/money persistence (the exclusive money
/// fence, the void-storage persistence port and its COMMIT outcome) with the
/// World session; the legacy closures destructured `id_generators` at the
/// registration site, so the host receives the catalog view.
pub(crate) const VOID_STORAGE_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "InventoryVoidStorage",
    package: "wow-world-inventory",
    module: "crate::void_storage_handlers",
    registrar: "register_void_storage_handlers_like_cpp",
    host_trait: "VoidStorageHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: VOID_STORAGE_FACADES,
};

const TALENT_ROOT_EXPORTS: &[&str] = &[
    "TalentHandlerHostLikeCpp",
    "register_talent_handlers_like_cpp",
];
const TALENT_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "talent_handlers",
    exports: TALENT_ROOT_EXPORTS,
}];

/// The talent registration family (#1263 F5 deferred families).
///
/// Its host contract keeps the talent-reset commit and its post-COMMIT
/// publication with the World session; the legacy closures destructured
/// `id_generators.item`, `progression.no_reset_talent_cost` and
/// `player_bootstrap.talent_tabs`, so the host receives the catalog view.
pub(crate) const TALENT_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationTalent",
    package: "wow-world-application",
    module: "crate::talent_handlers",
    registrar: "register_talent_handlers_like_cpp",
    host_trait: "TalentHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: TALENT_FACADES,
};

const CORPSE_ROOT_EXPORTS: &[&str] = &[
    "CorpseHandlerHostLikeCpp",
    "register_corpse_handlers_like_cpp",
];
const CORPSE_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "corpse_registrations",
    exports: CORPSE_ROOT_EXPORTS,
}];

/// The death/resurrection/corpse registration family (#1263 F5 deferred
/// families).
///
/// Its host contract keeps death, resurrection and the map transitions they
/// end in with the World session; the legacy closures destructured
/// `graveyards`, so the host receives the catalog view.
pub(crate) const CORPSE_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationCorpse",
    package: "wow-world-entities",
    module: "crate::corpse_registrations",
    registrar: "register_corpse_handlers_like_cpp",
    host_trait: "CorpseHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: CORPSE_FACADES,
};

pub(crate) const NPC_REGISTRAR: DirectRegistrarContract = DirectRegistrarContract {
    owner: "ApplicationNpc",
    package: "wow-world-interaction",
    module: "crate::npc_handlers",
    registrar: "register_npc_handlers_like_cpp",
    host_trait: "NpcHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: NPC_FACADES,
};

/// Exact direct registrars which exist in the current source tree.
pub(crate) const DIRECT_REGISTRAR_CONTRACTS: &[DirectRegistrarContract] = &[
    INVENTORY_REGISTRAR,
    INSTANCES_REGISTRAR,
    EQUIPMENT_SET_USE_REGISTRAR,
    BANK_REGISTRAR,
    SOCIAL_INSPECT_REGISTRAR,
    ACCOUNT_DATA_REGISTRAR,
    REPUTATION_REGISTRAR,
    SUPPORT_REGISTRAR,
    CLIENT_STATE_REGISTRAR,
    CALENDAR_REGISTRAR,
    CHAT_REGISTRAR,
    SOCIAL_CONTACTS_REGISTRAR,
    ARENA_TEAM_REGISTRAR,
    BATTLENET_REGISTRAR,
    DATA_SERVICE_REGISTRAR,
    SOCIAL_GROUP_REGISTRAR,
    APPLICATION_GROUP_REGISTRAR,
    GUILD_REGISTRAR,
    QUEST_QUERY_REGISTRAR,
    COMBAT_REGISTRAR,
    PLAYER_REGISTRAR,
    COLLECTIONS_REGISTRAR,
    TRAVEL_REGISTRAR,
    BATTLEGROUND_REGISTRAR,
    DUNGEON_FINDING_REGISTRAR,
    GAMEOBJECT_REGISTRAR,
    VEHICLE_REGISTRAR,
    LOOT_REGISTRAR,
    CHARACTER_QUERY_REGISTRAR,
    TRADE_REGISTRAR,
    SPELL_REGISTRAR,
    GUILD_BANK_REGISTRAR,
    CHARACTER_REGISTRAR,
    BATTLE_PET_REGISTRAR,
    NPC_REGISTRAR,
    MOVEMENT_REGISTRAR,
    MOVEMENT_TAIL_REGISTRAR,
    TRAINER_REGISTRAR,
    CHARACTER_ACCOUNT_REGISTRAR,
    QUEST_REGISTRAR,
    VOID_STORAGE_REGISTRAR,
    TALENT_REGISTRAR,
    CORPSE_REGISTRAR,
];
