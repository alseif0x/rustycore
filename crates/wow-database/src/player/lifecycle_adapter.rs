// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB adapter for the Player lifecycle port.
//!
//! `wow-persistence` says *what* to persist and how the outcome is classified;
//! this is the only place that knows the statement, the pool and the driver
//! error. Keeping the mapping here is the point of the split: the Session sees
//! `Applied` / `Failed` / `Unknown` and never a `sqlx::Error`.

use crate::field_like_cpp::FieldRowLikeCpp;
use crate::params::PreparedStatement;
use crate::result::collect_rows_like_cpp;
use crate::statements::{CharStatements, LoginStatements, WorldStatements};
use crate::transaction::SqlTransaction;
use crate::{CharacterDatabase, LoginDatabase, SqlTransactionCommitError, WorldDatabase};
use std::sync::Arc;
use wow_persistence::PlayerCurrencySaveKindLikeCpp;
use wow_persistence::{
    AccountCollectionLoadOutcomeLikeCpp, AccountCollectionLoadRequestLikeCpp,
    AccountCollectionLoadedLikeCpp, AccountCollectionRowsLikeCpp, AccountCollectionSaveLikeCpp,
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, PlayerBankSlotPurchaseRequestLikeCpp,
    PlayerBuybackClearRequestLikeCpp, PlayerCharacterBaseLoadOutcomeLikeCpp,
    PlayerCharacterBaseLoadRequestLikeCpp, PlayerCharacterSaveRequestLikeCpp,
    PlayerCharacterSaveResultLikeCpp, PlayerCurrencySaveRequestLikeCpp,
    PlayerDurabilityRepairSaveLikeCpp, PlayerGuildBankRepairAllowanceOutcomeLikeCpp,
    PlayerGuildBankRepairPersistenceOutcomeLikeCpp, PlayerGuildBankRepairPersistenceRequestLikeCpp,
    PlayerHomebindPersistenceRequestLikeCpp, PlayerInitialWorldStateRowsLikeCpp,
    PlayerInitialWorldStatesLoadOutcomeLikeCpp, PlayerLifecyclePortLikeCpp,
    PlayerLoginAdmissionLoadOutcomeLikeCpp, PlayerLoginAdmissionLoadRequestLikeCpp,
    PlayerLoginAdmissionLoadedLikeCpp, PlayerLoginAuxiliaryLoadOutcomeLikeCpp,
    PlayerLoginAuxiliaryLoadRequestLikeCpp, PlayerLoginAuxiliaryLoadedLikeCpp,
    PlayerLoginItemRepairRequestLikeCpp, PlayerLoginPetTalentResetOutcomeLikeCpp,
    PlayerLoginTransportLoadOutcomeLikeCpp, PlayerLoginTransportLoadRequestLikeCpp,
    PlayerMoneyTransactionOutcomeLikeCpp, PlayerMoneyTransactionRequestLikeCpp,
    PlayerMoneyWriteRequestLikeCpp, PlayerOfflineMarkLikeCpp, PlayerOnlineMarkRequestLikeCpp,
    PlayerPetSaveTransactionLikeCpp, PlayerRealmCharacterCountRefreshRequestLikeCpp,
    PlayerTalentResetPersistenceRequestLikeCpp, PlayerUncageItemStateLikeCpp,
    PlayerUncageItemStateLoadOutcomeLikeCpp, PlayerUncageItemStateRequestLikeCpp,
    PlayerXpPersistenceRequestLikeCpp,
};

pub(crate) mod economy;
use economy::{
    PlayerTalentResetCommitReconciliationLikeCpp, append_player_currency_save_request_like_cpp,
    load_guild_bank_repair_allowance_in_db_like_cpp, persist_guild_bank_repair_in_db_like_cpp,
    player_bank_slot_purchase_statement_like_cpp, player_buyback_clear_statements_like_cpp,
    player_durability_repair_statement_like_cpp, player_money_transaction_statements_like_cpp,
    player_money_write_statement_like_cpp, player_realm_character_count_statements_like_cpp,
    player_talent_reset_statements_like_cpp, player_uncage_item_state_statement_like_cpp,
    player_xp_persistence_statements_like_cpp, reconcile_player_talent_reset_commit_like_cpp,
};
mod login_writes;
use login_writes::{
    player_homebind_persistence_statement_like_cpp, player_login_item_repair_statements_like_cpp,
    player_login_pet_talent_reset_statements_like_cpp, player_online_mark_statement_like_cpp,
};
mod pet_save;
use pet_save::player_pet_save_statements_like_cpp;
mod save_plan;
mod save_steps;
use save_plan::player_character_save_statements_like_cpp;
mod collections;
use collections::account_collection_load_statements_like_cpp;
mod login_reads;
use login_reads::{
    player_character_base_load_row_like_cpp, player_character_base_load_statement_like_cpp,
    player_login_admission_load_statement_like_cpp, player_login_auxiliary_load_statement_like_cpp,
};
mod row_decoders;
use row_decoders::{
    collect_achievement_data_rows_like_cpp, map_account_heirloom_row_like_cpp,
    map_account_mask_block_row_like_cpp, map_account_mount_row_like_cpp,
    map_account_toy_row_like_cpp, map_action_button_row_like_cpp, map_bag_inventory_row_like_cpp,
    map_battleground_location_row_like_cpp, map_character_aura_effect_row_like_cpp,
    map_character_aura_row_like_cpp, map_corpse_location_row_like_cpp,
    map_cuf_profile_row_like_cpp, map_currency_row_like_cpp, map_customization_row_like_cpp,
    map_declined_names_row_like_cpp, map_equipment_inventory_row_like_cpp,
    map_equipment_set_row_like_cpp, map_favorite_appearance_id_row_like_cpp,
    map_glyph_row_like_cpp, map_group_membership_row_like_cpp, map_guild_membership_row_like_cpp,
    map_homebind_location_row_like_cpp, map_initial_world_state_template_row_like_cpp,
    map_initial_world_state_value_row_like_cpp, map_instance_time_restriction_row_like_cpp,
    map_mail_row_like_cpp, map_pet_aura_effect_row_like_cpp, map_pet_aura_row_like_cpp,
    map_pet_declined_names_row_like_cpp, map_pet_spell_charge_row_like_cpp,
    map_pet_spell_cooldown_row_like_cpp, map_pet_spell_row_like_cpp, map_pet_stable_row_like_cpp,
    map_realm_character_count_row_like_cpp, map_reputation_row_like_cpp, map_skill_row_like_cpp,
    map_spell_charge_row_like_cpp, map_spell_cooldown_row_like_cpp,
    map_spell_favorite_row_like_cpp, map_spell_row_like_cpp, map_talent_row_like_cpp,
    map_trait_config_row_like_cpp, map_trait_entry_row_like_cpp, map_transmog_outfit_row_like_cpp,
    map_uncage_item_state_row_like_cpp, map_void_storage_row_like_cpp,
};
mod transports;
pub(crate) fn player_currency_save_statements_like_cpp(
    request: &PlayerCurrencySaveRequestLikeCpp,
) -> Vec<PreparedStatement> {
    request
        .rows
        .iter()
        .map(|row| match row.kind {
            PlayerCurrencySaveKindLikeCpp::New => {
                let mut statement =
                    PreparedStatement::for_statement(CharStatements::REP_PLAYER_CURRENCY);
                statement.set_u64(0, request.player_guid);
                statement.set_u16(1, row.currency_id);
                statement.set_u32(2, row.quantity);
                statement.set_u32(3, row.weekly_quantity);
                statement.set_u32(4, row.tracked_quantity);
                statement.set_u32(5, row.increased_cap_quantity);
                statement.set_u32(6, row.earned_quantity);
                statement.set_u8(7, row.flags);
                statement
            }
            PlayerCurrencySaveKindLikeCpp::Changed => {
                let mut statement =
                    PreparedStatement::for_statement(CharStatements::UPD_PLAYER_CURRENCY);
                statement.set_u32(0, row.quantity);
                statement.set_u32(1, row.weekly_quantity);
                statement.set_u32(2, row.tracked_quantity);
                statement.set_u32(3, row.increased_cap_quantity);
                statement.set_u32(4, row.earned_quantity);
                statement.set_u8(5, row.flags);
                statement.set_u64(6, request.player_guid);
                statement.set_u16(7, row.currency_id);
                statement
            }
        })
        .collect()
}
pub use save_plan::build_tutorials_save_statement_like_cpp;
use transports::{
    player_login_transport_load_rows_like_cpp, player_login_transport_load_statement_like_cpp,
};

/// Binds the lifecycle port to the Characters, Login and World adapters its
/// semantic requests address.
pub struct MariaDbPlayerLifecycleAdapterLikeCpp {
    character_db: Arc<CharacterDatabase>,
    login_db: Arc<LoginDatabase>,
    world_db: Arc<WorldDatabase>,
}

impl MariaDbPlayerLifecycleAdapterLikeCpp {
    pub fn new(
        character_db: Arc<CharacterDatabase>,
        login_db: Arc<LoginDatabase>,
        world_db: Arc<WorldDatabase>,
    ) -> Self {
        Self {
            character_db,
            login_db,
            world_db,
        }
    }
}

impl PlayerLifecyclePortLikeCpp for MariaDbPlayerLifecycleAdapterLikeCpp {
    fn mark_offline_like_cpp<'a>(
        &'a self,
        mark: PlayerOfflineMarkLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let result = match mark {
                PlayerOfflineMarkLikeCpp::Character { guid_low } => {
                    let mut stmt = self.character_db.prepare(CharStatements::UPD_CHAR_OFFLINE);
                    stmt.set_u32(0, guid_low);
                    self.character_db.execute(&stmt).await
                }
                PlayerOfflineMarkLikeCpp::CharacterAccount { account_id } => {
                    let mut stmt = self
                        .character_db
                        .prepare(CharStatements::UPD_ACCOUNT_ONLINE);
                    stmt.set_u32(0, account_id);
                    self.character_db.execute(&stmt).await
                }
                PlayerOfflineMarkLikeCpp::LoginAccount { account_id } => {
                    let mut stmt = self.login_db.prepare(LoginStatements::UPD_ACCOUNT_OFFLINE);
                    stmt.set_u32(0, account_id);
                    self.login_db.execute(&stmt).await
                }
            };
            match result {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                // Autocommit still has an acknowledgement boundary: losing the
                // reply does not prove the statement failed to apply. This API
                // cannot identify the submission stage, so retain uncertainty
                // conservatively instead of manufacturing a rollback receipt.
                Err(error) => PersistenceOutcomeLikeCpp::Unknown {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn persist_homebind_like_cpp<'a>(
        &'a self,
        request: PlayerHomebindPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let statement = player_homebind_persistence_statement_like_cpp(request);
            match self.character_db.execute(&statement).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn clear_buyback_like_cpp<'a>(
        &'a self,
        request: PlayerBuybackClearRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let item_count = request.item_db_guids.len() as u64;
            let mut transaction = SqlTransaction::new();
            for statement in player_buyback_clear_statements_like_cpp(&request) {
                transaction.append(statement);
            }
            match transaction
                .commit_with_outcome_like_cpp(self.character_db.pool())
                .await
            {
                Ok(()) => PersistenceOutcomeLikeCpp::Applied { rows: item_count },
                Err(SqlTransactionCommitError::DefinitelyRolledBack(error)) => {
                    PersistenceOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    }
                }
                Err(SqlTransactionCommitError::CommitOutcomeUnknown(error)) => {
                    PersistenceOutcomeLikeCpp::Unknown {
                        reason: error.to_string(),
                    }
                }
            }
        })
    }

    fn persist_money_transaction_like_cpp<'a>(
        &'a self,
        request: PlayerMoneyTransactionRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        Box::pin(async move {
            let mut transaction = SqlTransaction::new();
            for statement in player_money_transaction_statements_like_cpp(&request) {
                transaction.append(statement);
            }

            crate::player::money_transaction_adapter::commit_player_money_transaction_and_observe_like_cpp(
                self.character_db.as_ref(),
                transaction,
                Some(request.player_guid),
            )
            .await
        })
    }

    fn persist_bank_slot_purchase_like_cpp<'a>(
        &'a self,
        request: PlayerBankSlotPurchaseRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        Box::pin(async move {
            let mut transaction = SqlTransaction::new();
            transaction.append_expect_rows_affected(
                player_bank_slot_purchase_statement_like_cpp(&request),
                1,
            );
            crate::player::money_transaction_adapter::commit_player_money_transaction_and_observe_like_cpp(
                self.character_db.as_ref(),
                transaction,
                Some(request.player_guid),
            )
            .await
        })
    }

    fn load_uncage_item_state_like_cpp<'a>(
        &'a self,
        request: PlayerUncageItemStateRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerUncageItemStateLoadOutcomeLikeCpp> {
        Box::pin(async move {
            let statement = player_uncage_item_state_statement_like_cpp(request);
            match self.character_db.query(&statement).await {
                Ok(result) if result.is_empty() => {
                    PlayerUncageItemStateLoadOutcomeLikeCpp::Loaded(PlayerUncageItemStateLikeCpp {
                        owner_guid: None,
                        inventory_linked: false,
                    })
                }
                Ok(result) => match result
                    .native_row_like_cpp()
                    .and_then(|row| map_uncage_item_state_row_like_cpp(&row))
                {
                    Ok(state) => PlayerUncageItemStateLoadOutcomeLikeCpp::Loaded(state),
                    Err(error) => PlayerUncageItemStateLoadOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    },
                },
                Err(error) => PlayerUncageItemStateLoadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn persist_durability_repair_like_cpp<'a>(
        &'a self,
        repair: PlayerDurabilityRepairSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let statement = player_durability_repair_statement_like_cpp(&repair);
            match self.character_db.execute(&statement).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn persist_money_write_like_cpp<'a>(
        &'a self,
        request: PlayerMoneyWriteRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let statement = player_money_write_statement_like_cpp(&request);
            match self.character_db.execute(&statement).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn persist_currency_save_like_cpp<'a>(
        &'a self,
        request: PlayerCurrencySaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let rows = request.rows.len() as u64;
            let mut transaction = SqlTransaction::new();
            append_player_currency_save_request_like_cpp(&mut transaction, &request);
            match transaction
                .commit_with_outcome_like_cpp(self.character_db.pool())
                .await
            {
                Ok(()) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(SqlTransactionCommitError::DefinitelyRolledBack(error)) => {
                    PersistenceOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    }
                }
                Err(SqlTransactionCommitError::CommitOutcomeUnknown(error)) => {
                    PersistenceOutcomeLikeCpp::Unknown {
                        reason: error.to_string(),
                    }
                }
            }
        })
    }

    fn persist_talent_reset_like_cpp<'a>(
        &'a self,
        request: PlayerTalentResetPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let statements = player_talent_reset_statements_like_cpp(&request);
            let rows = statements.len() as u64;
            let mut transaction = SqlTransaction::new();
            for statement in statements {
                transaction.append(statement);
            }

            match transaction
                .commit_with_outcome_like_cpp(self.character_db.pool())
                .await
            {
                Ok(()) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(SqlTransactionCommitError::DefinitelyRolledBack(error)) => {
                    PersistenceOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    }
                }
                Err(SqlTransactionCommitError::CommitOutcomeUnknown(error)) => {
                    let observed_money = if request.money_before == request.money_after {
                        None
                    } else {
                        let mut observed =
                            self.character_db.prepare(CharStatements::SEL_CHAR_MONEY);
                        observed.set_u64(0, request.player_guid);
                        self.character_db
                            .query(&observed)
                            .await
                            .ok()
                            .filter(|result| !result.is_empty())
                            .and_then(|result| {
                                result
                                    .native_row_like_cpp()
                                    .and_then(|row| row.get_like_cpp::<u64>(0, "characters.money"))
                                    .ok()
                            })
                    };

                    match reconcile_player_talent_reset_commit_like_cpp(
                        request.money_before,
                        request.money_after,
                        observed_money,
                    ) {
                        PlayerTalentResetCommitReconciliationLikeCpp::Applied => {
                            PersistenceOutcomeLikeCpp::Applied { rows }
                        }
                        PlayerTalentResetCommitReconciliationLikeCpp::Failed => {
                            PersistenceOutcomeLikeCpp::Failed {
                                reason: error.to_string(),
                            }
                        }
                        PlayerTalentResetCommitReconciliationLikeCpp::Unknown => {
                            PersistenceOutcomeLikeCpp::Unknown {
                                reason: error.to_string(),
                            }
                        }
                    }
                }
            }
        })
    }

    fn persist_xp_like_cpp<'a>(
        &'a self,
        request: PlayerXpPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let statements = player_xp_persistence_statements_like_cpp(&request);
            let rows = statements.len() as u64;
            let mut transaction = SqlTransaction::new();
            for statement in statements {
                transaction.append(statement);
            }
            match transaction
                .commit_with_outcome_like_cpp(self.character_db.pool())
                .await
            {
                Ok(()) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(SqlTransactionCommitError::DefinitelyRolledBack(error)) => {
                    PersistenceOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    }
                }
                Err(SqlTransactionCommitError::CommitOutcomeUnknown(error)) => {
                    PersistenceOutcomeLikeCpp::Unknown {
                        reason: error.to_string(),
                    }
                }
            }
        })
    }

    fn refresh_realm_character_count_like_cpp<'a>(
        &'a self,
        request: PlayerRealmCharacterCountRefreshRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let (count_statement, _) = player_realm_character_count_statements_like_cpp(request, 0);
            let num_chars = match self.character_db.query(&count_statement).await {
                Ok(result) if !result.is_empty() => match result
                    .native_row_like_cpp()
                    .and_then(|row| map_realm_character_count_row_like_cpp(&row))
                {
                    Ok(count) => count,
                    Err(error) => {
                        return PersistenceOutcomeLikeCpp::Failed {
                            reason: error.to_string(),
                        };
                    }
                },
                Ok(_) => 0,
                Err(error) => {
                    return PersistenceOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };
            let (_, replace_statement) =
                player_realm_character_count_statements_like_cpp(request, num_chars);
            match self.login_db.execute(&replace_statement).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_initial_world_states_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PlayerInitialWorldStatesLoadOutcomeLikeCpp> {
        Box::pin(async move {
            let templates = {
                let statement = self.world_db.prepare(WorldStatements::SEL_WORLD_STATES);
                match self.world_db.query(&statement).await {
                    Ok(result) => match collect_rows_like_cpp(
                        result,
                        "world_state",
                        map_initial_world_state_template_row_like_cpp,
                    ) {
                        Ok(rows) => PlayerInitialWorldStateRowsLikeCpp::Loaded(rows),
                        Err(error) => PlayerInitialWorldStateRowsLikeCpp::Failed {
                            reason: error.to_string(),
                        },
                    },
                    Err(error) => PlayerInitialWorldStateRowsLikeCpp::Failed {
                        reason: error.to_string(),
                    },
                }
            };

            // Preserve C++ and the existing Rust order even when the template
            // read failed: this is a second logical database, not one ACID unit.
            let saved_values = {
                let statement = self
                    .character_db
                    .prepare(CharStatements::SEL_WORLD_STATE_VALUES);
                match self.character_db.query(&statement).await {
                    Ok(result) => match collect_rows_like_cpp(
                        result,
                        "world_state_value",
                        map_initial_world_state_value_row_like_cpp,
                    ) {
                        Ok(rows) => PlayerInitialWorldStateRowsLikeCpp::Loaded(rows),
                        Err(error) => PlayerInitialWorldStateRowsLikeCpp::Failed {
                            reason: error.to_string(),
                        },
                    },
                    Err(error) => PlayerInitialWorldStateRowsLikeCpp::Failed {
                        reason: error.to_string(),
                    },
                }
            };

            PlayerInitialWorldStatesLoadOutcomeLikeCpp {
                templates,
                saved_values,
            }
        })
    }

    fn load_login_transports_like_cpp<'a>(
        &'a self,
        request: PlayerLoginTransportLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginTransportLoadOutcomeLikeCpp> {
        Box::pin(async move {
            let statement = player_login_transport_load_statement_like_cpp(request);
            match self.world_db.query(&statement).await {
                Ok(result) => match player_login_transport_load_rows_like_cpp(result) {
                    Ok(rows) => PlayerLoginTransportLoadOutcomeLikeCpp::Loaded(rows),
                    Err(error) => PlayerLoginTransportLoadOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    },
                },
                Err(error) => PlayerLoginTransportLoadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_character_base_like_cpp<'a>(
        &'a self,
        request: PlayerCharacterBaseLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterBaseLoadOutcomeLikeCpp> {
        Box::pin(async move {
            let statement = player_character_base_load_statement_like_cpp(request);
            match self.character_db.query(&statement).await {
                Ok(result) if result.is_empty() => {
                    PlayerCharacterBaseLoadOutcomeLikeCpp::Loaded(None)
                }
                Ok(result) => match player_character_base_load_row_like_cpp(&result) {
                    Ok(row) => PlayerCharacterBaseLoadOutcomeLikeCpp::Loaded(Some(row)),
                    Err(error) => PlayerCharacterBaseLoadOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    },
                },
                Err(error) => PlayerCharacterBaseLoadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_account_collection_like_cpp<'a>(
        &'a self,
        request: AccountCollectionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, AccountCollectionLoadOutcomeLikeCpp> {
        Box::pin(async move {
            let statements = account_collection_load_statements_like_cpp(request);
            match request {
                AccountCollectionLoadRequestLikeCpp::Mounts { .. } => {
                    match self.login_db.query(&statements[0]).await {
                        Ok(result) => match collect_rows_like_cpp(
                            result,
                            "battlenet_account_mounts",
                            map_account_mount_row_like_cpp,
                        ) {
                            Ok(rows) => AccountCollectionLoadOutcomeLikeCpp::Loaded(
                                AccountCollectionLoadedLikeCpp::Mounts(rows),
                            ),
                            Err(error) => AccountCollectionLoadOutcomeLikeCpp::Failed {
                                reason: error.to_string(),
                            },
                        },
                        Err(error) => AccountCollectionLoadOutcomeLikeCpp::Failed {
                            reason: error.to_string(),
                        },
                    }
                }
                AccountCollectionLoadRequestLikeCpp::Toys { .. } => {
                    match self.login_db.query(&statements[0]).await {
                        Ok(result) => match collect_rows_like_cpp(
                            result,
                            "battlenet_account_toys",
                            map_account_toy_row_like_cpp,
                        ) {
                            Ok(rows) => AccountCollectionLoadOutcomeLikeCpp::Loaded(
                                AccountCollectionLoadedLikeCpp::Toys(rows),
                            ),
                            Err(error) => AccountCollectionLoadOutcomeLikeCpp::Failed {
                                reason: error.to_string(),
                            },
                        },
                        Err(error) => AccountCollectionLoadOutcomeLikeCpp::Failed {
                            reason: error.to_string(),
                        },
                    }
                }
                AccountCollectionLoadRequestLikeCpp::Heirlooms { .. } => {
                    match self.login_db.query(&statements[0]).await {
                        Ok(result) => match collect_rows_like_cpp(
                            result,
                            "battlenet_account_heirlooms",
                            map_account_heirloom_row_like_cpp,
                        ) {
                            Ok(rows) => AccountCollectionLoadOutcomeLikeCpp::Loaded(
                                AccountCollectionLoadedLikeCpp::Heirlooms(rows),
                            ),
                            Err(error) => AccountCollectionLoadOutcomeLikeCpp::Failed {
                                reason: error.to_string(),
                            },
                        },
                        Err(error) => AccountCollectionLoadOutcomeLikeCpp::Failed {
                            reason: error.to_string(),
                        },
                    }
                }
                AccountCollectionLoadRequestLikeCpp::ItemAppearances { .. } => {
                    let appearance_blocks = match self.login_db.query(&statements[0]).await {
                        Ok(result) => match collect_rows_like_cpp(
                            result,
                            "battlenet_item_appearances",
                            map_account_mask_block_row_like_cpp,
                        ) {
                            Ok(rows) => AccountCollectionRowsLikeCpp::Loaded(rows),
                            Err(error) => AccountCollectionRowsLikeCpp::Failed {
                                reason: error.to_string(),
                            },
                        },
                        Err(error) => AccountCollectionRowsLikeCpp::Failed {
                            reason: error.to_string(),
                        },
                    };
                    let favorite_appearance_ids = match self.login_db.query(&statements[1]).await {
                        Ok(result) => match collect_rows_like_cpp(
                            result,
                            "battlenet_item_favorite_appearances",
                            map_favorite_appearance_id_row_like_cpp,
                        ) {
                            Ok(rows) => AccountCollectionRowsLikeCpp::Loaded(rows),
                            Err(error) => AccountCollectionRowsLikeCpp::Failed {
                                reason: error.to_string(),
                            },
                        },
                        Err(error) => AccountCollectionRowsLikeCpp::Failed {
                            reason: error.to_string(),
                        },
                    };
                    AccountCollectionLoadOutcomeLikeCpp::Loaded(
                        AccountCollectionLoadedLikeCpp::ItemAppearances {
                            appearance_blocks,
                            favorite_appearance_ids,
                        },
                    )
                }
                AccountCollectionLoadRequestLikeCpp::TransmogIllusions { .. } => {
                    match self.login_db.query(&statements[0]).await {
                        Ok(result) => match collect_rows_like_cpp(
                            result,
                            "battlenet_account_transmog_illusions",
                            map_account_mask_block_row_like_cpp,
                        ) {
                            Ok(rows) => AccountCollectionLoadOutcomeLikeCpp::Loaded(
                                AccountCollectionLoadedLikeCpp::TransmogIllusions {
                                    illusion_blocks: rows,
                                },
                            ),
                            Err(error) => AccountCollectionLoadOutcomeLikeCpp::Failed {
                                reason: error.to_string(),
                            },
                        },
                        Err(error) => AccountCollectionLoadOutcomeLikeCpp::Failed {
                            reason: error.to_string(),
                        },
                    }
                }
            }
        })
    }

    fn load_login_admission_like_cpp<'a>(
        &'a self,
        request: PlayerLoginAdmissionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAdmissionLoadOutcomeLikeCpp> {
        Box::pin(async move {
            let statement = player_login_admission_load_statement_like_cpp(request);
            let result = match self.character_db.query(&statement).await {
                Ok(result) => result,
                Err(error) => {
                    return PlayerLoginAdmissionLoadOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };

            let loaded: anyhow::Result<PlayerLoginAdmissionLoadedLikeCpp> = match request {
                PlayerLoginAdmissionLoadRequestLikeCpp::BattlegroundLocation { .. } => {
                    if result.is_empty() {
                        Ok(PlayerLoginAdmissionLoadedLikeCpp::BattlegroundLocation(
                            None,
                        ))
                    } else {
                        result
                            .native_row_like_cpp()
                            .and_then(|fields| map_battleground_location_row_like_cpp(&fields))
                            .map(|row| {
                                PlayerLoginAdmissionLoadedLikeCpp::BattlegroundLocation(Some(row))
                            })
                    }
                }
                PlayerLoginAdmissionLoadRequestLikeCpp::HomebindLocation { .. } => {
                    if result.is_empty() {
                        Ok(PlayerLoginAdmissionLoadedLikeCpp::HomebindLocation(None))
                    } else {
                        result
                            .native_row_like_cpp()
                            .and_then(|fields| map_homebind_location_row_like_cpp(&fields))
                            .map(|row| {
                                PlayerLoginAdmissionLoadedLikeCpp::HomebindLocation(Some(row))
                            })
                    }
                }
                PlayerLoginAdmissionLoadRequestLikeCpp::GuildMembership { .. } => {
                    collect_rows_like_cpp(result, "guild_member", map_guild_membership_row_like_cpp)
                        .map(PlayerLoginAdmissionLoadedLikeCpp::GuildMembership)
                }
            };
            match loaded {
                Ok(loaded) => PlayerLoginAdmissionLoadOutcomeLikeCpp::Loaded(loaded),
                Err(error) => PlayerLoginAdmissionLoadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_login_auxiliary_like_cpp<'a>(
        &'a self,
        request: PlayerLoginAuxiliaryLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAuxiliaryLoadOutcomeLikeCpp> {
        Box::pin(async move {
            let statement = player_login_auxiliary_load_statement_like_cpp(request);
            let result = match self.character_db.query(&statement).await {
                Ok(result) => result,
                Err(error) => {
                    return PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };

            let loaded: anyhow::Result<PlayerLoginAuxiliaryLoadedLikeCpp> = match request {
                PlayerLoginAuxiliaryLoadRequestLikeCpp::Mail { .. } => {
                    collect_rows_like_cpp(result, "mail", map_mail_row_like_cpp)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::Mail)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::Customizations { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_customizations",
                        map_customization_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::Customizations)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::DeclinedNames { .. } => {
                    if result.is_empty() {
                        Ok(PlayerLoginAuxiliaryLoadedLikeCpp::DeclinedNames(None))
                    } else {
                        result
                            .native_row_like_cpp()
                            .and_then(|row| map_declined_names_row_like_cpp(&row))
                            .map(|row| PlayerLoginAuxiliaryLoadedLikeCpp::DeclinedNames(Some(row)))
                    }
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::AchievementData { .. } => {
                    collect_achievement_data_rows_like_cpp(result)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::AchievementData)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::InstanceTimeRestrictions { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "account_instance_times",
                        map_instance_time_restriction_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::InstanceTimeRestrictions)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::SpellCooldowns { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_spell_cooldown",
                        map_spell_cooldown_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::SpellCooldowns)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::SpellCharges { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_spell_charges",
                        map_spell_charge_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::SpellCharges)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::TraitEntries { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_trait_entry",
                        map_trait_entry_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::TraitEntries)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::TraitConfigs { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_trait_config",
                        map_trait_config_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::TraitConfigs)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::PetStable { .. } => {
                    collect_rows_like_cpp(result, "character_pet", map_pet_stable_row_like_cpp)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::PetStable)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::PetAuras { .. } => {
                    collect_rows_like_cpp(result, "pet_aura", map_pet_aura_row_like_cpp)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::PetAuras)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::PetAuraEffects { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "pet_aura_effect",
                        map_pet_aura_effect_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::PetAuraEffects)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::PetSpells { .. } => {
                    collect_rows_like_cpp(result, "pet_spell", map_pet_spell_row_like_cpp)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::PetSpells)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::PetSpellCooldowns { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "pet_spell_cooldown",
                        map_pet_spell_cooldown_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::PetSpellCooldowns)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::PetSpellCharges { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "pet_spell_charges",
                        map_pet_spell_charge_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::PetSpellCharges)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::PetDeclinedNames { .. } => {
                    if result.is_empty() {
                        Ok(PlayerLoginAuxiliaryLoadedLikeCpp::PetDeclinedNames(
                            Vec::new(),
                        ))
                    } else {
                        result
                            .native_row_like_cpp()
                            .and_then(|row| map_pet_declined_names_row_like_cpp(&row))
                            .map(|row| {
                                PlayerLoginAuxiliaryLoadedLikeCpp::PetDeclinedNames(vec![row])
                            })
                    }
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::GroupMembership { .. } => {
                    collect_rows_like_cpp(result, "group_member", map_group_membership_row_like_cpp)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::GroupMembership)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::EquipmentSets { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_equipmentsets",
                        map_equipment_set_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::EquipmentSets)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::TransmogOutfits { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_transmog_outfits",
                        map_transmog_outfit_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::TransmogOutfits)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::CufProfiles { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_cuf_profiles",
                        map_cuf_profile_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::CufProfiles)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::Currencies { .. } => {
                    collect_rows_like_cpp(result, "character_currency", map_currency_row_like_cpp)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::Currencies)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::Spells { .. } => {
                    collect_rows_like_cpp(result, "character_spell", map_spell_row_like_cpp)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::Spells)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::SpellFavorites { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_spell_favorite",
                        map_spell_favorite_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::SpellFavorites)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::Skills { .. } => {
                    collect_rows_like_cpp(result, "character_skills", map_skill_row_like_cpp)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::Skills)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::Talents { .. } => {
                    collect_rows_like_cpp(result, "character_talent", map_talent_row_like_cpp)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::Talents)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::Glyphs { .. } => {
                    collect_rows_like_cpp(result, "character_glyphs", map_glyph_row_like_cpp)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::Glyphs)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::ActionButtons { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_action",
                        map_action_button_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::ActionButtons)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::Reputation { .. } => collect_rows_like_cpp(
                    result,
                    "character_reputation",
                    map_reputation_row_like_cpp,
                )
                .map(PlayerLoginAuxiliaryLoadedLikeCpp::Reputation),
                PlayerLoginAuxiliaryLoadRequestLikeCpp::CharacterAuras { .. } => {
                    collect_rows_like_cpp(result, "character_aura", map_character_aura_row_like_cpp)
                        .map(PlayerLoginAuxiliaryLoadedLikeCpp::CharacterAuras)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::CharacterAuraEffects { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_aura_effect",
                        map_character_aura_effect_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::CharacterAuraEffects)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::EquipmentInventory { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_inventory",
                        map_equipment_inventory_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::EquipmentInventory)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::BagInventory { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_inventory_bag",
                        map_bag_inventory_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::BagInventory)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::VoidStorage { .. } => {
                    collect_rows_like_cpp(
                        result,
                        "character_void_storage",
                        map_void_storage_row_like_cpp,
                    )
                    .map(PlayerLoginAuxiliaryLoadedLikeCpp::VoidStorage)
                }
                PlayerLoginAuxiliaryLoadRequestLikeCpp::CorpseLocation { .. } => {
                    if result.is_empty() {
                        Ok(PlayerLoginAuxiliaryLoadedLikeCpp::CorpseLocation(None))
                    } else {
                        result
                            .native_row_like_cpp()
                            .and_then(|row| map_corpse_location_row_like_cpp(&row))
                            .map(|row| PlayerLoginAuxiliaryLoadedLikeCpp::CorpseLocation(Some(row)))
                    }
                }
            };
            match loaded {
                Ok(loaded) => PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(loaded),
                Err(error) => PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn persist_login_item_repairs_like_cpp<'a>(
        &'a self,
        request: PlayerLoginItemRepairRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let statements = player_login_item_repair_statements_like_cpp(&request);
            let rows = statements.len() as u64;
            if statements.is_empty() {
                return PersistenceOutcomeLikeCpp::Applied { rows: 0 };
            }

            let mut tx = SqlTransaction::new();
            for statement in statements {
                tx.append(statement);
            }
            match tx
                .commit_with_outcome_like_cpp(self.character_db.pool())
                .await
            {
                Ok(()) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(SqlTransactionCommitError::DefinitelyRolledBack(error)) => {
                    PersistenceOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    }
                }
                Err(SqlTransactionCommitError::CommitOutcomeUnknown(error)) => {
                    PersistenceOutcomeLikeCpp::Unknown {
                        reason: error.to_string(),
                    }
                }
            }
        })
    }

    fn reset_login_pet_talents_like_cpp<'a>(
        &'a self,
        player_guid: u64,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginPetTalentResetOutcomeLikeCpp> {
        Box::pin(async move {
            let [delete_spells, reset_specializations] =
                player_login_pet_talent_reset_statements_like_cpp(player_guid);

            let spell_delete = match self.character_db.execute(&delete_spells).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            };
            // C++ always submits this second independent write after the first;
            // do not short-circuit when spell deletion failed.
            let specialization_reset = match self.character_db.execute(&reset_specializations).await
            {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            };

            PlayerLoginPetTalentResetOutcomeLikeCpp {
                spell_delete,
                specialization_reset,
            }
        })
    }

    fn persist_pet_save_transaction_like_cpp<'a>(
        &'a self,
        request: PlayerPetSaveTransactionLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let statements = player_pet_save_statements_like_cpp(request);
            let rows = statements.len() as u64;
            let mut transaction = SqlTransaction::new();
            for statement in statements {
                transaction.append(statement);
            }

            match transaction
                .commit_with_outcome_like_cpp(self.character_db.pool())
                .await
            {
                Ok(()) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(SqlTransactionCommitError::DefinitelyRolledBack(error)) => {
                    PersistenceOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    }
                }
                Err(SqlTransactionCommitError::CommitOutcomeUnknown(error)) => {
                    PersistenceOutcomeLikeCpp::Unknown {
                        reason: error.to_string(),
                    }
                }
            }
        })
    }

    fn mark_player_online_like_cpp<'a>(
        &'a self,
        request: PlayerOnlineMarkRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let statement = player_online_mark_statement_like_cpp(request);
            match self.character_db.execute(&statement).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn save_account_collection_like_cpp<'a>(
        &'a self,
        save: AccountCollectionSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut tx = SqlTransaction::new();
            let rows = match &save {
                AccountCollectionSaveLikeCpp::Mounts(rows) => {
                    for row in rows {
                        let mut stmt = self.login_db.prepare(LoginStatements::REP_ACCOUNT_MOUNTS);
                        stmt.set_u32(0, row.bnet_account_id);
                        stmt.set_u32(1, row.mount_spell_id);
                        stmt.set_u8(2, row.flags);
                        tx.append(stmt);
                    }
                    rows.len()
                }
                AccountCollectionSaveLikeCpp::Toys(rows) => {
                    for row in rows {
                        let mut stmt = self.login_db.prepare(LoginStatements::REP_ACCOUNT_TOYS);
                        stmt.set_u32(0, row.bnet_account_id);
                        stmt.set_u32(1, row.item_id);
                        stmt.set_bool(2, row.is_favorite);
                        stmt.set_bool(3, row.has_fanfare);
                        tx.append(stmt);
                    }
                    rows.len()
                }
                AccountCollectionSaveLikeCpp::Heirlooms(rows) => {
                    for row in rows {
                        let mut stmt = self
                            .login_db
                            .prepare(LoginStatements::REP_ACCOUNT_HEIRLOOMS);
                        stmt.set_u32(0, row.bnet_account_id);
                        stmt.set_u32(1, row.item_id);
                        stmt.set_u32(2, row.flags);
                        tx.append(stmt);
                    }
                    rows.len()
                }
                AccountCollectionSaveLikeCpp::ItemAppearances {
                    bnet_account_id,
                    appearance_blocks,
                    favorite_inserts,
                    favorite_deletes,
                } => {
                    for block in appearance_blocks {
                        let mut stmt = self
                            .login_db
                            .prepare(LoginStatements::INS_BNET_ITEM_APPEARANCES);
                        stmt.set_u32(0, *bnet_account_id);
                        stmt.set_u32(1, block.block_index);
                        stmt.set_u32(2, block.mask);
                        tx.append(stmt);
                    }
                    // Inserts before deletes, as the Session built them.
                    for id in favorite_inserts {
                        let mut stmt = self
                            .login_db
                            .prepare(LoginStatements::INS_BNET_ITEM_FAVORITE_APPEARANCE);
                        stmt.set_u32(0, *bnet_account_id);
                        stmt.set_u32(1, *id);
                        tx.append(stmt);
                    }
                    for id in favorite_deletes {
                        let mut stmt = self
                            .login_db
                            .prepare(LoginStatements::DEL_BNET_ITEM_FAVORITE_APPEARANCE);
                        stmt.set_u32(0, *bnet_account_id);
                        stmt.set_u32(1, *id);
                        tx.append(stmt);
                    }
                    appearance_blocks.len() + favorite_inserts.len() + favorite_deletes.len()
                }
                AccountCollectionSaveLikeCpp::TransmogIllusions {
                    bnet_account_id,
                    illusion_blocks,
                } => {
                    for block in illusion_blocks {
                        let mut stmt = self
                            .login_db
                            .prepare(LoginStatements::INS_BNET_TRANSMOG_ILLUSIONS);
                        stmt.set_u32(0, *bnet_account_id);
                        stmt.set_u32(1, block.block_index);
                        stmt.set_u32(2, block.mask);
                        tx.append(stmt);
                    }
                    illusion_blocks.len()
                }
            };
            // Existing Rust boundary, not C++ transaction parity: #187 tracks
            // the separate collection transactions (see AccountCollectionSaveLikeCpp).
            collections::account_collection_commit_outcome_like_cpp(
                self.login_db
                    .commit_transaction_with_outcome_like_cpp(tx)
                    .await,
                rows as u64,
            )
        })
    }

    fn save_character_like_cpp<'a>(
        &'a self,
        request: PlayerCharacterSaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterSaveResultLikeCpp> {
        Box::pin(async move {
            let committed = request.committed_groups_like_cpp();
            let statements = player_character_save_statements_like_cpp(&request);
            let rows = statements.len() as u64;
            let mut tx = SqlTransaction::new();
            for statement in statements {
                tx.append(statement);
            }
            let outcome = match tx
                .commit_with_outcome_like_cpp(self.character_db.pool())
                .await
            {
                Ok(()) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(SqlTransactionCommitError::DefinitelyRolledBack(error)) => {
                    PersistenceOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    }
                }
                Err(SqlTransactionCommitError::CommitOutcomeUnknown(error)) => {
                    PersistenceOutcomeLikeCpp::Unknown {
                        reason: error.to_string(),
                    }
                }
            };
            PlayerCharacterSaveResultLikeCpp { outcome, committed }
        })
    }

    fn load_guild_bank_repair_allowance_like_cpp<'a>(
        &'a self,
        player_guid: u64,
    ) -> PersistenceFutureLikeCpp<'a, PlayerGuildBankRepairAllowanceOutcomeLikeCpp> {
        Box::pin(async move {
            load_guild_bank_repair_allowance_in_db_like_cpp(self.character_db.as_ref(), player_guid)
                .await
        })
    }

    fn persist_guild_bank_repair_like_cpp<'a>(
        &'a self,
        request: PlayerGuildBankRepairPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerGuildBankRepairPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            persist_guild_bank_repair_in_db_like_cpp(self.character_db.as_ref(), request).await
        })
    }

    fn persist_action_buttons_for_spec_like_cpp<'a>(
        &'a self,
        player_guid: u64,
        buttons: wow_persistence::PlayerActionButtonsSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            save_plan::persist_action_buttons_for_spec_in_db_like_cpp(
                self.character_db.as_ref(),
                player_guid,
                buttons,
            )
            .await
        })
    }
}

#[cfg(test)]
mod tests;
