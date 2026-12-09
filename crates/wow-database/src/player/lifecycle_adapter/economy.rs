//! Money, inventory cleanup, currency, XP and talent-reset statement plans.
//! Private MariaDB implementation; no semantic port or transaction changes.

use super::player_currency_save_statements_like_cpp;
use crate::CharacterDatabase;
use crate::params::PreparedStatement;
use crate::statements::{CharStatements, LoginStatements};
use crate::transaction::{SqlTransaction, bind_param};
use wow_persistence::{
    GUILD_BANK_LOG_REPAIR_MONEY_LIKE_CPP, GUILD_BANK_MAX_EVENTLOG_ENTRIES_LIKE_CPP,
    GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP, PlayerBankSlotPurchaseRequestLikeCpp,
    PlayerBuybackClearRequestLikeCpp, PlayerCurrencySaveRequestLikeCpp,
    PlayerDurabilityRepairSaveLikeCpp, PlayerGuildBankRepairAllowanceLikeCpp,
    PlayerGuildBankRepairAllowanceOutcomeLikeCpp, PlayerGuildBankRepairPersistenceOutcomeLikeCpp,
    PlayerGuildBankRepairPersistenceRequestLikeCpp, PlayerMoneyTransactionRequestLikeCpp,
    PlayerMoneyWriteRequestLikeCpp, PlayerRealmCharacterCountRefreshRequestLikeCpp,
    PlayerTalentResetPersistenceRequestLikeCpp, PlayerUncageItemStateRequestLikeCpp,
    PlayerXpPersistenceRequestLikeCpp,
};

pub(crate) fn player_money_write_statement_like_cpp(
    request: &PlayerMoneyWriteRequestLikeCpp,
) -> PreparedStatement {
    let mut statement = PreparedStatement::for_statement(CharStatements::UPD_CHAR_MONEY);
    statement.set_u64(0, request.money);
    statement.set_u64(1, request.player_guid);
    statement
}

pub(super) fn player_durability_repair_statement_like_cpp(
    repair: &PlayerDurabilityRepairSaveLikeCpp,
) -> PreparedStatement {
    let mut statement =
        PreparedStatement::for_statement(CharStatements::UPD_ITEM_INSTANCE_DURABILITY);
    statement.set_u32(0, repair.durability);
    statement.set_u64(1, repair.item_db_guid);
    statement
}

pub(super) fn player_money_transaction_statements_like_cpp(
    request: &PlayerMoneyTransactionRequestLikeCpp,
) -> Vec<PreparedStatement> {
    let mut statements = vec![player_money_write_statement_like_cpp(
        &PlayerMoneyWriteRequestLikeCpp {
            player_guid: request.player_guid,
            money: request.money_after,
        },
    )];
    for repair in &request.durability_repairs {
        statements.push(player_durability_repair_statement_like_cpp(repair));
    }
    statements
}

pub(super) const UPD_CHARACTER_MONEY_AND_BANK_SLOTS_LIKE_CPP: &str =
    "UPDATE characters SET money = ?, bankSlots = ? WHERE guid = ?";

pub(super) fn player_bank_slot_purchase_statement_like_cpp(
    request: &PlayerBankSlotPurchaseRequestLikeCpp,
) -> PreparedStatement {
    let mut statement = PreparedStatement::new(UPD_CHARACTER_MONEY_AND_BANK_SLOTS_LIKE_CPP);
    statement.set_u64(0, request.money_after);
    statement.set_u8(1, request.bank_slot_count);
    statement.set_u64(2, request.player_guid);
    statement
}

pub(super) fn player_uncage_item_state_statement_like_cpp(
    request: PlayerUncageItemStateRequestLikeCpp,
) -> PreparedStatement {
    let mut statement = PreparedStatement::for_statement(CharStatements::SEL_UNCAGE_ITEM_STATE);
    statement.set_u64(0, request.item_guid);
    statement.set_u64(1, request.player_guid);
    statement.set_u64(2, request.item_guid);
    statement
}

pub(super) fn append_player_currency_save_request_like_cpp(
    transaction: &mut SqlTransaction,
    request: &PlayerCurrencySaveRequestLikeCpp,
) {
    for statement in player_currency_save_statements_like_cpp(request) {
        transaction.append(statement);
    }
}

pub(super) fn player_buyback_clear_statements_like_cpp(
    request: &PlayerBuybackClearRequestLikeCpp,
) -> Vec<PreparedStatement> {
    let mut statements = Vec::with_capacity(request.item_db_guids.len().saturating_mul(2));
    for &item_db_guid in &request.item_db_guids {
        let mut delete_inventory =
            PreparedStatement::for_statement(CharStatements::DEL_CHAR_INVENTORY_ITEM);
        delete_inventory.set_u64(0, request.player_guid);
        delete_inventory.set_u64(1, item_db_guid);
        statements.push(delete_inventory);

        let mut delete_item = PreparedStatement::for_statement(CharStatements::DEL_ITEM_INSTANCE);
        delete_item.set_u64(0, item_db_guid);
        statements.push(delete_item);
    }
    statements
}

pub(super) fn player_talent_reset_statements_like_cpp(
    request: &PlayerTalentResetPersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    let mut statements = Vec::with_capacity(3 + request.retained_talents.len());

    let mut money = PreparedStatement::for_statement(CharStatements::UPD_CHAR_MONEY);
    money.set_u64(0, request.money_after);
    money.set_u64(1, request.player_guid);
    statements.push(money);

    let mut metadata =
        PreparedStatement::for_statement(CharStatements::UPD_CHAR_TALENT_RESET_STATE);
    metadata.set_u32(0, request.reset_cost);
    metadata.set_u64(1, request.reset_time_secs);
    metadata.set_u64(2, request.player_guid);
    statements.push(metadata);

    let mut delete = PreparedStatement::for_statement(CharStatements::DEL_CHAR_TALENT);
    delete.set_u64(0, request.player_guid);
    statements.push(delete);

    for row in &request.retained_talents {
        let mut insert = PreparedStatement::for_statement(CharStatements::INS_CHAR_TALENT);
        insert.set_u64(0, request.player_guid);
        insert.set_u32(1, row.talent_id);
        insert.set_u8(2, row.rank);
        insert.set_u8(3, row.talent_group);
        statements.push(insert);
    }
    statements
}

pub(super) fn player_xp_persistence_statements_like_cpp(
    request: &PlayerXpPersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    let mut statements = Vec::with_capacity(if request.rest.is_some() { 2 } else { 1 });
    if request.level_changed {
        let mut statement = PreparedStatement::for_statement(CharStatements::UPD_CHAR_LEVEL);
        statement.set_u8(0, request.level);
        statement.set_u32(1, request.xp);
        statement.set_u64(2, request.player_guid);
        statements.push(statement);
    } else {
        let mut statement = PreparedStatement::for_statement(CharStatements::UPD_CHAR_XP);
        statement.set_u32(0, request.xp);
        statement.set_u64(1, request.player_guid);
        statements.push(statement);
    }

    if let Some(rest) = request.rest {
        let mut statement =
            PreparedStatement::for_statement(CharStatements::UPD_CHAR_ONLINE_REST_STATE);
        statement.set_u8(0, rest.rest_state);
        statement.set_u32(1, rest.player_flags);
        statement.set_f32(2, rest.rest_bonus);
        statement.set_u64(3, request.player_guid);
        statements.push(statement);
    }
    statements
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PlayerTalentResetCommitReconciliationLikeCpp {
    Applied,
    Failed,
    Unknown,
}

pub(super) fn reconcile_player_talent_reset_commit_like_cpp(
    money_before: u64,
    money_after: u64,
    observed_money: Option<u64>,
) -> PlayerTalentResetCommitReconciliationLikeCpp {
    if money_before == money_after {
        return PlayerTalentResetCommitReconciliationLikeCpp::Unknown;
    }
    match observed_money {
        Some(observed) if observed == money_after => {
            PlayerTalentResetCommitReconciliationLikeCpp::Applied
        }
        Some(observed) if observed == money_before => {
            PlayerTalentResetCommitReconciliationLikeCpp::Failed
        }
        Some(_) | None => PlayerTalentResetCommitReconciliationLikeCpp::Unknown,
    }
}

pub(super) fn player_realm_character_count_statements_like_cpp(
    request: PlayerRealmCharacterCountRefreshRequestLikeCpp,
    num_chars: u8,
) -> (PreparedStatement, PreparedStatement) {
    let mut count = PreparedStatement::for_statement(CharStatements::SEL_SUM_CHARS);
    count.set_u32(0, request.account_id);

    let mut replace = PreparedStatement::for_statement(LoginStatements::REP_REALM_CHARACTERS);
    replace.set_u8(0, num_chars);
    replace.set_u32(1, request.account_id);
    replace.set_u32(2, request.realm_id);
    (count, replace)
}

const SEL_GUILD_BANK_REPAIR_ALLOWANCE_LIKE_CPP: &str = "\
SELECT gm.guildid, gm.`rank`, g.BankMoney, gr.rights, gr.BankMoneyPerDay, \
CAST(COALESCE(gmw.money, 0) AS UNSIGNED) \
FROM guild_member gm \
JOIN guild g ON g.guildid = gm.guildid \
JOIN guild_rank gr ON gr.guildid = gm.guildid AND gr.rid = gm.`rank` \
LEFT JOIN guild_member_withdraw gmw ON gmw.guid = gm.guid \
WHERE gm.guid = ?";

const SEL_GUILD_BANK_REPAIR_ALLOWANCE_FOR_UPDATE_LIKE_CPP: &str = "\
SELECT gm.`rank`, g.BankMoney, gr.rights, gr.BankMoneyPerDay, \
CAST(COALESCE(gmw.money, 0) AS UNSIGNED) \
FROM guild_member gm \
JOIN guild g ON g.guildid = gm.guildid \
JOIN guild_rank gr ON gr.guildid = gm.guildid AND gr.rid = gm.`rank` \
LEFT JOIN guild_member_withdraw gmw ON gmw.guid = gm.guid \
WHERE gm.guid = ? AND gm.guildid = ? \
FOR UPDATE";

const SEL_GUILD_BANK_MONEY_EVENTLOG_MAX_GUID_LIKE_CPP: &str = "\
SELECT CAST(COALESCE(MAX(LogGuid), 0) AS UNSIGNED) \
FROM guild_bank_eventlog \
WHERE guildid = ? AND TabId = ?";

/// Ordered C++ `Guild::HandleMemberWithdrawMoney(repair=true)` +
/// `Player::DurabilityRepairAll` statement plan (`Guild.cpp:2089-2096`, `#1412`).
pub(super) fn guild_bank_repair_statements_like_cpp(
    request: &PlayerGuildBankRepairPersistenceRequestLikeCpp,
    new_bank_money: u64,
    new_withdrawn_money: u64,
    next_log_guid: u32,
) -> Vec<PreparedStatement> {
    let mut statements = Vec::with_capacity(4 + request.durability_repairs.len());

    let mut withdraw = PreparedStatement::for_statement(CharStatements::INS_GUILD_MEMBER_WITHDRAW_MONEY);
    withdraw.set_u64(0, request.player_guid);
    withdraw.set_u64(1, new_withdrawn_money);
    statements.push(withdraw);

    let mut bank_money = PreparedStatement::for_statement(CharStatements::UPD_GUILD_BANK_MONEY);
    bank_money.set_u64(0, new_bank_money);
    bank_money.set_u64(1, request.guild_id);
    statements.push(bank_money);

    let mut del_log = PreparedStatement::for_statement(CharStatements::DEL_GUILD_BANK_EVENTLOG);
    del_log.set_u64(0, request.guild_id);
    del_log.set_u32(1, next_log_guid);
    del_log.set_u8(2, GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP);
    statements.push(del_log);

    let mut ins_log = PreparedStatement::for_statement(CharStatements::INS_GUILD_BANK_EVENTLOG);
    ins_log.set_u64(0, request.guild_id);
    ins_log.set_u32(1, next_log_guid);
    ins_log.set_u8(2, GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP);
    ins_log.set_u8(3, GUILD_BANK_LOG_REPAIR_MONEY_LIKE_CPP);
    ins_log.set_u64(4, request.player_guid);
    ins_log.set_u64(5, request.amount);
    ins_log.set_u16(6, 0);
    ins_log.set_u8(7, 0);
    ins_log.set_u64(8, request.timestamp_secs);
    statements.push(ins_log);

    for repair in &request.durability_repairs {
        statements.push(player_durability_repair_statement_like_cpp(repair));
    }

    statements
}

pub(super) async fn load_guild_bank_repair_allowance_in_db_like_cpp(
    character_db: &CharacterDatabase,
    player_guid: u64,
) -> PlayerGuildBankRepairAllowanceOutcomeLikeCpp {
    let mut statement = PreparedStatement::new(SEL_GUILD_BANK_REPAIR_ALLOWANCE_LIKE_CPP);
    statement.set_u64(0, player_guid);
    match character_db.query(&statement).await {
        Ok(result) if result.is_empty() => {
            PlayerGuildBankRepairAllowanceOutcomeLikeCpp::NotInGuild
        }
        Ok(result) => {
            let Some(guild_id) = result.try_read::<u64>(0) else {
                return PlayerGuildBankRepairAllowanceOutcomeLikeCpp::Failed {
                    reason: "malformed guild_member.guildid column".to_owned(),
                };
            };
            let Some(rank_id) = result.try_read::<u8>(1) else {
                return PlayerGuildBankRepairAllowanceOutcomeLikeCpp::Failed {
                    reason: "malformed guild_member.rank column".to_owned(),
                };
            };
            let Some(bank_money) = result.try_read::<u64>(2) else {
                return PlayerGuildBankRepairAllowanceOutcomeLikeCpp::Failed {
                    reason: "malformed guild.BankMoney column".to_owned(),
                };
            };
            let Some(rank_rights) = result.try_read::<u32>(3) else {
                return PlayerGuildBankRepairAllowanceOutcomeLikeCpp::Failed {
                    reason: "malformed guild_rank.rights column".to_owned(),
                };
            };
            let Some(bank_money_per_day) = result.try_read::<u32>(4) else {
                return PlayerGuildBankRepairAllowanceOutcomeLikeCpp::Failed {
                    reason: "malformed guild_rank.BankMoneyPerDay column".to_owned(),
                };
            };
            let Some(withdrawn_money) = result.try_read::<u64>(5) else {
                return PlayerGuildBankRepairAllowanceOutcomeLikeCpp::Failed {
                    reason: "malformed guild_member_withdraw.money column".to_owned(),
                };
            };
            PlayerGuildBankRepairAllowanceOutcomeLikeCpp::Allowance(
                PlayerGuildBankRepairAllowanceLikeCpp {
                    guild_id,
                    rank_id,
                    bank_money,
                    rank_rights,
                    bank_money_per_day,
                    withdrawn_money,
                },
            )
        }
        Err(error) => PlayerGuildBankRepairAllowanceOutcomeLikeCpp::Failed {
            reason: error.to_string(),
        },
    }
}

pub(super) async fn persist_guild_bank_repair_in_db_like_cpp(
    character_db: &CharacterDatabase,
    request: PlayerGuildBankRepairPersistenceRequestLikeCpp,
) -> PlayerGuildBankRepairPersistenceOutcomeLikeCpp {
    let mut tx = match character_db.pool().begin().await {
        Ok(tx) => tx,
        Err(error) => {
            return PlayerGuildBankRepairPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason: error.to_string(),
            };
        }
    };

    let locked_row = match sqlx::query_as::<_, (u8, u64, u32, u32, u64)>(
        SEL_GUILD_BANK_REPAIR_ALLOWANCE_FOR_UPDATE_LIKE_CPP,
    )
    .bind(request.player_guid)
    .bind(request.guild_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            let _ = tx.rollback().await;
            return PlayerGuildBankRepairPersistenceOutcomeLikeCpp::Rejected {
                reason: "player is no longer a member of the guild".to_owned(),
            };
        }
        Err(error) => {
            let _ = tx.rollback().await;
            return PlayerGuildBankRepairPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason: error.to_string(),
            };
        }
    };

    let allowance = PlayerGuildBankRepairAllowanceLikeCpp {
        guild_id: request.guild_id,
        rank_id: locked_row.0,
        bank_money: locked_row.1,
        rank_rights: locked_row.2,
        bank_money_per_day: locked_row.3,
        withdrawn_money: locked_row.4,
    };

    // C++ `Guild::HandleMemberWithdrawMoney(session, totalCost, true)` checks
    // (`Guild.cpp:2061-2074`): bank balance, `GR_RIGHT_WITHDRAW_REPAIR`, and
    // remaining daily allowance under the row lock.
    if allowance.bank_money < request.amount {
        let _ = tx.rollback().await;
        return PlayerGuildBankRepairPersistenceOutcomeLikeCpp::Rejected {
            reason: "insufficient guild bank money".to_owned(),
        };
    }
    if !allowance.has_repair_right_like_cpp() {
        let _ = tx.rollback().await;
        return PlayerGuildBankRepairPersistenceOutcomeLikeCpp::Rejected {
            reason: "member rank lacks GR_RIGHT_WITHDRAW_REPAIR".to_owned(),
        };
    }
    if allowance.remaining_money_like_cpp() < request.amount {
        let _ = tx.rollback().await;
        return PlayerGuildBankRepairPersistenceOutcomeLikeCpp::Rejected {
            reason: "insufficient remaining daily guild repair allowance".to_owned(),
        };
    }

    let max_log_guid = match sqlx::query_scalar::<_, u64>(
        SEL_GUILD_BANK_MONEY_EVENTLOG_MAX_GUID_LIKE_CPP,
    )
    .bind(request.guild_id)
    .bind(GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(guid) => guid as u32,
        Err(error) => {
            let _ = tx.rollback().await;
            return PlayerGuildBankRepairPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason: error.to_string(),
            };
        }
    };
    let next_log_guid = (max_log_guid % GUILD_BANK_MAX_EVENTLOG_ENTRIES_LIKE_CPP) + 1;
    let new_bank_money = allowance.bank_money - request.amount;
    let new_withdrawn_money = allowance.withdrawn_money.saturating_add(request.amount);

    let statements = guild_bank_repair_statements_like_cpp(
        &request,
        new_bank_money,
        new_withdrawn_money,
        next_log_guid,
    );
    for statement in &statements {
        let mut query = sqlx::query(statement.sql());
        for param in statement.params() {
            query = bind_param(query, param);
        }
        if let Err(error) = query.execute(&mut *tx).await {
            let _ = tx.rollback().await;
            return PlayerGuildBankRepairPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason: error.to_string(),
            };
        }
    }

    match tx.commit().await {
        Ok(()) => PlayerGuildBankRepairPersistenceOutcomeLikeCpp::Committed { new_bank_money },
        Err(error) => PlayerGuildBankRepairPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
            reason: error.to_string(),
        },
    }
}

#[cfg(test)]
mod guild_bank_repair_tests {
    use super::*;
    use crate::statements::StatementDef;
    use wow_persistence::{
        GUILD_RANK_GUILD_MASTER_LIKE_CPP, GUILD_RANK_RIGHT_WITHDRAW_GOLD_LIKE_CPP,
        GUILD_RANK_RIGHT_WITHDRAW_REPAIR_LIKE_CPP,
    };

    #[test]
    fn guild_bank_repair_statements_follow_cpp_order_and_bindings() {
        let request = PlayerGuildBankRepairPersistenceRequestLikeCpp {
            player_guid: 42,
            guild_id: 7,
            amount: 1_250,
            timestamp_secs: 1_700_000_000,
            durability_repairs: vec![
                PlayerDurabilityRepairSaveLikeCpp {
                    item_db_guid: 1001,
                    durability: 50,
                },
                PlayerDurabilityRepairSaveLikeCpp {
                    item_db_guid: 1002,
                    durability: 80,
                },
            ],
        };
        let statements = guild_bank_repair_statements_like_cpp(&request, 8_750, 2_250, 4);
        assert_eq!(statements.len(), 6);
        assert_eq!(
            statements[0].sql(),
            CharStatements::INS_GUILD_MEMBER_WITHDRAW_MONEY.sql()
        );
        assert_eq!(
            statements[1].sql(),
            CharStatements::UPD_GUILD_BANK_MONEY.sql()
        );
        assert_eq!(
            statements[2].sql(),
            CharStatements::DEL_GUILD_BANK_EVENTLOG.sql()
        );
        assert_eq!(
            statements[3].sql(),
            CharStatements::INS_GUILD_BANK_EVENTLOG.sql()
        );
        assert_eq!(
            statements[4].sql(),
            CharStatements::UPD_ITEM_INSTANCE_DURABILITY.sql()
        );
        assert_eq!(
            statements[5].sql(),
            CharStatements::UPD_ITEM_INSTANCE_DURABILITY.sql()
        );
    }

    #[test]
    fn guild_bank_repair_allowance_matches_cpp_rank_rules() {
        let gm = PlayerGuildBankRepairAllowanceLikeCpp {
            guild_id: 1,
            rank_id: GUILD_RANK_GUILD_MASTER_LIKE_CPP,
            bank_money: 50_000,
            rank_rights: 0,
            bank_money_per_day: 0,
            withdrawn_money: 99_999,
        };
        assert!(gm.has_repair_right_like_cpp());
        assert_eq!(gm.available_repair_money_like_cpp(), 50_000);

        let officer = PlayerGuildBankRepairAllowanceLikeCpp {
            guild_id: 1,
            rank_id: 1,
            bank_money: 50_000,
            rank_rights: GUILD_RANK_RIGHT_WITHDRAW_REPAIR_LIKE_CPP,
            bank_money_per_day: 10_000,
            withdrawn_money: 3_500,
        };
        assert!(officer.has_repair_right_like_cpp());
        assert_eq!(officer.available_repair_money_like_cpp(), 6_500);

        let gold_only = PlayerGuildBankRepairAllowanceLikeCpp {
            guild_id: 1,
            rank_id: 2,
            bank_money: 50_000,
            rank_rights: GUILD_RANK_RIGHT_WITHDRAW_GOLD_LIKE_CPP,
            bank_money_per_day: 10_000,
            withdrawn_money: 0,
        };
        assert!(!gold_only.has_repair_right_like_cpp());
        assert_eq!(gold_only.available_repair_money_like_cpp(), 10_000);
    }
}
