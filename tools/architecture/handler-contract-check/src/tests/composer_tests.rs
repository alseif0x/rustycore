// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::ownership::{SourceMountContext, WorkspaceSourceMount};
use crate::registrations::{
    ACCOUNT_DATA_REGISTRAR, APPLICATION_GROUP_REGISTRAR, ARENA_TEAM_REGISTRAR, BANK_REGISTRAR,
    BATTLE_PET_REGISTRAR, BATTLEGROUND_REGISTRAR, BATTLENET_REGISTRAR, CALENDAR_REGISTRAR,
    CHARACTER_ACCOUNT_REGISTRAR, CHARACTER_QUERY_REGISTRAR, CHARACTER_REGISTRAR, CHAT_REGISTRAR,
    CLIENT_STATE_REGISTRAR, COLLECTIONS_REGISTRAR, COMBAT_REGISTRAR, CORPSE_REGISTRAR,
    DATA_SERVICE_REGISTRAR, DIRECT_REGISTRAR_CONTRACTS, DUNGEON_FINDING_REGISTRAR,
    DirectRegistrarContract, EQUIPMENT_SET_USE_REGISTRAR, GAMEOBJECT_REGISTRAR,
    GUILD_BANK_REGISTRAR, GUILD_REGISTRAR, INSTANCES_REGISTRAR, INVENTORY_REGISTRAR,
    LOOT_REGISTRAR, MOVEMENT_REGISTRAR, MOVEMENT_TAIL_REGISTRAR, NPC_REGISTRAR, PLAYER_REGISTRAR,
    QUEST_QUERY_REGISTRAR, QUEST_REGISTRAR, REPUTATION_REGISTRAR, RegistrarFacadeContract,
    SOCIAL_CONTACTS_REGISTRAR, SOCIAL_GROUP_REGISTRAR, SOCIAL_INSPECT_REGISTRAR, SPELL_REGISTRAR,
    SUPPORT_REGISTRAR, TALENT_REGISTRAR, TRADE_REGISTRAR, TRAINER_REGISTRAR, TRAVEL_REGISTRAR,
    VEHICLE_REGISTRAR, VOID_STORAGE_REGISTRAR, validate_composition_mounts,
    validate_composition_mounts_with_contracts,
};

const SYNTHETIC_OWNER_FACADES: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
    module: "crate",
    child: "handlers",
    exports: &["register_synthetic_handlers_like_cpp"],
}];
const SYNTHETIC_OWNER: DirectRegistrarContract = DirectRegistrarContract {
    owner: "SyntheticFixtureOwner",
    package: "synthetic-fixture-owner",
    module: "crate::handlers",
    registrar: "register_synthetic_handlers_like_cpp",
    host_trait: "SyntheticFixtureHandlerHostLikeCpp",
    production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
    facades: SYNTHETIC_OWNER_FACADES,
};

fn mount(
    package: &str,
    logical_module_path: &str,
    source_path: &str,
    source: &str,
) -> WorkspaceSourceMount {
    WorkspaceSourceMount {
        package: package.to_owned(),
        source_path: PathBuf::from(source_path),
        contexts: BTreeSet::from([SourceMountContext {
            logical_module_path: logical_module_path.to_owned(),
            cfg: Vec::new(),
            production_possible: true,
            test_possible: true,
        }]),
        source: source.to_owned(),
    }
}

/// Index of the crate-level ordered authority mount inside `actual_mounts()`.
///
/// The authority moved out of the session tree, so the tests locate it by its
/// real source path instead of a fixed position.
fn authority_index(mounts: &[WorkspaceSourceMount]) -> usize {
    mounts
        .iter()
        .position(|mount| {
            mount.package == "wow-world"
                && mount
                    .source_path
                    .ends_with("crates/wow-world/src/handler_composition.rs")
        })
        .expect("crate-level ordered authority mount exists")
}

fn actual_mounts() -> Vec<WorkspaceSourceMount> {
    vec![
        mount(
            "world-server",
            "crate::handler_registry",
            "crates/world-server/src/handler_registry.rs",
            include_str!("../../../../../crates/world-server/src/handler_registry.rs"),
        ),
        mount(
            "wow-world",
            "crate::session::registry",
            "crates/wow-world/src/session/registry.rs",
            include_str!("../../../../../crates/wow-world/src/session/registry.rs"),
        ),
        mount(
            "wow-world-inventory",
            "crate",
            "crates/wow-world-inventory/src/lib.rs",
            include_str!("../../../../../crates/wow-world-inventory/src/lib.rs"),
        ),
        mount(
            "wow-world-inventory",
            "crate::handlers",
            "crates/wow-world-inventory/src/handlers/mod.rs",
            include_str!("../../../../../crates/wow-world-inventory/src/handlers/mod.rs"),
        ),
        mount(
            "wow-world-inventory",
            "crate::handlers::equipment_sets",
            "crates/wow-world-inventory/src/handlers/equipment_sets.rs",
            include_str!(
                "../../../../../crates/wow-world-inventory/src/handlers/equipment_sets.rs"
            ),
        ),
        mount(
            "wow-world-application",
            "crate",
            "crates/wow-world-application/src/lib.rs",
            include_str!("../../../../../crates/wow-world-application/src/lib.rs"),
        ),
        mount(
            "wow-world-instances",
            "crate::handlers",
            "crates/wow-world-instances/src/handlers/mod.rs",
            include_str!("../../../../../crates/wow-world-instances/src/handlers/mod.rs"),
        ),
        mount(
            "wow-world-instances",
            "crate::handlers::registration",
            "crates/wow-world-instances/src/handlers/registration.rs",
            include_str!("../../../../../crates/wow-world-instances/src/handlers/registration.rs"),
        ),
        mount(
            "wow-world-instances",
            "crate",
            "crates/wow-world-instances/src/lib.rs",
            include_str!("../../../../../crates/wow-world-instances/src/lib.rs"),
        ),
        mount(
            "wow-world-entities",
            "crate",
            "crates/wow-world-entities/src/lib.rs",
            include_str!("../../../../../crates/wow-world-entities/src/lib.rs"),
        ),
        mount(
            EQUIPMENT_SET_USE_REGISTRAR.package,
            EQUIPMENT_SET_USE_REGISTRAR.module,
            "crates/wow-world-inventory/src/equipment_set_use_handlers.rs",
            include_str!(
                "../../../../../crates/wow-world-inventory/src/equipment_set_use_handlers.rs"
            ),
        ),
        mount(
            BANK_REGISTRAR.package,
            BANK_REGISTRAR.module,
            "crates/wow-world-inventory/src/bank_handlers.rs",
            include_str!("../../../../../crates/wow-world-inventory/src/bank_handlers.rs"),
        ),
        mount(
            REPUTATION_REGISTRAR.package,
            REPUTATION_REGISTRAR.module,
            "crates/wow-world-social/src/reputation.rs",
            include_str!("../../../../../crates/wow-world-social/src/reputation.rs"),
        ),
        mount(
            CLIENT_STATE_REGISTRAR.package,
            CLIENT_STATE_REGISTRAR.module,
            "crates/wow-world-lifecycle/src/client_state.rs",
            include_str!("../../../../../crates/wow-world-lifecycle/src/client_state.rs"),
        ),
        mount(
            CALENDAR_REGISTRAR.package,
            CALENDAR_REGISTRAR.module,
            "crates/wow-world-social/src/calendar_handlers.rs",
            include_str!("../../../../../crates/wow-world-social/src/calendar_handlers.rs"),
        ),
        mount(
            CHAT_REGISTRAR.package,
            CHAT_REGISTRAR.module,
            "crates/wow-world-social/src/chat_handlers.rs",
            include_str!("../../../../../crates/wow-world-social/src/chat_handlers.rs"),
        ),
        mount(
            CHARACTER_QUERY_REGISTRAR.package,
            CHARACTER_QUERY_REGISTRAR.module,
            "crates/wow-world-character/src/character_query_handlers.rs",
            include_str!(
                "../../../../../crates/wow-world-character/src/character_query_handlers.rs"
            ),
        ),
        mount(
            TRADE_REGISTRAR.package,
            TRADE_REGISTRAR.module,
            "crates/wow-world-social/src/trade_handlers.rs",
            include_str!("../../../../../crates/wow-world-social/src/trade_handlers.rs"),
        ),
        mount(
            SPELL_REGISTRAR.package,
            SPELL_REGISTRAR.module,
            "crates/wow-world-application/src/spell_handlers.rs",
            include_str!("../../../../../crates/wow-world-application/src/spell_handlers.rs"),
        ),
        mount(
            CHARACTER_REGISTRAR.package,
            CHARACTER_REGISTRAR.module,
            "crates/wow-world-character/src/character_handlers.rs",
            include_str!("../../../../../crates/wow-world-character/src/character_handlers.rs"),
        ),
        mount(
            GUILD_BANK_REGISTRAR.package,
            GUILD_BANK_REGISTRAR.module,
            "crates/wow-world-social/src/guild_bank_handlers.rs",
            include_str!("../../../../../crates/wow-world-social/src/guild_bank_handlers.rs"),
        ),
        mount(
            LOOT_REGISTRAR.package,
            LOOT_REGISTRAR.module,
            "crates/wow-world-loot-ops/src/loot_handlers.rs",
            include_str!("../../../../../crates/wow-world-loot-ops/src/loot_handlers.rs"),
        ),
        mount(
            BATTLE_PET_REGISTRAR.package,
            BATTLE_PET_REGISTRAR.module,
            "crates/wow-world-inventory/src/battle_pet_handlers.rs",
            include_str!("../../../../../crates/wow-world-inventory/src/battle_pet_handlers.rs"),
        ),
        mount(
            MOVEMENT_REGISTRAR.package,
            MOVEMENT_REGISTRAR.module,
            "crates/wow-world-entities/src/movement_handlers.rs",
            include_str!("../../../../../crates/wow-world-entities/src/movement_handlers.rs"),
        ),
        mount(
            MOVEMENT_TAIL_REGISTRAR.package,
            MOVEMENT_TAIL_REGISTRAR.module,
            "crates/wow-world-entities/src/movement_handlers/tail_registrations.rs",
            include_str!(
                "../../../../../crates/wow-world-entities/src/movement_handlers/tail_registrations.rs"
            ),
        ),
        mount(
            TRAINER_REGISTRAR.package,
            TRAINER_REGISTRAR.module,
            "crates/wow-world-application/src/trainer_handlers.rs",
            include_str!("../../../../../crates/wow-world-application/src/trainer_handlers.rs"),
        ),
        mount(
            CHARACTER_ACCOUNT_REGISTRAR.package,
            CHARACTER_ACCOUNT_REGISTRAR.module,
            "crates/wow-world-application/src/character_account_handlers.rs",
            include_str!(
                "../../../../../crates/wow-world-application/src/character_account_handlers.rs"
            ),
        ),
        mount(
            QUEST_REGISTRAR.package,
            QUEST_REGISTRAR.module,
            "crates/wow-world-quest/src/quest_handlers.rs",
            include_str!("../../../../../crates/wow-world-quest/src/quest_handlers.rs"),
        ),
        mount(
            VOID_STORAGE_REGISTRAR.package,
            VOID_STORAGE_REGISTRAR.module,
            "crates/wow-world-inventory/src/void_storage_handlers.rs",
            include_str!("../../../../../crates/wow-world-inventory/src/void_storage_handlers.rs"),
        ),
        mount(
            TALENT_REGISTRAR.package,
            TALENT_REGISTRAR.module,
            "crates/wow-world-application/src/talent_handlers.rs",
            include_str!("../../../../../crates/wow-world-application/src/talent_handlers.rs"),
        ),
        mount(
            CORPSE_REGISTRAR.package,
            CORPSE_REGISTRAR.module,
            "crates/wow-world-entities/src/corpse_registrations.rs",
            include_str!("../../../../../crates/wow-world-entities/src/corpse_registrations.rs"),
        ),
        mount(
            NPC_REGISTRAR.package,
            NPC_REGISTRAR.module,
            "crates/wow-world-interaction/src/npc_handlers.rs",
            include_str!("../../../../../crates/wow-world-interaction/src/npc_handlers.rs"),
        ),
        mount(
            VEHICLE_REGISTRAR.package,
            VEHICLE_REGISTRAR.module,
            "crates/wow-world-entities/src/vehicle_handlers.rs",
            include_str!("../../../../../crates/wow-world-entities/src/vehicle_handlers.rs"),
        ),
        mount(
            GAMEOBJECT_REGISTRAR.package,
            GAMEOBJECT_REGISTRAR.module,
            "crates/wow-world-entities/src/gameobject_handlers.rs",
            include_str!("../../../../../crates/wow-world-entities/src/gameobject_handlers.rs"),
        ),
        mount(
            DUNGEON_FINDING_REGISTRAR.package,
            DUNGEON_FINDING_REGISTRAR.module,
            "crates/wow-world-instances/src/dungeon_finding_handlers.rs",
            include_str!(
                "../../../../../crates/wow-world-instances/src/dungeon_finding_handlers.rs"
            ),
        ),
        mount(
            BATTLEGROUND_REGISTRAR.package,
            BATTLEGROUND_REGISTRAR.module,
            "crates/wow-world-instances/src/battleground_handlers.rs",
            include_str!("../../../../../crates/wow-world-instances/src/battleground_handlers.rs"),
        ),
        mount(
            TRAVEL_REGISTRAR.package,
            TRAVEL_REGISTRAR.module,
            "crates/wow-world-entities/src/travel_handlers.rs",
            include_str!("../../../../../crates/wow-world-entities/src/travel_handlers.rs"),
        ),
        mount(
            COLLECTIONS_REGISTRAR.package,
            COLLECTIONS_REGISTRAR.module,
            "crates/wow-world-inventory/src/collections_handlers.rs",
            include_str!("../../../../../crates/wow-world-inventory/src/collections_handlers.rs"),
        ),
        mount(
            PLAYER_REGISTRAR.package,
            PLAYER_REGISTRAR.module,
            "crates/wow-world-application/src/player_handlers.rs",
            include_str!("../../../../../crates/wow-world-application/src/player_handlers.rs"),
        ),
        mount(
            COMBAT_REGISTRAR.package,
            COMBAT_REGISTRAR.module,
            "crates/wow-world-entities/src/combat_handlers.rs",
            include_str!("../../../../../crates/wow-world-entities/src/combat_handlers.rs"),
        ),
        mount(
            QUEST_QUERY_REGISTRAR.package,
            QUEST_QUERY_REGISTRAR.module,
            "crates/wow-world-quest/src/quest_query_handlers.rs",
            include_str!("../../../../../crates/wow-world-quest/src/quest_query_handlers.rs"),
        ),
        mount(
            GUILD_REGISTRAR.package,
            GUILD_REGISTRAR.module,
            "crates/wow-world-social/src/guild_handlers.rs",
            include_str!("../../../../../crates/wow-world-social/src/guild_handlers.rs"),
        ),
        mount(
            APPLICATION_GROUP_REGISTRAR.package,
            APPLICATION_GROUP_REGISTRAR.module,
            "crates/wow-world-instances/src/group_handlers.rs",
            include_str!("../../../../../crates/wow-world-instances/src/group_handlers.rs"),
        ),
        mount(
            SOCIAL_GROUP_REGISTRAR.package,
            SOCIAL_GROUP_REGISTRAR.module,
            "crates/wow-world-social/src/group_handlers.rs",
            include_str!("../../../../../crates/wow-world-social/src/group_handlers.rs"),
        ),
        mount(
            DATA_SERVICE_REGISTRAR.package,
            DATA_SERVICE_REGISTRAR.module,
            "crates/wow-world-lifecycle/src/data_service_handlers.rs",
            include_str!("../../../../../crates/wow-world-lifecycle/src/data_service_handlers.rs"),
        ),
        mount(
            BATTLENET_REGISTRAR.package,
            BATTLENET_REGISTRAR.module,
            "crates/wow-world-lifecycle/src/battlenet_handlers.rs",
            include_str!("../../../../../crates/wow-world-lifecycle/src/battlenet_handlers.rs"),
        ),
        mount(
            ARENA_TEAM_REGISTRAR.package,
            ARENA_TEAM_REGISTRAR.module,
            "crates/wow-world-social/src/arena_team_handlers.rs",
            include_str!("../../../../../crates/wow-world-social/src/arena_team_handlers.rs"),
        ),
        mount(
            SOCIAL_CONTACTS_REGISTRAR.package,
            SOCIAL_CONTACTS_REGISTRAR.module,
            "crates/wow-world-social/src/social_contacts_handlers.rs",
            include_str!("../../../../../crates/wow-world-social/src/social_contacts_handlers.rs"),
        ),
        mount(
            SOCIAL_INSPECT_REGISTRAR.package,
            "crate",
            "crates/wow-world-social/src/lib.rs",
            include_str!("../../../../../crates/wow-world-social/src/lib.rs"),
        ),
        mount(
            SOCIAL_INSPECT_REGISTRAR.package,
            SOCIAL_INSPECT_REGISTRAR.module,
            "crates/wow-world-social/src/handlers.rs",
            include_str!("../../../../../crates/wow-world-social/src/handlers.rs"),
        ),
        mount(
            ACCOUNT_DATA_REGISTRAR.package,
            "crate",
            "crates/wow-world-lifecycle/src/lib.rs",
            include_str!("../../../../../crates/wow-world-lifecycle/src/lib.rs"),
        ),
        mount(
            ACCOUNT_DATA_REGISTRAR.package,
            ACCOUNT_DATA_REGISTRAR.module,
            "crates/wow-world-lifecycle/src/handlers.rs",
            include_str!("../../../../../crates/wow-world-lifecycle/src/handlers.rs"),
        ),
        mount(
            SUPPORT_REGISTRAR.package,
            SUPPORT_REGISTRAR.module,
            "crates/wow-world-lifecycle/src/support.rs",
            include_str!("../../../../../crates/wow-world-lifecycle/src/support.rs"),
        ),
        mount(
            NPC_REGISTRAR.package,
            "crate",
            "crates/wow-world-interaction/src/lib.rs",
            include_str!("../../../../../crates/wow-world-interaction/src/lib.rs"),
        ),
        mount(
            CHARACTER_REGISTRAR.package,
            "crate",
            "crates/wow-world-character/src/lib.rs",
            include_str!("../../../../../crates/wow-world-character/src/lib.rs"),
        ),
        mount(
            QUEST_REGISTRAR.package,
            "crate",
            "crates/wow-world-quest/src/lib.rs",
            include_str!("../../../../../crates/wow-world-quest/src/lib.rs"),
        ),
        mount(
            LOOT_REGISTRAR.package,
            "crate",
            "crates/wow-world-loot-ops/src/lib.rs",
            include_str!("../../../../../crates/wow-world-loot-ops/src/lib.rs"),
        ),
        mount(
            "wow-world",
            "crate::handler_composition",
            "crates/wow-world/src/handler_composition.rs",
            include_str!("../../../../../crates/wow-world/src/handler_composition.rs"),
        ),
    ]
}

fn synthetic_registrar_source(contract: DirectRegistrarContract, opcode: &str) -> String {
    r#"
use wow_handler::{DuplicateHandlerRegistrationLikeCpp, PacketHandlerEntry, RegistryBuilder};

pub fn $REGISTRAR<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: $HOST<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::$OPCODE,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "synthetic_handler",
        handler: synthetic_handler,
    })?;
    Ok(())
}
"#
    .replace("$REGISTRAR", contract.registrar)
    .replace("$HOST", contract.host_trait)
    .replace("$OPCODE", opcode)
}

/// The synthetic single ordered authority.
///
/// Only this crate-level `crate::handler_composition` mount calls the finite
/// direct registrars, exactly like the real tree.
fn synthetic_world_authority_source() -> String {
    r#"
/// Synthetic ordered authority for the finite two-owner test.
pub fn compose_packet_handlers_like_cpp() -> Result<
    Arc<WorldPacketHandlerRegistry>,
    DuplicateHandlerRegistrationLikeCpp,
> {
    let mut builder = WorldPacketHandlerRegistryBuilder::new();
    wow_world_inventory::register_inventory_handlers_like_cpp::<WorldSession, SessionHandlerCatalogsLikeCpp>(&mut builder)?;
    synthetic_fixture_owner::register_synthetic_handlers_like_cpp::<WorldSession, SessionHandlerCatalogsLikeCpp>(&mut builder)?;
    Ok(Arc::new(builder.build()))
}
"#
    .to_owned()
}

/// The synthetic session registry mount keeps only the delegating fixture
/// dispatch table, exactly like the real tree.
const SYNTHETIC_WORLD_SESSION_REGISTRY_SOURCE: &str = r#"
/// Synthetic fixture dispatch table delegating to the ordered authority.
#[must_use]
#[cfg(any(test, feature = "test-fixtures"))]
pub fn build_dispatch_table() -> Arc<WorldPacketHandlerRegistry> {
    crate::handler_composition::compose_packet_handlers_like_cpp()
        .expect("invalid duplicate packet handler composition")
}
"#;

/// The synthetic publish-only `world-server` consumer (delegating body form).
const SYNTHETIC_WORLD_SERVER_SOURCE: &str = r#"
/// Publish the single ordered composition owned by wow-world.
pub fn compose_packet_handlers_like_cpp() -> Result<
    Arc<WorldPacketHandlerRegistry>,
    DuplicateHandlerRegistrationLikeCpp,
> {
    wow_world::handler_composition::compose_packet_handlers_like_cpp()
}
"#;

fn synthetic_two_owner_mounts() -> Vec<WorkspaceSourceMount> {
    let inventory_root = r#"
pub use handlers::{
    AuctionHandlerCxLikeCpp,
    ItemTextQueryHandlerCxLikeCpp,
    EquipmentSetsHandlerCxLikeCpp,
    InventoryHandlerHostLikeCpp,
    EquipmentSetsSaveCxLikeCpp,
    register_inventory_handlers_like_cpp,
};
"#;
    let inventory_handlers = r#"
pub use equipment_sets::{
    ItemTextQueryHandlerCxLikeCpp,
    EquipmentSetsHandlerCxLikeCpp,
    InventoryHandlerHostLikeCpp,
    register_inventory_handlers_like_cpp,
};
"#;
    let synthetic_root = "pub use handlers::register_synthetic_handlers_like_cpp;";

    vec![
        mount(
            "world-server",
            "crate::handler_registry",
            "synthetic/world-server/handler_registry.rs",
            SYNTHETIC_WORLD_SERVER_SOURCE,
        ),
        mount(
            "wow-world",
            "crate::handler_composition",
            "synthetic/wow-world/handler_composition.rs",
            &synthetic_world_authority_source(),
        ),
        mount(
            "wow-world",
            "crate::session::registry",
            "synthetic/wow-world/session/registry.rs",
            SYNTHETIC_WORLD_SESSION_REGISTRY_SOURCE,
        ),
        mount(
            INVENTORY_REGISTRAR.package,
            "crate",
            "synthetic/inventory/lib.rs",
            inventory_root,
        ),
        mount(
            INVENTORY_REGISTRAR.package,
            "crate::handlers",
            "synthetic/inventory/handlers/mod.rs",
            inventory_handlers,
        ),
        mount(
            INVENTORY_REGISTRAR.package,
            INVENTORY_REGISTRAR.module,
            "synthetic/inventory/handlers/equipment_sets.rs",
            &synthetic_registrar_source(INVENTORY_REGISTRAR, "InventoryOnly"),
        ),
        mount(
            SYNTHETIC_OWNER.package,
            "crate",
            "synthetic/fixture-owner/lib.rs",
            synthetic_root,
        ),
        mount(
            SYNTHETIC_OWNER.package,
            SYNTHETIC_OWNER.module,
            "synthetic/fixture-owner/handlers.rs",
            &synthetic_registrar_source(SYNTHETIC_OWNER, "FixtureOnly"),
        ),
    ]
}

/// Apply a fixture mutation, failing loudly when the exact source no longer matches.
fn mutate_fixture(source: &str, from: &str, to: &str) -> String {
    let mutated = source.replace(from, to);
    assert_ne!(mutated, source, "fixture mutation did not match: {from:?}");
    mutated
}

fn assert_rejected(mounts: &[WorkspaceSourceMount], case: &str) {
    assert!(
        validate_composition_mounts(mounts).is_err(),
        "composition grammar accepted {case}"
    );
}

#[test]
fn composition_guard_accepts_a_finite_two_owner_synthetic_fixture() {
    validate_composition_mounts_with_contracts(
        &synthetic_two_owner_mounts(),
        &[INVENTORY_REGISTRAR, SYNTHETIC_OWNER],
    )
    .expect("the synthetic two-owner fixture is independent of actual composer sources");
}

#[test]
fn composition_guard_rejects_a_world_server_source_that_relists_registrars() {
    let mut relisted = synthetic_two_owner_mounts();
    relisted[0].source = synthetic_world_authority_source();
    let error = validate_composition_mounts_with_contracts(
        &relisted,
        &[INVENTORY_REGISTRAR, SYNTHETIC_OWNER],
    )
    .expect_err("world-server must not hold a second ordered registrar list");
    assert!(
        error.contains("must not call any direct registrar"),
        "{error}"
    );
}

#[test]
fn composition_guard_accepts_actual_production_fixture_and_both_exact_facades() {
    validate_composition_mounts(&actual_mounts()).expect(
        "actual ordered authority, fixture dispatch delegation, and all owner facades match",
    );
}

#[test]
fn composition_guard_requires_bank_once_in_the_authority_with_exact_facade() {
    let actual = actual_mounts();
    let authority = authority_index(&actual);
    for index in [authority, 2] {
        let mut missing = actual.clone();
        missing[index].source = mutate_fixture(
            &missing[index].source,
            "register_bank_handlers_like_cpp",
            "unowned_bank_registration",
        );
        assert_rejected(&missing, "missing Bank composition or facade");
    }
    let mut aliased = actual.clone();
    aliased[authority].source = mutate_fixture(
        &aliased[authority].source,
        "wow_world_inventory::register_bank_handlers_like_cpp",
        "other_inventory::register_bank_handlers_like_cpp",
    );
    assert_rejected(&aliased, "aliased Bank provider");
    let mut duplicate = actual;
    duplicate[authority].source = mutate_fixture(
        &duplicate[authority].source,
        "    Ok(Arc::new(builder.build()))",
        "    wow_world_inventory::register_bank_handlers_like_cpp::<WorldSession, SessionHandlerCatalogsLikeCpp>(&mut builder)?;\n    Ok(Arc::new(builder.build()))",
    );
    assert_rejected(&duplicate, "duplicate Bank registrar call");
}

#[test]
fn composition_guard_requires_the_migrated_trainer_and_tail_calls_and_facades() {
    for registrar in [
        "wow_world_application::register_trainer_handlers_like_cpp",
        "wow_world_entities::register_movement_tail_handlers_like_cpp",
        "wow_world_application::register_character_account_handlers_like_cpp",
        "wow_world_quest::register_quest_handlers_like_cpp",
        "wow_world_inventory::register_void_storage_handlers_like_cpp",
        "wow_world_application::register_talent_handlers_like_cpp",
        "wow_world_entities::register_corpse_handlers_like_cpp",
    ] {
        let mut missing = actual_mounts();
        let authority = authority_index(&missing);
        missing[authority].source = mutate_fixture(
            &missing[authority].source,
            registrar,
            "wow_world_application::unowned_migrated_tail_registration",
        );
        assert_rejected(&missing, "omitted migrated trainer/tail composition call");
    }

    // The character/account family (#1263 F5 remaining families) must also keep
    // its exact root facade.
    let mut inexact_character_account_facade = actual_mounts();
    inexact_character_account_facade[5].source = mutate_fixture(
        &inexact_character_account_facade[5].source,
        "pub use character_account_handlers::{\n    CharacterAccountHandlerHostLikeCpp, register_character_account_handlers_like_cpp,\n};",
        "pub use character_account_handlers::{CharacterAccountHandlerHostLikeCpp};",
    );
    assert_rejected(
        &inexact_character_account_facade,
        "inexact character/account root facade",
    );

    // The quest-giver family (#1263 F5 remaining families) must also keep its
    // exact root facade.
    let mut inexact_quest_facade = actual_mounts();
    let quest_root = inexact_quest_facade
        .iter()
        .position(|mount| {
            mount.package == QUEST_REGISTRAR.package
                && mount
                    .source_path
                    .ends_with("crates/wow-world-quest/src/lib.rs")
        })
        .expect("Quest root source mount exists");
    inexact_quest_facade[quest_root].source = mutate_fixture(
        &inexact_quest_facade[quest_root].source,
        "pub use quest_handlers::{QuestHandlerHostLikeCpp, register_quest_handlers_like_cpp};",
        "pub use quest_handlers::{QuestHandlerHostLikeCpp};",
    );
    assert_rejected(&inexact_quest_facade, "inexact quest root facade");

    // The three deferred families (#1263 F5 deferred families) must also keep
    // their exact root facades: index 2 is the Inventory crate root, index 5
    // the Application crate root and index 9 the Entities crate root.
    for (index, exact, inexact, label) in [
        (
            2,
            "pub use void_storage_handlers::{\n    VoidStorageHandlerHostLikeCpp, register_void_storage_handlers_like_cpp,\n};",
            "pub use void_storage_handlers::{VoidStorageHandlerHostLikeCpp};",
            "inexact void-storage root facade",
        ),
        (
            5,
            "pub use talent_handlers::{TalentHandlerHostLikeCpp, register_talent_handlers_like_cpp};",
            "pub use talent_handlers::{TalentHandlerHostLikeCpp};",
            "inexact talent root facade",
        ),
        (
            9,
            "pub use corpse_registrations::{CorpseHandlerHostLikeCpp, register_corpse_handlers_like_cpp};",
            "pub use corpse_registrations::{CorpseHandlerHostLikeCpp};",
            "inexact corpse root facade",
        ),
    ] {
        let mut inexact_facade = actual_mounts();
        inexact_facade[index].source =
            mutate_fixture(&inexact_facade[index].source, exact, inexact);
        assert_rejected(&inexact_facade, label);
    }

    // Index 9 is the Entities crate root holding the movement tail facade.
    let mut aliased_tail_facade = actual_mounts();
    aliased_tail_facade[9].source = mutate_fixture(
        &aliased_tail_facade[9].source,
        "pub use movement_handlers::register_movement_tail_handlers_like_cpp;",
        "pub use movement_handlers::register_movement_tail_handlers_like_cpp as register_tail;",
    );
    assert_rejected(&aliased_tail_facade, "aliased movement tail root facade");

    let mut inexact_trainer_facade = actual_mounts();
    inexact_trainer_facade[5].source = mutate_fixture(
        &inexact_trainer_facade[5].source,
        "pub use trainer_handlers::{TrainerHandlerHostLikeCpp, register_trainer_handlers_like_cpp};",
        "pub use trainer_handlers::{TrainerHandlerHostLikeCpp};",
    );
    assert_rejected(&inexact_trainer_facade, "inexact trainer root facade");

    let mut missing_tail_facade = actual_mounts();
    missing_tail_facade[9].source = mutate_fixture(
        &missing_tail_facade[9].source,
        "pub use movement_handlers::register_movement_tail_handlers_like_cpp;\n",
        "",
    );
    assert_rejected(&missing_tail_facade, "missing movement tail root facade");
}

mod rejections;
