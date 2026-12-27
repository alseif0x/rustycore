// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `OpcodeTable` default `ConnectionType` routing for server opcodes.
//!
//! C++ anchor: `WorldSession::SendPacket` (`WorldSession.cpp:228-249`) routes
//! every outbound server packet by `opcodeTable[opcode]->ConnectionIndex`
//! (`Server/Protocol/Opcodes.cpp` at `a5f8da2ebf5424bf0450ca4e08843ecbf72577bd`).
//! Packets with `CONNECTION_TYPE_REALM` travel over the realm socket (`conn=0`),
//! while packets with `CONNECTION_TYPE_INSTANCE` travel over the instance socket
//! (`conn=1`) once linked. Callers with an explicit C++ per-packet override
//! (notably `CharacterHandler.cpp:1036` `ResumeComms(CONNECTION_TYPE_INSTANCE)`)
//! bypass the default table via `send_packet_instance_like_cpp`.

use super::ServerOpcodes;

impl ServerOpcodes {
    /// Returns `true` when C++ `Opcodes.cpp` assigns `CONNECTION_TYPE_INSTANCE`
    /// as this server opcode's default `ConnectionIndex`.
    #[must_use]
    pub const fn is_instance_connection_like_cpp(self) -> bool {
        matches!(
            self,
            Self::AccountMountRemoved
                | Self::AccountMountUpdate
                | Self::AccountToyUpdate
                | Self::AchievementDeleted
                | Self::AchievementEarned
                | Self::AddRunePower
                | Self::AeLootTargets
                | Self::AeLootTargetAck
                | Self::AiReaction
                | Self::AllAccountCriteria
                | Self::AllAchievementData
                | Self::AreaPoiUpdateResponse
                | Self::ArenaCrowdControlSpellResult
                | Self::AttackerStateUpdate
                | Self::AttackStart
                | Self::AttackStop
                | Self::AuctionableTokenSellConfirmRequired
                | Self::AuraUpdate
                | Self::BagCleanupFinished
                | Self::BattlegroundPlayerJoined
                | Self::BattlegroundPlayerLeft
                | Self::BattlegroundPlayerPositions
                | Self::BindPointUpdate
                | Self::BossKill
                | Self::CancelScene
                | Self::CastFailed
                | Self::ClearAllSpellCharges
                | Self::ClearCooldown
                | Self::ClearCooldowns
                | Self::ClearSpellCharges
                | Self::CommerceTokenGetLogResponse
                | Self::CommerceTokenGetMarketPriceResponse
                | Self::ConquestFormulaConstants
                | Self::ConsumableTokenBuyChoiceRequired
                | Self::ConsumableTokenRedeemConfirmRequired
                | Self::CooldownEvent
                | Self::CorpseReclaimDelay
                | Self::CriteriaDeleted
                | Self::CriteriaUpdate
                | Self::DestructibleBuildingDamage
                | Self::DispelFailed
                | Self::DisplayToast
                | Self::DuelArranged
                | Self::DuelComplete
                | Self::DuelInBounds
                | Self::DuelOutOfBounds
                | Self::DuelRequested
                | Self::DuelWinner
                | Self::Emote
                | Self::EnchantmentLog
                | Self::EquipmentSetId
                | Self::FactionBonusInfo
                | Self::FailedQuestTurnIn
                | Self::FlightSplineSync
                | Self::GameObjectActivateAnimKit
                | Self::GameObjectCustomAnim
                | Self::GameObjectSetStateLocal
                | Self::GuildPartyState
                | Self::HighestThreatUpdate
                | Self::InitializeFactions
                | Self::InitialSetup
                | Self::InitWorldStates
                | Self::InspectResult
                | Self::InstanceEncounterChangePriority
                | Self::InstanceEncounterDisengageUnit
                | Self::InstanceEncounterEnd
                | Self::InstanceEncounterEngageUnit
                | Self::InstanceEncounterGainCombatResurrectionCharge
                | Self::InstanceEncounterInCombatResurrection
                | Self::InstanceEncounterObjectiveComplete
                | Self::InstanceEncounterObjectiveStart
                | Self::InstanceEncounterObjectiveUpdate
                | Self::InstanceEncounterPhaseShiftChanged
                | Self::InstanceEncounterStart
                | Self::InstanceEncounterTimerStart
                | Self::InstanceEncounterUpdateAllowReleaseInProgress
                | Self::InstanceEncounterUpdateSuppressRelease
                | Self::InterruptPowerRegen
                | Self::ItemEnchantTimeUpdate
                | Self::ItemExpirePurchaseRefund
                | Self::ItemPurchaseRefundResult
                | Self::LearnedSpells
                | Self::LfgPartyInfo
                | Self::LfgPlayerInfo
                | Self::LoadCufProfiles
                | Self::LoadEquipmentSet
                | Self::LoginSetTimeSpeed
                | Self::LoginVerifyWorld
                | Self::LogoutCancelAck
                | Self::LogoutResponse
                | Self::LootAllPassed
                | Self::LootList
                | Self::LootMoneyNotify
                | Self::LootRelease
                | Self::LootReleaseAll
                | Self::LootRemoved
                | Self::LootResponse
                | Self::LootRoll
                | Self::LootRollsComplete
                | Self::LootRollWon
                | Self::MasterLootCandidateList
                | Self::ModifyCooldown
                | Self::MountResult
                | Self::MovementEnforcementAlert
                | Self::MoveApplyInertia
                | Self::MoveApplyMovementForce
                | Self::MoveDisableCollision
                | Self::MoveDisableDoubleJump
                | Self::MoveDisableGravity
                | Self::MoveDisableInertia
                | Self::MoveDisableTransitionBetweenSwimAndFly
                | Self::MoveEnableCollision
                | Self::MoveEnableDoubleJump
                | Self::MoveEnableGravity
                | Self::MoveEnableInertia
                | Self::MoveEnableTransitionBetweenSwimAndFly
                | Self::MoveKnockBack
                | Self::MoveRemoveInertia
                | Self::MoveRemoveMovementForce
                | Self::MoveRoot
                | Self::MoveSetActiveMover
                | Self::MoveSetCanFly
                | Self::MoveSetCanTurnWhileFalling
                | Self::MoveSetCollisionHeight
                | Self::MoveSetCompoundState
                | Self::MoveSetFeatherFall
                | Self::MoveSetFlightBackSpeed
                | Self::MoveSetFlightSpeed
                | Self::MoveSetHovering
                | Self::MoveSetIgnoreMovementForces
                | Self::MoveSetLandWalk
                | Self::MoveSetModMovementForceMagnitude
                | Self::MoveSetNormalFall
                | Self::MoveSetPitchRate
                | Self::MoveSetRunBackSpeed
                | Self::MoveSetRunSpeed
                | Self::MoveSetSwimBackSpeed
                | Self::MoveSetSwimSpeed
                | Self::MoveSetTurnRate
                | Self::MoveSetVehicleRecId
                | Self::MoveSetWalkSpeed
                | Self::MoveSetWaterWalk
                | Self::MoveSkipTime
                | Self::MoveSplineDisableCollision
                | Self::MoveSplineDisableGravity
                | Self::MoveSplineEnableCollision
                | Self::MoveSplineEnableGravity
                | Self::MoveSplineRoot
                | Self::MoveSplineSetFeatherFall
                | Self::MoveSplineSetFlightBackSpeed
                | Self::MoveSplineSetFlightSpeed
                | Self::MoveSplineSetFlying
                | Self::MoveSplineSetHover
                | Self::MoveSplineSetLandWalk
                | Self::MoveSplineSetNormalFall
                | Self::MoveSplineSetPitchRate
                | Self::MoveSplineSetRunBackSpeed
                | Self::MoveSplineSetRunMode
                | Self::MoveSplineSetRunSpeed
                | Self::MoveSplineSetSwimBackSpeed
                | Self::MoveSplineSetSwimSpeed
                | Self::MoveSplineSetTurnRate
                | Self::MoveSplineSetWalkMode
                | Self::MoveSplineSetWalkSpeed
                | Self::MoveSplineSetWaterWalk
                | Self::MoveSplineStartSwim
                | Self::MoveSplineStopSwim
                | Self::MoveSplineUnroot
                | Self::MoveSplineUnsetFlying
                | Self::MoveSplineUnsetHover
                | Self::MoveTeleport
                | Self::MoveUnroot
                | Self::MoveUnsetCanFly
                | Self::MoveUnsetCanTurnWhileFalling
                | Self::MoveUnsetHovering
                | Self::MoveUnsetIgnoreMovementForces
                | Self::MoveUpdate
                | Self::MoveUpdateApplyInertia
                | Self::MoveUpdateApplyMovementForce
                | Self::MoveUpdateCollisionHeight
                | Self::MoveUpdateFlightBackSpeed
                | Self::MoveUpdateFlightSpeed
                | Self::MoveUpdateKnockBack
                | Self::MoveUpdateModMovementForceMagnitude
                | Self::MoveUpdatePitchRate
                | Self::MoveUpdateRemoveInertia
                | Self::MoveUpdateRemoveMovementForce
                | Self::MoveUpdateRunBackSpeed
                | Self::MoveUpdateRunSpeed
                | Self::MoveUpdateSwimBackSpeed
                | Self::MoveUpdateSwimSpeed
                | Self::MoveUpdateTeleport
                | Self::MoveUpdateTurnRate
                | Self::MoveUpdateWalkSpeed
                | Self::OnCancelExpectedRideVehicleAura
                | Self::OnMonsterMove
                | Self::PetLearnedSpells
                | Self::PetMode
                | Self::PetSpellsMessage
                | Self::PetStableResult
                | Self::PetUnlearnedSpells
                | Self::PhaseShiftChange
                | Self::PlayedTime
                | Self::PlayScene
                | Self::PreloadChildMap
                | Self::PreloadWorld
                | Self::PvpMatchInitialize
                | Self::PvpMatchStart
                | Self::QueryBattlePetNameResponse
                | Self::QueryCreatureResponse
                | Self::QueryNpcTextResponse
                | Self::QueryPetNameResponse
                | Self::QueryQuestInfoResponse
                | Self::QueryTimeResponse
                | Self::QuestCompletionNpcResponse
                | Self::QuestGiverStatus
                | Self::QuestGiverStatusMultiple
                | Self::QuestUpdateAddCredit
                | Self::QuestUpdateAddCreditSimple
                | Self::QuestUpdateAddPvpCredit
                | Self::ReportPvpPlayerAfkResult
                | Self::RequestCemeteryListResponse
                | Self::RespecWipeConfirm
                | Self::RespondInspectAchievements
                | Self::ResumeToken
                | Self::ScenarioCompleted
                | Self::ScenarioProgressUpdate
                | Self::ScenarioShowCriteria
                | Self::ScenarioState
                | Self::ScenarioUiUpdate
                | Self::ScenarioVacate
                | Self::SendKnownSpells
                | Self::SendSpellCharges
                | Self::SendSpellHistory
                | Self::SendUnlearnSpells
                | Self::SetupCurrency
                | Self::SetAiAnimKit
                | Self::SetAnimTier
                | Self::SetCurrency
                | Self::SetFactionAtWar
                | Self::SetFactionNotVisible
                | Self::SetFactionStanding
                | Self::SetFactionVisible
                | Self::SetFlatSpellModifier
                | Self::SetForcedReactions
                | Self::SetItemPurchaseData
                | Self::SetMeleeAnimKit
                | Self::SetMovementAnimKit
                | Self::SetPctSpellModifier
                | Self::SetPlayHoverAnim
                | Self::SetProficiency
                | Self::SetSpellCharges
                | Self::SetVehicleRecId
                | Self::SocketGemsFailure
                | Self::SocketGemsSuccess
                | Self::SpecialMountAnim
                | Self::SpellAbsorbLog
                | Self::SpellCategoryCooldown
                | Self::SpellChannelStart
                | Self::SpellChannelUpdate
                | Self::SpellCooldown
                | Self::SpellDamageShield
                | Self::SpellDelayed
                | Self::SpellDispellLog
                | Self::SpellEnergizeLog
                | Self::SpellExecuteLog
                | Self::SpellFailedOther
                | Self::SpellFailure
                | Self::SpellFailureMessage
                | Self::SpellGo
                | Self::SpellHealAbsorbLog
                | Self::SpellHealLog
                | Self::SpellInstakillLog
                | Self::SpellInterruptLog
                | Self::SpellMissLog
                | Self::SpellNonMeleeDamageLog
                | Self::SpellOrDamageImmune
                | Self::SpellPeriodicAuraLog
                | Self::SpellPrepare
                | Self::SpellStart
                | Self::SpellVisualLoadScreen
                | Self::StartElapsedTimer
                | Self::StartElapsedTimers
                | Self::StartLootRoll
                | Self::SummonRequest
                | Self::SupercededSpells
                | Self::SuspendToken
                | Self::TextEmote
                | Self::ThreatRemove
                | Self::ThreatUpdate
                | Self::TimeSyncRequest
                | Self::TradeStatus
                | Self::TradeUpdated
                | Self::TrainerList
                | Self::TreasurePickerResponse
                | Self::UnlearnedSpells
                | Self::UnloadChildMap
                | Self::UpdateActionButtons
                | Self::UpdateChargeCategoryCooldown
                | Self::UpdateCooldown
                | Self::UpdateObject
                | Self::UpdateTalentData
                | Self::UpdateWorldState
                | Self::VendorInventory
                | Self::VignetteUpdate
                | Self::VoiceChannelInfoResponse
                | Self::VoiceChannelSttTokenResponse
                | Self::VoiceLoginResponse
                | Self::VoidItemSwapResponse
                | Self::VoidStorageContents
                | Self::VoidStorageFailed
                | Self::VoidStorageTransferChanges
                | Self::VoidTransferResult
                | Self::Weather
                | Self::WorldQuestUpdateResponse
                | Self::WorldServerInfo
        )
    }

    /// Returns `true` when C++ `Opcodes.cpp` assigns `CONNECTION_TYPE_REALM`
    /// as this server opcode's default `ConnectionIndex`.
    #[must_use]
    pub const fn is_realm_connection_like_cpp(self) -> bool {
        !self.is_instance_connection_like_cpp()
    }
}

#[cfg(test)]
mod tests {
    use super::ServerOpcodes;

    #[test]
    fn key_gossip_quest_and_world_opcodes_match_cpp_connection_type() {
        // CONNECTION_TYPE_REALM in Opcodes.cpp
        for op in [
            ServerOpcodes::GossipMessage,
            ServerOpcodes::GossipComplete,
            ServerOpcodes::QuestGiverQuestListMessage,
            ServerOpcodes::QuestGiverRequestItems,
            ServerOpcodes::QuestGiverOfferRewardMessage,
            ServerOpcodes::QuestGiverQuestDetails,
            ServerOpcodes::QuestGiverQuestComplete,
            ServerOpcodes::QuestUpdateComplete,
            ServerOpcodes::Chat,
            ServerOpcodes::AuctionHelloResponse,
            ServerOpcodes::ShowTaxiNodes,
            ServerOpcodes::ResumeComms,
        ] {
            assert!(op.is_realm_connection_like_cpp(), "{op:?} must be REALM");
        }
        // CONNECTION_TYPE_INSTANCE in Opcodes.cpp
        for op in [
            ServerOpcodes::UpdateObject,
            ServerOpcodes::QuestGiverStatus,
            ServerOpcodes::QuestGiverStatusMultiple,
            ServerOpcodes::QuestUpdateAddCredit,
            ServerOpcodes::SpellStart,
            ServerOpcodes::SpellGo,
            ServerOpcodes::OnMonsterMove,
            ServerOpcodes::AuraUpdate,
            ServerOpcodes::AttackStart,
        ] {
            assert!(
                op.is_instance_connection_like_cpp(),
                "{op:?} must be INSTANCE"
            );
        }
    }
}
