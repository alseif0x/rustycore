//! Session-free packet-spoof limit table and mmap runtime-config tests moved
//! from `wow-world` (`session/tests/{admission,scenarios_instances_2}.rs`)
//! under #1441 T1.

use crate::session::{
    MAX_QUEST_LOG_SIZE_LIKE_CPP, MMapRuntimeConfigLikeCpp,
    packet_spoof_max_packet_counter_allowed_like_cpp,
};
use wow_constants::ClientOpcodes;
use wow_entities::PLAYER_SLOT_END;

#[test]
fn packet_spoof_cpp_opcode_limit_table_is_exhaustive_like_cpp() {
    for opcode in [
        ClientOpcodes::PlayerLogin,
        ClientOpcodes::QueryPlayerNames,
        ClientOpcodes::QueryPetName,
        ClientOpcodes::QueryNpcText,
        ClientOpcodes::AttackStop,
        ClientOpcodes::QueryTime,
        ClientOpcodes::QueryCorpseTransport,
        ClientOpcodes::MoveTimeSkipped,
        ClientOpcodes::QueryNextMailTime,
        ClientOpcodes::SetSheathed,
        ClientOpcodes::UpdateRaidTarget,
        ClientOpcodes::LogoutRequest,
        ClientOpcodes::PetRename,
        ClientOpcodes::QuestGiverRequestReward,
        ClientOpcodes::CompleteCinematic,
        ClientOpcodes::NextCinematicCamera,
        ClientOpcodes::OpeningCinematic,
        ClientOpcodes::BankerActivate,
        ClientOpcodes::BuyBankSlot,
        ClientOpcodes::OptOutOfLoot,
        ClientOpcodes::CalendarComplain,
        ClientOpcodes::QueryQuestInfo,
        ClientOpcodes::QueryGameObject,
        ClientOpcodes::QueryCreature,
        ClientOpcodes::QuestGiverStatusQuery,
        ClientOpcodes::QueryGuildInfo,
        ClientOpcodes::TaxiNodeStatusQuery,
        ClientOpcodes::TaxiQueryAvailableNodes,
        ClientOpcodes::QuestGiverQueryQuest,
        ClientOpcodes::QueryPageText,
        ClientOpcodes::GuildBankTextQuery,
        ClientOpcodes::QueryCorpseLocationFromClient,
        ClientOpcodes::MoveSetFacing,
        ClientOpcodes::MoveSetFacingHeartbeat,
        ClientOpcodes::MoveSetPitch,
        ClientOpcodes::RequestPartyMemberStats,
        ClientOpcodes::QuestGiverCompleteQuest,
        ClientOpcodes::SetActionButton,
        ClientOpcodes::SetActionBarToggles,
        ClientOpcodes::ResetInstances,
        ClientOpcodes::HearthAndResurrect,
        ClientOpcodes::TogglePvp,
        ClientOpcodes::SetPvp,
        ClientOpcodes::PetAbandon,
        ClientOpcodes::ActivateTaxi,
        ClientOpcodes::SelfRes,
        ClientOpcodes::UnlearnSkill,
        ClientOpcodes::SaveEquipmentSet,
        ClientOpcodes::AssignEquipmentSetSpec,
        ClientOpcodes::DeleteEquipmentSet,
        ClientOpcodes::RepopRequest,
        ClientOpcodes::PartyInvite,
        ClientOpcodes::PartyInviteResponse,
        ClientOpcodes::PartyUninvite,
        ClientOpcodes::LeaveGroup,
        ClientOpcodes::AcceptWargameInvite,
        ClientOpcodes::BattlemasterJoinArena,
        ClientOpcodes::BattlemasterHello,
        ClientOpcodes::BattlefieldList,
        ClientOpcodes::BattlefieldPort,
        ClientOpcodes::BattlefieldLeave,
        ClientOpcodes::BattlemasterJoin,
        ClientOpcodes::GuildBankLogQuery,
        ClientOpcodes::LogoutCancel,
        ClientOpcodes::AlterAppearance,
        ClientOpcodes::SetPlayerDeclinedNames,
        ClientOpcodes::QuestConfirmAccept,
        ClientOpcodes::GuildEventLogQuery,
        ClientOpcodes::QuestGiverStatusMultipleQuery,
        ClientOpcodes::InitiateTrade,
        ClientOpcodes::ChatAddonMessage,
        ClientOpcodes::ChatAddonMessageWhisper,
        ClientOpcodes::ChatMessageAfk,
        ClientOpcodes::ChatMessageChannel,
        ClientOpcodes::ChatMessageDnd,
        ClientOpcodes::ChatMessageEmote,
        ClientOpcodes::ChatMessageGuild,
        ClientOpcodes::ChatMessageOfficer,
        ClientOpcodes::ChatMessageParty,
        ClientOpcodes::ChatMessageRaid,
        ClientOpcodes::ChatMessageRaidWarning,
        ClientOpcodes::ChatMessageSay,
        ClientOpcodes::ChatMessageWhisper,
        ClientOpcodes::ChatMessageYell,
        ClientOpcodes::UpdateAadcStatus,
        ClientOpcodes::Inspect,
        ClientOpcodes::AreaSpiritHealerQuery,
        ClientOpcodes::StandStateChange,
        ClientOpcodes::RandomRoll,
        ClientOpcodes::TimeSyncResponse,
        ClientOpcodes::TimeSyncResponseDropped,
        ClientOpcodes::TimeSyncResponseFailed,
        ClientOpcodes::MoveForceRunSpeedChangeAck,
        ClientOpcodes::MoveForceSwimSpeedChangeAck,
        ClientOpcodes::MoveForceSwimBackSpeedChangeAck,
        ClientOpcodes::MoveForceRunBackSpeedChangeAck,
        ClientOpcodes::MoveForceFlightSpeedChangeAck,
        ClientOpcodes::MoveForceFlightBackSpeedChangeAck,
        ClientOpcodes::MoveForceWalkSpeedChangeAck,
        ClientOpcodes::MoveForceTurnRateChangeAck,
        ClientOpcodes::MoveForcePitchRateChangeAck,
    ] {
        assert_eq!(
            packet_spoof_max_packet_counter_allowed_like_cpp(opcode),
            0,
            "{opcode:?}"
        );
    }

    for opcode in [
        ClientOpcodes::QuestGiverAcceptQuest,
        ClientOpcodes::QuestLogRemoveQuest,
        ClientOpcodes::QuestGiverChooseReward,
        ClientOpcodes::SendContactList,
        ClientOpcodes::AutobankItem,
        ClientOpcodes::AutostoreBankItem,
        ClientOpcodes::Who,
        ClientOpcodes::RideVehicleInteract,
        ClientOpcodes::MoveHeartbeat,
    ] {
        assert_eq!(
            packet_spoof_max_packet_counter_allowed_like_cpp(opcode),
            200,
            "{opcode:?}"
        );
    }

    for opcode in [
        ClientOpcodes::GuildSetMemberNote,
        ClientOpcodes::SetContactNotes,
        ClientOpcodes::CalendarGet,
        ClientOpcodes::GuildBankQueryTab,
        ClientOpcodes::QueryInspectAchievements,
        ClientOpcodes::GameObjReportUse,
        ClientOpcodes::GameObjUse,
        ClientOpcodes::DeclinePetition,
    ] {
        assert_eq!(
            packet_spoof_max_packet_counter_allowed_like_cpp(opcode),
            50,
            "{opcode:?}"
        );
    }

    assert_eq!(
        packet_spoof_max_packet_counter_allowed_like_cpp(ClientOpcodes::QuestPoiQuery),
        MAX_QUEST_LOG_SIZE_LIKE_CPP as u32
    );

    for opcode in [ClientOpcodes::SpellClick, ClientOpcodes::MoveDismissVehicle] {
        assert_eq!(
            packet_spoof_max_packet_counter_allowed_like_cpp(opcode),
            20,
            "{opcode:?}"
        );
    }

    for opcode in [
        ClientOpcodes::SignPetition,
        ClientOpcodes::TurnInPetition,
        ClientOpcodes::ChangeSubGroup,
        ClientOpcodes::QueryPetition,
        ClientOpcodes::CharCustomize,
        ClientOpcodes::CharRaceOrFactionChange,
        ClientOpcodes::CharDelete,
        ClientOpcodes::DelFriend,
        ClientOpcodes::AddFriend,
        ClientOpcodes::CharacterRenameRequest,
        ClientOpcodes::BugReport,
        ClientOpcodes::SetPartyLeader,
        ClientOpcodes::ConvertRaid,
        ClientOpcodes::SetAssistantLeader,
        ClientOpcodes::MoveChangeVehicleSeats,
        ClientOpcodes::PetitionBuy,
        ClientOpcodes::RequestVehiclePrevSeat,
        ClientOpcodes::RequestVehicleNextSeat,
        ClientOpcodes::RequestVehicleSwitchSeat,
        ClientOpcodes::RequestVehicleExit,
        ClientOpcodes::EjectPassenger,
        ClientOpcodes::ItemPurchaseRefund,
        ClientOpcodes::SocketGems,
        ClientOpcodes::WrapItem,
        ClientOpcodes::ReportPvpPlayerAfk,
    ] {
        assert_eq!(
            packet_spoof_max_packet_counter_allowed_like_cpp(opcode),
            10,
            "{opcode:?}"
        );
    }

    for opcode in [
        ClientOpcodes::CreateCharacter,
        ClientOpcodes::EnumCharacters,
        ClientOpcodes::EnumCharactersDeletedByClient,
        ClientOpcodes::SubmitUserFeedback,
        ClientOpcodes::SupportTicketSubmitBug,
        ClientOpcodes::SupportTicketSubmitComplaint,
        ClientOpcodes::SupportTicketSubmitSuggestion,
        ClientOpcodes::CalendarAddEvent,
        ClientOpcodes::CalendarUpdateEvent,
        ClientOpcodes::CalendarRemoveEvent,
        ClientOpcodes::CalendarCopyEvent,
        ClientOpcodes::CalendarInvite,
        ClientOpcodes::CalendarEventSignUp,
        ClientOpcodes::CalendarRsvp,
        ClientOpcodes::CalendarStatus,
        ClientOpcodes::CalendarModeratorStatus,
        ClientOpcodes::CalendarRemoveInvite,
        ClientOpcodes::SetLootMethod,
        ClientOpcodes::GuildInviteByName,
        ClientOpcodes::AcceptGuildInvite,
        ClientOpcodes::GuildDeclineInvitation,
        ClientOpcodes::GuildLeave,
        ClientOpcodes::GuildDelete,
        ClientOpcodes::GuildSetGuildMaster,
        ClientOpcodes::GuildUpdateMotdText,
        ClientOpcodes::GuildSetRankPermissions,
        ClientOpcodes::GuildAddRank,
        ClientOpcodes::GuildDeleteRank,
        ClientOpcodes::GuildUpdateInfoText,
        ClientOpcodes::GuildBankDepositMoney,
        ClientOpcodes::GuildBankWithdrawMoney,
        ClientOpcodes::GuildBankBuyTab,
        ClientOpcodes::GuildBankUpdateTab,
        ClientOpcodes::GuildBankSetTabText,
        ClientOpcodes::SaveGuildEmblem,
        ClientOpcodes::PetitionRenameGuild,
        ClientOpcodes::ConfirmRespecWipe,
        ClientOpcodes::SetDungeonDifficulty,
        ClientOpcodes::SetRaidDifficulty,
        ClientOpcodes::SetPartyAssignment,
        ClientOpcodes::DoReadyCheck,
    ] {
        assert_eq!(
            packet_spoof_max_packet_counter_allowed_like_cpp(opcode),
            3,
            "{opcode:?}"
        );
    }

    assert_eq!(
        packet_spoof_max_packet_counter_allowed_like_cpp(ClientOpcodes::GetItemPurchaseData),
        PLAYER_SLOT_END as u32
    );
    assert_eq!(
        packet_spoof_max_packet_counter_allowed_like_cpp(ClientOpcodes::HotfixRequest),
        1
    );
    assert_eq!(
        packet_spoof_max_packet_counter_allowed_like_cpp(ClientOpcodes::AuthSession),
        100
    );
}

#[test]
fn mmap_runtime_config_matches_cpp_pathfinding_gate() {
    let mut config = MMapRuntimeConfigLikeCpp::default();
    config.disabled_map_ids.insert(571);

    assert!(config.should_try_pathfinding_like_cpp(0, false));
    assert!(!config.should_try_pathfinding_like_cpp(571, false));
    assert!(!config.should_try_pathfinding_like_cpp(0, true));

    config.enabled = false;
    assert!(!config.should_try_pathfinding_like_cpp(0, false));
}
