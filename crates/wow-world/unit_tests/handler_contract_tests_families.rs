// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

/// The character/account registration family (#1263 F5 remaining families) left
/// the legacy inventory: 23 entries in the four files that lived under
/// `handlers/character/account/registrations/`, all from its own area registrar.
#[test]
fn character_account_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "character/account",
        |builder| {
            wow_world_application::register_character_account_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("character/account registrar registers");
        },
        &[
            contract_row(
                0x34A1,
                "ListInventory",
                "handle_list_inventory",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(0x34A3, "BuyItem", "handle_buy_item", "LoggedIn", "Inplace"),
            contract_row(
                0x34A4,
                "BuyBackItem",
                "handle_buy_back_item",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x34A2,
                "SellItem",
                "handle_sell_item",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3530,
                "ItemPurchaseRefund",
                "handle_item_purchase_refund",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x34B3,
                "BankerActivate",
                "handle_banker_activate",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3997,
                "AutobankItem",
                "handle_autobank_item",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3996,
                "AutostoreBankItem",
                "handle_autostore_bank_item",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x34B4,
                "BuyBankSlot",
                "handle_buy_bank_slot",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x34B2,
                "BinderActivate",
                "handle_binder_activate",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3506,
                "HearthAndResurrect",
                "handle_hearth_and_resurrect",
                "LoggedIn",
                "ThreadUnsafe",
            ),
            contract_row(
                0x34EC,
                "RepairItem",
                "handle_repair_item",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x349D,
                "QuestGiverStatusMultipleQuery",
                "handle_quest_giver_status_multiple_query",
                "LoggedIn",
                "ThreadUnsafe",
            ),
            contract_row(
                0x356B,
                "QuestGiverStatusTrackedQuery",
                "handle_quest_giver_status_tracked_query",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x399B,
                "SwapInvItem",
                "handle_swap_inv_item",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3998,
                "AutoEquipItem",
                "handle_auto_equip_item",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x399D,
                "AutoEquipItemSlot",
                "handle_auto_equip_item_slot",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x399A,
                "SwapItem",
                "handle_swap_item",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3999,
                "AutoStoreBagItem",
                "handle_auto_store_bag_item",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3293,
                "DestroyItem",
                "handle_destroy_item",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3492,
                "TalkToGossip",
                "handle_gossip_hello",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3494,
                "GossipSelectOption",
                "handle_gossip_select_option",
                "LoggedIn",
                "ThreadUnsafe",
            ),
            contract_row(
                0x34D6,
                "LogoutRequest",
                "handle_logout_request",
                "LoggedIn",
                "ThreadUnsafe",
            ),
        ],
    );
}

/// Negative control (#1263 F5 remaining families): re-registering the migrated
/// character/account family on the same builder is rejected and never replaces
/// the first entry.
#[test]
fn duplicated_migrated_character_account_registration_is_rejected_without_replacement() {
    let mut builder = crate::session::registry::WorldPacketHandlerRegistryBuilder::new();
    wow_world_application::register_character_account_handlers_like_cpp::<
        crate::session::WorldSession,
        crate::session::SessionHandlerCatalogsLikeCpp,
    >(&mut builder)
    .expect("the first character/account registration succeeds");
    let error = wow_world_application::register_character_account_handlers_like_cpp::<
        crate::session::WorldSession,
        crate::session::SessionHandlerCatalogsLikeCpp,
    >(&mut builder)
    .expect_err("a second character/account registration must be rejected");
    assert_eq!(error.opcode, wow_constants::ClientOpcodes::ListInventory);
    assert_eq!(error.previous_handler_name, "handle_list_inventory");
    assert_eq!(error.new_handler_name, "handle_list_inventory");
    let registry = builder.build();
    assert_eq!(
        registry
            .iter()
            .filter(|entry| entry.opcode == wow_constants::ClientOpcodes::ListInventory)
            .count(),
        1,
        "the rejected duplicate must not replace the original entry"
    );
}

/// The quest-giver interaction registration family (#1263 F5 remaining
/// families) left the legacy inventory: the eleven entries that lived in
/// `handlers/quest/handlers.rs`, all from its own area registrar.
#[test]
fn quest_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "quest",
        |builder| {
            wow_world_quest::register_quest_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("quest registrar registers");
        },
        &[
            contract_row(
                0x32D9,
                "AdventureMapStartQuest",
                "handle_adventure_map_start_quest",
                "LoggedIn",
                "ThreadUnsafe",
            ),
            contract_row(
                0x349C,
                "QuestGiverStatusQuery",
                "handle_quest_giver_status_query",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3496,
                "QuestGiverHello",
                "handle_quest_giver_hello",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3497,
                "QuestGiverQueryQuest",
                "handle_quest_giver_query_quest",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3498,
                "QuestGiverAcceptQuest",
                "handle_quest_giver_accept_quest",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x36B2,
                "QuestPoiQuery",
                "handle_quest_poi_query",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x349B,
                "QuestGiverRequestReward",
                "handle_quest_giver_request_reward",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3499,
                "QuestGiverCompleteQuest",
                "handle_quest_giver_complete_quest",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x349A,
                "QuestGiverChooseReward",
                "handle_quest_giver_choose_reward",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x349E,
                "QuestConfirmAccept",
                "handle_quest_confirm_accept",
                "LoggedIn",
                "ThreadUnsafe",
            ),
            contract_row(
                0x349F,
                "PushQuestToParty",
                "handle_push_quest_to_party",
                "LoggedIn",
                "ThreadUnsafe",
            ),
        ],
    );
}

/// The spell cast/open registration family (#1263 F5 remaining families) left
/// the legacy inventory: the four non-cancellation `SpellHandler.cpp` entries
/// that lived in `handlers/spell.rs`, all from the already-owned spell area
/// registrar.
#[test]
fn spell_cast_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "spell cast/open",
        |builder| {
            wow_world_application::register_spell_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("spell registrar registers");
        },
        &[
            contract_row(
                0x329C,
                "CastSpell",
                "handle_cast_spell",
                "LoggedIn",
                "ThreadSafe",
            ),
            contract_row(
                0x32C6,
                "OpenItem",
                "handle_open_item",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x3531,
                "SelfRes",
                "handle_self_res",
                "LoggedIn",
                "ThreadUnsafe",
            ),
            contract_row(
                0x3495,
                "SpellClick",
                "handle_spell_click",
                "LoggedIn",
                "Inplace",
            ),
        ],
    );
}

/// The travel/transfer registration family (#1263 F5 remaining families) left
/// the legacy inventory: the three entries that lived in
/// `handlers/travel/travel.rs`, all from the already-owned travel area
/// registrar.
#[test]
fn travel_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "travel",
        |builder| {
            wow_world_entities::register_travel_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("travel registrar registers");
        },
        &[
            contract_row(
                0x34AB,
                "ActivateTaxi",
                "handle_activate_taxi",
                "LoggedIn",
                "ThreadSafe",
            ),
            contract_row(
                0x31D6,
                "AreaTrigger",
                "handle_area_trigger",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x35FA,
                "WorldPortResponse",
                "handle_world_port_response",
                "Transfer",
                "ThreadUnsafe",
            ),
        ],
    );
}

/// Negative control (#1263 F5 remaining families): re-registering the migrated
/// quest family on the same builder is rejected and never replaces the first
/// entry.
#[test]
fn duplicated_migrated_quest_registration_is_rejected_without_replacement() {
    let mut builder = crate::session::registry::WorldPacketHandlerRegistryBuilder::new();
    wow_world_quest::register_quest_handlers_like_cpp::<
        crate::session::WorldSession,
        crate::session::SessionHandlerCatalogsLikeCpp,
    >(&mut builder)
    .expect("the first quest registration succeeds");
    let error = wow_world_quest::register_quest_handlers_like_cpp::<
        crate::session::WorldSession,
        crate::session::SessionHandlerCatalogsLikeCpp,
    >(&mut builder)
    .expect_err("a second quest registration must be rejected");
    assert_eq!(
        error.opcode,
        wow_constants::ClientOpcodes::AdventureMapStartQuest
    );
    assert_eq!(
        error.previous_handler_name,
        "handle_adventure_map_start_quest"
    );
    assert_eq!(error.new_handler_name, "handle_adventure_map_start_quest");
    let registry = builder.build();
    assert_eq!(
        registry
            .iter()
            .filter(|entry| entry.opcode == wow_constants::ClientOpcodes::AdventureMapStartQuest)
            .count(),
        1,
        "the rejected duplicate must not replace the original entry"
    );
}

/// Negative control (#1263 F5 remaining families): re-registering the extended
/// spell family on the same builder is rejected and never replaces the first
/// entry.
#[test]
fn duplicated_migrated_spell_family_registration_is_rejected_without_replacement() {
    let mut builder = crate::session::registry::WorldPacketHandlerRegistryBuilder::new();
    wow_world_application::register_spell_handlers_like_cpp::<
        crate::session::WorldSession,
        crate::session::SessionHandlerCatalogsLikeCpp,
    >(&mut builder)
    .expect("the first spell registration succeeds");
    let error = wow_world_application::register_spell_handlers_like_cpp::<
        crate::session::WorldSession,
        crate::session::SessionHandlerCatalogsLikeCpp,
    >(&mut builder)
    .expect_err("a second spell registration must be rejected");
    assert_eq!(error.opcode, wow_constants::ClientOpcodes::CancelCast);
    assert_eq!(error.previous_handler_name, "handle_cancel_cast");
    assert_eq!(error.new_handler_name, "handle_cancel_cast");
    let registry = builder.build();
    assert_eq!(
        registry
            .iter()
            .filter(|entry| entry.opcode == wow_constants::ClientOpcodes::CastSpell)
            .count(),
        1,
        "the rejected duplicate must not replace the cast-spell entry"
    );
}

/// Negative control (#1263 F5 remaining families): re-registering the extended
/// travel family on the same builder is rejected and never replaces the first
/// entry.
#[test]
fn duplicated_migrated_travel_family_registration_is_rejected_without_replacement() {
    let mut builder = crate::session::registry::WorldPacketHandlerRegistryBuilder::new();
    wow_world_entities::register_travel_handlers_like_cpp::<
        crate::session::WorldSession,
        crate::session::SessionHandlerCatalogsLikeCpp,
    >(&mut builder)
    .expect("the first travel registration succeeds");
    let error = wow_world_entities::register_travel_handlers_like_cpp::<
        crate::session::WorldSession,
        crate::session::SessionHandlerCatalogsLikeCpp,
    >(&mut builder)
    .expect_err("a second travel registration must be rejected");
    assert_eq!(
        error.opcode,
        wow_constants::ClientOpcodes::SuspendTokenResponse
    );
    assert_eq!(error.previous_handler_name, "handle_suspend_token_response");
    assert_eq!(error.new_handler_name, "handle_suspend_token_response");
    let registry = builder.build();
    assert_eq!(
        registry
            .iter()
            .filter(|entry| entry.opcode == wow_constants::ClientOpcodes::ActivateTaxi)
            .count(),
        1,
        "the rejected duplicate must not replace the activate-taxi entry"
    );
}

/// `#1263 F5 remaining families`: the combat family (`CMSG_ATTACKSWING`,
/// `CombatHandler.cpp:28`) left the legacy inventory.
#[test]
fn combat_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "combat",
        |builder| {
            wow_world_entities::register_combat_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("combat registrar registers");
        },
        &[contract_row(
            0x3255,
            "AttackSwing",
            "handle_attack_swing",
            "LoggedIn",
            "Inplace",
        )],
    );
}

/// `#1263 F5 remaining families`: the client-state currency-flags entry
/// (`CMSG_SET_CURRENCY_FLAGS`, `Opcodes.cpp:888`) left the legacy inventory.
#[test]
fn client_state_currency_flags_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "client-state currency flags",
        |builder| {
            wow_world_lifecycle::register_client_state_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("client-state registrar registers");
        },
        &[contract_row(
            0x316C,
            "SetCurrencyFlags",
            "handle_set_currency_flags",
            "LoggedIn",
            "Inplace",
        )],
    );
}

/// `#1263 F5 remaining families`: the text-emote entry (`CMSG_SEND_TEXT_EMOTE`,
/// `ChatHandler.cpp:674`) left the legacy inventory.
#[test]
fn chat_text_emote_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "chat text emote",
        |builder| {
            wow_world_social::register_chat_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("chat registrar registers");
        },
        &[contract_row(
            0x3488,
            "SendTextEmote",
            "handle_text_emote",
            "LoggedIn",
            "Inplace",
        )],
    );
}

/// `#1263 F5 remaining families`: the gameobject-use entry (`CMSG_GAME_OBJ_USE`,
/// `SpellHandler.cpp:200`) left the legacy inventory.
#[test]
fn gameobject_use_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "gameobject use",
        |builder| {
            wow_world_entities::register_gameobject_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("gameobject registrar registers");
        },
        &[contract_row(
            0x34EE,
            "GameObjUse",
            "handle_game_obj_use",
            "LoggedIn",
            "Inplace",
        )],
    );
}

/// `#1263 F5 remaining families`: the LFG system-info entry
/// (`CMSG_DF_GET_SYSTEM_INFO`, `LFGHandler.cpp:107`) left the legacy inventory.
#[test]
fn dungeon_finding_system_info_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "dungeon-finding system info",
        |builder| {
            wow_world_instances::register_dungeon_finding_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("dungeon-finding registrar registers");
        },
        &[contract_row(
            0x3615,
            "DfGetSystemInfo",
            "handle_df_get_system_info",
            "LoggedIn",
            "ThreadSafe",
        )],
    );
}

/// `#1263 F5 remaining families`: the loot-money entry (`CMSG_LOOT_MONEY`,
/// `LootHandler.cpp:142`) left the legacy inventory.
#[test]
fn loot_money_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "loot money",
        |builder| {
            wow_world_loot_ops::register_loot_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("loot registrar registers");
        },
        &[contract_row(
            0x3210,
            "LootMoney",
            "handle_loot_money",
            "LoggedIn",
            "ThreadUnsafe",
        )],
    );
}

/// `#1263 F5 remaining families`: the companion-dismissal entry
/// (`CMSG_DISMISS_CRITTER`, `PetHandler.cpp:41`) left the legacy inventory.
#[test]
fn dismiss_critter_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "dismiss critter",
        |builder| {
            wow_world_inventory::register_battle_pet_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("battle-pet registrar registers");
        },
        &[contract_row(
            0x34F9,
            "DismissCritter",
            "handle_dismiss_critter",
            "LoggedIn",
            "ThreadUnsafe",
        )],
    );
}

/// `#1263 F5 remaining families`: the skirmish-join and wargame-accept entries
/// (`Opcodes.cpp:220` and `:144`) left the legacy inventory.
#[test]
fn pvp_skirmish_and_wargame_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "pvp skirmish/wargame",
        |builder| {
            wow_world_instances::register_battleground_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("battleground registrar registers");
        },
        &[
            contract_row(
                0x3522,
                "BattlemasterJoinSkirmish",
                "handle_battlemaster_join_skirmish",
                "LoggedIn",
                "ThreadUnsafe",
            ),
            contract_row(
                0x35E1,
                "AcceptWargameInvite",
                "handle_accept_wargame_invite",
                "LoggedIn",
                "ThreadUnsafe",
            ),
        ],
    );
}

/// `#1263 F5 remaining families`: the two toy entries (`CMSG_ADD_TOY`,
/// `ToyHandler.cpp:28`, and `CMSG_USE_TOY`, `ToyHandler.cpp:54`) left the legacy
/// inventory.
#[test]
fn toy_collection_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "toy collection",
        |builder| {
            wow_world_inventory::register_collections_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("collections registrar registers");
        },
        &[
            contract_row(
                0x3299,
                "AddToy",
                "handle_add_toy",
                "LoggedIn",
                "ThreadUnsafe",
            ),
            contract_row(0x329A, "UseToy", "handle_use_toy", "LoggedIn", "Inplace"),
        ],
    );
}

/// `#1263 F5 remaining families`: the four remaining `VehicleHandler.cpp`
/// entries (`:27`, `:73`, `:102`, `:124`) left the legacy inventory.
#[test]
fn vehicle_seat_family_is_migrated_off_the_legacy_inventory() {
    assert_migrated_family_like_cpp(
        "vehicle seat",
        |builder| {
            wow_world_entities::register_vehicle_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >(builder)
            .expect("vehicle registrar registers");
        },
        &[
            contract_row(
                0x3A33,
                "MoveDismissVehicle",
                "handle_move_dismiss_vehicle",
                "LoggedIn",
                "ThreadSafe",
            ),
            contract_row(
                0x3A34,
                "MoveChangeVehicleSeats",
                "handle_move_change_vehicle_seats",
                "LoggedIn",
                "ThreadSafe",
            ),
            contract_row(
                0x323A,
                "RequestVehicleSwitchSeat",
                "handle_request_vehicle_switch_seat",
                "LoggedIn",
                "Inplace",
            ),
            contract_row(
                0x323B,
                "RideVehicleInteract",
                "handle_ride_vehicle_interact",
                "LoggedIn",
                "ThreadUnsafe",
            ),
        ],
    );
}

/// Negative control (#1263 F5 remaining families): every registrar extended or
/// reused by this slice rejects a second registration of its own first entry and
/// never replaces the original.
#[test]
fn duplicated_migrated_remaining_family_registrations_are_rejected_without_replacement() {
    type Registrar = fn(
        &mut crate::session::registry::WorldPacketHandlerRegistryBuilder,
    ) -> Result<(), wow_handler::DuplicateHandlerRegistrationLikeCpp>;

    let registrars: &[(&str, Registrar, wow_constants::ClientOpcodes, &str)] = &[
        (
            "combat",
            wow_world_entities::register_combat_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >,
            wow_constants::ClientOpcodes::AttackStop,
            "handle_attack_stop",
        ),
        (
            "client-state",
            wow_world_lifecycle::register_client_state_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >,
            wow_constants::ClientOpcodes::LoadingScreenNotify,
            "handle_loading_screen_notify",
        ),
        (
            "chat",
            wow_world_social::register_chat_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >,
            wow_constants::ClientOpcodes::ChatMessageSay,
            "handle_chat_say",
        ),
        (
            "gameobject",
            wow_world_entities::register_gameobject_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >,
            wow_constants::ClientOpcodes::CloseInteraction,
            "handle_close_interaction",
        ),
        (
            "dungeon-finding",
            wow_world_instances::register_dungeon_finding_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >,
            wow_constants::ClientOpcodes::DfGetJoinStatus,
            "handle_df_get_join_status",
        ),
        (
            "loot",
            wow_world_loot_ops::register_loot_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >,
            wow_constants::ClientOpcodes::SetLootSpecialization,
            "handle_set_loot_specialization",
        ),
        (
            "battle-pet",
            wow_world_inventory::register_battle_pet_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >,
            wow_constants::ClientOpcodes::BattlePetRequestJournal,
            "handle_battle_pet_request_journal",
        ),
        (
            "battleground",
            wow_world_instances::register_battleground_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >,
            wow_constants::ClientOpcodes::BattlefieldPort,
            "handle_battlefield_port",
        ),
        (
            "collections",
            wow_world_inventory::register_collections_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >,
            wow_constants::ClientOpcodes::MountSetFavorite,
            "handle_mount_set_favorite",
        ),
        (
            "vehicle",
            wow_world_entities::register_vehicle_handlers_like_cpp::<
                crate::session::WorldSession,
                crate::session::SessionHandlerCatalogsLikeCpp,
            >,
            wow_constants::ClientOpcodes::EjectPassenger,
            "handle_eject_passenger",
        ),
    ];

    for entry in registrars {
        let (family, register, opcode, handler_name) = *entry;
        let mut builder = crate::session::registry::WorldPacketHandlerRegistryBuilder::new();
        register(&mut builder).expect("the first family registration succeeds");
        let error = register(&mut builder).expect_err("a duplicate registration must be rejected");
        assert_eq!(error.opcode, opcode, "{family}: rejected opcode");
        assert_eq!(
            error.previous_handler_name, handler_name,
            "{family}: the original entry stays in the builder"
        );
        assert_eq!(
            error.new_handler_name, handler_name,
            "{family}: the rejected entry is the duplicate"
        );
        let registry = builder.build();
        assert_eq!(
            registry
                .iter()
                .filter(|candidate| candidate.opcode == opcode)
                .count(),
            1,
            "{family}: the rejected duplicate must not replace the original entry"
        );
    }
}

#[path = "handler_contract_deferred_tests.rs"]
mod deferred_families;

/// Negative control (#1263 F5 remaining families): the snapshot comparator
/// reports a missing row and an added row against the linked registry rows.
#[test]
fn contract_comparison_reports_omitted_and_added_rows() {
    let expected = vec![
        contract_row(
            0x1234,
            "ExampleOpcode",
            "handle_example",
            "LoggedIn",
            "ThreadUnsafe",
        ),
        contract_row(
            0x1235,
            "SecondOpcode",
            "handle_second",
            "LoggedIn",
            "Inplace",
        ),
    ];

    let omitted = vec![contract_row(
        0x1234,
        "ExampleOpcode",
        "handle_example",
        "LoggedIn",
        "ThreadUnsafe",
    )];
    let error = compare_contract(&expected, &omitted).expect_err("a missing row must be reported");
    assert!(
        error.contains("missing actual") && error.contains("handle_second"),
        "unexpected omitted-row report: {error:?}"
    );

    let added = vec![
        contract_row(
            0x1234,
            "ExampleOpcode",
            "handle_example",
            "LoggedIn",
            "ThreadUnsafe",
        ),
        contract_row(
            0x1235,
            "SecondOpcode",
            "handle_second",
            "LoggedIn",
            "Inplace",
        ),
        contract_row(0x1236, "ThirdOpcode", "handle_third", "LoggedIn", "Inplace"),
    ];
    let error = compare_contract(&expected, &added).expect_err("an added row must be reported");
    assert!(
        error.contains("unexpected actual") && error.contains("handle_third"),
        "unexpected added-row report: {error:?}"
    );
}
