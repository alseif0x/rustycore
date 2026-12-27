// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB adapter for the durable Guild lifecycle (Part-2 P2.1c / #48).
//!
//! Uses exact C++ `CharStatements`: `INS_GUILD`, `DEL_GUILD`, `INS_GUILD_MEMBER`,
//! `DEL_GUILD_MEMBER`, `DEL_GUILD_MEMBERS`, `INS_GUILD_RANK`, `DEL_GUILD_RANK`,
//! `DEL_GUILD_RANKS`, `INS_GUILD_BANK_RIGHT`, `DEL_GUILD_BANK_RIGHTS`,
//! `DEL_GUILD_BANK_RIGHTS_FOR_RANK`, `DEL_GUILD_BANK_TABS`, `DEL_GUILD_BANK_ITEMS`,
//! `INS_GUILD_EVENTLOG`, `DEL_GUILD_EVENTLOG`, `DEL_GUILD_EVENTLOGS`,
//! `DEL_GUILD_BANK_EVENTLOGS`, `UPD_GUILD_MEMBER_PNOTE`, `UPD_GUILD_MEMBER_OFFNOTE`,
//! `UPD_GUILD_MEMBER_RANK`, `UPD_GUILD_MOTD`, `UPD_GUILD_INFO`, `UPD_GUILD_LEADER`,
//! `UPD_GUILD_RANK_ORDER`, `UPD_GUILD_RANK_NAME`, `UPD_GUILD_RANK_RIGHTS`,
//! `UPD_GUILD_RANK_BANK_MONEY`, `UPD_GUILD_EMBLEM_INFO`.

use std::sync::Arc;

use sqlx::Row;
use wow_persistence::{
    BuyGuildPetitionPersistRequestLikeCpp, GuildBankEventLogPersistRowLikeCpp,
    GuildCreatePersistRequestLikeCpp, GuildEventLogPersistRowLikeCpp,
    GuildPersistenceOutcomeLikeCpp, GuildPersistencePortLikeCpp, GuildRankPersistRowLikeCpp,
    LoadedGuildBankEventLogRowLikeCpp, LoadedGuildBankItemRowLikeCpp,
    LoadedGuildBankRightRowLikeCpp, LoadedGuildBankTabRowLikeCpp, LoadedGuildEventLogRowLikeCpp,
    LoadedGuildMemberRowLikeCpp, LoadedGuildMemberWithdrawRowLikeCpp, LoadedGuildRankRowLikeCpp,
    LoadedGuildRowLikeCpp, LoadedGuildSnapshotLikeCpp, LoadedPetitionSnapshotLikeCpp,
    PersistenceFutureLikeCpp, SaveGuildEmblemPersistRequestLikeCpp,
    TurnInGuildPetitionPersistRequestLikeCpp,
};

use crate::{
    CharStatements, CharacterDatabase, PreparedStatement, SqlTransaction, SqlTransactionCommitError,
};

const LOAD_GUILDS_SQL: &str = "SELECT CAST(guildid AS UNSIGNED), name, CAST(leaderguid AS UNSIGNED), \
     CAST(EmblemStyle AS SIGNED), CAST(EmblemColor AS SIGNED), CAST(BorderStyle AS SIGNED), \
     CAST(BorderColor AS SIGNED), CAST(BackgroundColor AS SIGNED), info, motd, \
     CAST(createdate AS UNSIGNED), CAST(BankMoney AS UNSIGNED) \
     FROM guild ORDER BY guildid ASC";

const LOAD_GUILD_RANKS_SQL: &str = "SELECT CAST(guildid AS UNSIGNED), CAST(rid AS UNSIGNED), CAST(RankOrder AS UNSIGNED), \
     rname, CAST(rights AS UNSIGNED), CAST(BankMoneyPerDay AS UNSIGNED) \
     FROM guild_rank ORDER BY guildid ASC, RankOrder ASC, rid ASC";

const LOAD_GUILD_MEMBERS_SQL: &str = "SELECT CAST(gm.guildid AS UNSIGNED), CAST(gm.guid AS UNSIGNED), CAST(gm.`rank` AS UNSIGNED), \
     gm.pnote, gm.offnote, COALESCE(c.name, ''), CAST(COALESCE(c.level, 1) AS UNSIGNED), \
     CAST(COALESCE(c.race, 1) AS UNSIGNED), CAST(COALESCE(c.class, 1) AS UNSIGNED), \
     CAST(COALESCE(c.gender, 0) AS UNSIGNED), CAST(COALESCE(c.zone, 0) AS UNSIGNED), \
     CAST(COALESCE(c.account, 0) AS UNSIGNED), CAST(COALESCE(c.logout_time, 0) AS UNSIGNED) \
     FROM guild_member gm \
     LEFT JOIN characters c ON c.guid = gm.guid \
     ORDER BY gm.guildid ASC, gm.guid ASC";

const LOAD_GUILD_BANK_RIGHTS_SQL: &str = "SELECT CAST(guildid AS UNSIGNED), CAST(TabId AS UNSIGNED), CAST(rid AS UNSIGNED), \
     CAST(gbright AS SIGNED), CAST(SlotPerDay AS SIGNED) \
     FROM guild_bank_right ORDER BY guildid ASC, TabId ASC, rid ASC";

const LOAD_GUILD_EVENTLOGS_SQL: &str = "SELECT CAST(guildid AS UNSIGNED), CAST(LogGuid AS UNSIGNED), CAST(EventType AS UNSIGNED), \
     CAST(PlayerGuid1 AS UNSIGNED), CAST(PlayerGuid2 AS UNSIGNED), CAST(NewRank AS UNSIGNED), \
     CAST(TimeStamp AS UNSIGNED) \
     FROM guild_eventlog ORDER BY guildid ASC, TimeStamp ASC, LogGuid ASC";

const LOAD_GUILD_BANK_TABS_SQL: &str = "SELECT CAST(guildid AS UNSIGNED), CAST(TabId AS UNSIGNED), TabName, TabIcon, \
     COALESCE(TabText, '') \
     FROM guild_bank_tab ORDER BY guildid ASC, TabId ASC";

const LOAD_GUILD_BANK_ITEMS_SQL: &str = "SELECT CAST(gbi.guildid AS UNSIGNED), CAST(gbi.TabId AS UNSIGNED), CAST(gbi.SlotId AS UNSIGNED), \
     CAST(gbi.item_guid AS UNSIGNED), CAST(COALESCE(ii.itemEntry, 0) AS UNSIGNED), \
     CAST(COALESCE(ii.count, 1) AS UNSIGNED) \
     FROM guild_bank_item gbi \
     LEFT JOIN item_instance ii ON ii.guid = gbi.item_guid \
     ORDER BY gbi.guildid ASC, gbi.TabId ASC, gbi.SlotId ASC";

const LOAD_GUILD_BANK_EVENTLOGS_SQL: &str = "SELECT CAST(guildid AS UNSIGNED), CAST(LogGuid AS UNSIGNED), CAST(TabId AS UNSIGNED), \
     CAST(EventType AS UNSIGNED), CAST(PlayerGuid AS UNSIGNED), CAST(ItemOrMoney AS UNSIGNED), \
     CAST(ItemStackCount AS UNSIGNED), CAST(DestTabId AS UNSIGNED), CAST(TimeStamp AS UNSIGNED) \
     FROM guild_bank_eventlog ORDER BY guildid ASC, TabId ASC, TimeStamp ASC, LogGuid ASC";

const LOAD_GUILD_MEMBER_WITHDRAW_SQL: &str = "SELECT CAST(guid AS UNSIGNED), CAST(tab0 AS UNSIGNED), CAST(tab1 AS UNSIGNED), \
     CAST(tab2 AS UNSIGNED), CAST(tab3 AS UNSIGNED), CAST(tab4 AS UNSIGNED), \
     CAST(tab5 AS UNSIGNED), CAST(tab6 AS UNSIGNED), CAST(tab7 AS UNSIGNED), \
     CAST(money AS UNSIGNED) \
     FROM guild_member_withdraw ORDER BY guid ASC";

fn push_bank_event_log(
    out: &mut Vec<PreparedStatement>,
    guild_id: u64,
    ev: Option<GuildBankEventLogPersistRowLikeCpp>,
) {
    let Some(ev) = ev else {
        return;
    };
    out.push(stmt(CharStatements::DEL_GUILD_BANK_EVENTLOG, |s| {
        s.set_u64(0, guild_id);
        s.set_u32(1, ev.log_guid);
        s.set_u8(2, ev.tab_id);
    }));
    out.push(stmt(CharStatements::INS_GUILD_BANK_EVENTLOG, |s| {
        s.set_u64(0, guild_id);
        s.set_u32(1, ev.log_guid);
        s.set_u8(2, ev.tab_id);
        s.set_u8(3, ev.event_type);
        s.set_u64(4, ev.player_guid_low);
        s.set_u64(5, ev.item_or_money);
        s.set_u16(6, ev.item_stack_count);
        s.set_u8(7, ev.dest_tab_id);
        s.set_i64(8, ev.timestamp as i64);
    }));
}

pub(crate) fn stmt(
    kind: CharStatements,
    bind: impl FnOnce(&mut PreparedStatement),
) -> PreparedStatement {
    let mut s = PreparedStatement::for_statement(kind);
    bind(&mut s);
    s
}

pub(crate) fn push_event_log(
    out: &mut Vec<PreparedStatement>,
    guild_id: u64,
    ev: Option<GuildEventLogPersistRowLikeCpp>,
) {
    let Some(ev) = ev else {
        return;
    };
    out.push(stmt(CharStatements::DEL_GUILD_EVENTLOG, |s| {
        s.set_u64(0, guild_id);
        s.set_u32(1, ev.log_guid);
    }));
    out.push(stmt(CharStatements::INS_GUILD_EVENTLOG, |s| {
        s.set_u64(0, guild_id);
        s.set_u32(1, ev.log_guid);
        s.set_u8(2, ev.event_type);
        s.set_u64(3, ev.player_guid_1_low);
        s.set_u64(4, ev.player_guid_2_low);
        s.set_u8(5, ev.new_rank);
        s.set_u64(6, ev.timestamp);
    }));
}

pub(crate) fn push_rank_and_bank_rights(
    out: &mut Vec<PreparedStatement>,
    guild_id: u64,
    rank: &GuildRankPersistRowLikeCpp,
) {
    out.push(stmt(CharStatements::INS_GUILD_RANK, |s| {
        s.set_u64(0, guild_id);
        s.set_u8(1, rank.rank_id);
        s.set_u8(2, rank.rank_order);
        s.set_string(3, &rank.name);
        s.set_u32(4, rank.rights);
        s.set_u32(5, rank.bank_money_per_day);
    }));
    for (tab_id, &(gbright, slots_per_day)) in rank.tab_rights.iter().enumerate() {
        out.push(stmt(CharStatements::INS_GUILD_BANK_RIGHT, |s| {
            s.set_u64(0, guild_id);
            s.set_u8(1, tab_id as u8);
            s.set_u8(2, rank.rank_id);
            s.set_i8(3, gbright);
            s.set_i32(4, slots_per_day as i32);
        }));
    }
}

pub(crate) fn get_u64(row: &sqlx::mysql::MySqlRow, idx: usize) -> u64 {
    row.try_get::<u64, _>(idx)
        .or_else(|_| row.try_get::<i64, _>(idx).map(|v| v.max(0) as u64))
        .unwrap_or(0)
}

pub(crate) fn get_string(row: &sqlx::mysql::MySqlRow, idx: usize) -> String {
    row.try_get::<String, _>(idx)
        .or_else(|_| {
            row.try_get::<Vec<u8>, _>(idx)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        })
        .unwrap_or_default()
}

fn get_i32(row: &sqlx::mysql::MySqlRow, idx: usize) -> i32 {
    row.try_get::<i32, _>(idx)
        .or_else(|_| row.try_get::<i64, _>(idx).map(|v| v as i32))
        .or_else(|_| row.try_get::<u64, _>(idx).map(|v| v as i32))
        .unwrap_or(0)
}

/// MariaDB implementation of [`GuildPersistencePortLikeCpp`].
pub struct MariaDbGuildPersistenceAdapterLikeCpp {
    pub(crate) char_db: Arc<CharacterDatabase>,
}

impl MariaDbGuildPersistenceAdapterLikeCpp {
    #[must_use]
    pub fn new(char_db: Arc<CharacterDatabase>) -> Self {
        Self { char_db }
    }

    pub(crate) async fn commit_statements(
        &self,
        statements: Vec<PreparedStatement>,
    ) -> GuildPersistenceOutcomeLikeCpp {
        let mut trans = SqlTransaction::new();
        for s in statements {
            trans.append(s);
        }
        match trans
            .commit_with_outcome_like_cpp(self.char_db.pool())
            .await
        {
            Ok(()) => GuildPersistenceOutcomeLikeCpp::Committed,
            Err(SqlTransactionCommitError::DefinitelyRolledBack(err)) => {
                GuildPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                    reason: err.to_string(),
                }
            }
            Err(SqlTransactionCommitError::CommitOutcomeUnknown(err)) => {
                GuildPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                    reason: err.to_string(),
                }
            }
        }
    }
}

impl GuildPersistencePortLikeCpp for MariaDbGuildPersistenceAdapterLikeCpp {
    fn load_all_guilds_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedGuildSnapshotLikeCpp, String>> {
        Box::pin(async move {
            let pool = self.char_db.pool();
            let guild_rows = sqlx::query(LOAD_GUILDS_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("LOAD_GUILDS_SQL: {e}"))?;
            let guilds = guild_rows
                .iter()
                .map(|r| LoadedGuildRowLikeCpp {
                    guild_id: get_u64(r, 0),
                    name: get_string(r, 1),
                    leader_guid_low: get_u64(r, 2),
                    emblem_style: get_i32(r, 3),
                    emblem_color: get_i32(r, 4),
                    border_style: get_i32(r, 5),
                    border_color: get_i32(r, 6),
                    background_color: get_i32(r, 7),
                    info_text: get_string(r, 8),
                    motd: get_string(r, 9),
                    created_date: get_u64(r, 10),
                    bank_money: get_u64(r, 11),
                })
                .collect();

            let rank_rows = sqlx::query(LOAD_GUILD_RANKS_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("LOAD_GUILD_RANKS_SQL: {e}"))?;
            let ranks = rank_rows
                .iter()
                .map(|r| LoadedGuildRankRowLikeCpp {
                    guild_id: get_u64(r, 0),
                    rank_id: get_u64(r, 1) as u8,
                    rank_order: get_u64(r, 2) as u8,
                    name: get_string(r, 3),
                    rights: get_u64(r, 4) as u32,
                    bank_money_per_day: get_u64(r, 5) as u32,
                })
                .collect();

            let member_rows = sqlx::query(LOAD_GUILD_MEMBERS_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("LOAD_GUILD_MEMBERS_SQL: {e}"))?;
            let members = member_rows
                .iter()
                .map(|r| LoadedGuildMemberRowLikeCpp {
                    guild_id: get_u64(r, 0),
                    player_guid_low: get_u64(r, 1),
                    rank_id: get_u64(r, 2) as u8,
                    public_note: get_string(r, 3),
                    officer_note: get_string(r, 4),
                    name: get_string(r, 5),
                    level: get_u64(r, 6) as u8,
                    race_id: get_u64(r, 7) as u8,
                    class_id: get_u64(r, 8) as u8,
                    gender: get_u64(r, 9) as u8,
                    zone_id: get_u64(r, 10) as u32,
                    account_id: get_u64(r, 11) as u32,
                    logout_time: get_u64(r, 12),
                })
                .collect();

            let bank_right_rows = sqlx::query(LOAD_GUILD_BANK_RIGHTS_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("LOAD_GUILD_BANK_RIGHTS_SQL: {e}"))?;
            let bank_rights = bank_right_rows
                .iter()
                .map(|r| LoadedGuildBankRightRowLikeCpp {
                    guild_id: get_u64(r, 0),
                    tab_id: get_u64(r, 1) as u8,
                    rank_id: get_u64(r, 2) as u8,
                    rights: get_i32(r, 3) as i8,
                    slots_per_day: get_i32(r, 4) as u32,
                })
                .collect();

            let event_rows = sqlx::query(LOAD_GUILD_EVENTLOGS_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("LOAD_GUILD_EVENTLOGS_SQL: {e}"))?;
            let event_logs = event_rows
                .iter()
                .map(|r| LoadedGuildEventLogRowLikeCpp {
                    guild_id: get_u64(r, 0),
                    log_guid: get_u64(r, 1) as u32,
                    event_type: get_u64(r, 2) as u8,
                    player_guid_1_low: get_u64(r, 3),
                    player_guid_2_low: get_u64(r, 4),
                    new_rank: get_u64(r, 5) as u8,
                    timestamp: get_u64(r, 6),
                })
                .collect();

            let bank_tab_rows = sqlx::query(LOAD_GUILD_BANK_TABS_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("LOAD_GUILD_BANK_TABS_SQL: {e}"))?;
            let bank_tabs = bank_tab_rows
                .iter()
                .map(|r| LoadedGuildBankTabRowLikeCpp {
                    guild_id: get_u64(r, 0),
                    tab_id: get_u64(r, 1) as u8,
                    name: get_string(r, 2),
                    icon: get_string(r, 3),
                    text: get_string(r, 4),
                })
                .collect();

            let bank_item_rows = sqlx::query(LOAD_GUILD_BANK_ITEMS_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("LOAD_GUILD_BANK_ITEMS_SQL: {e}"))?;
            let bank_items = bank_item_rows
                .iter()
                .map(|r| LoadedGuildBankItemRowLikeCpp {
                    guild_id: get_u64(r, 0),
                    tab_id: get_u64(r, 1) as u8,
                    slot_id: get_u64(r, 2) as u8,
                    item_guid_low: get_u64(r, 3),
                    item_entry: get_u64(r, 4) as u32,
                    count: (get_u64(r, 5) as u32).max(1),
                })
                .collect();

            let bank_event_rows = sqlx::query(LOAD_GUILD_BANK_EVENTLOGS_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("LOAD_GUILD_BANK_EVENTLOGS_SQL: {e}"))?;
            let bank_event_logs = bank_event_rows
                .iter()
                .map(|r| LoadedGuildBankEventLogRowLikeCpp {
                    guild_id: get_u64(r, 0),
                    log_guid: get_u64(r, 1) as u32,
                    tab_id: get_u64(r, 2) as u8,
                    event_type: get_u64(r, 3) as u8,
                    player_guid_low: get_u64(r, 4),
                    item_or_money: get_u64(r, 5),
                    item_stack_count: get_u64(r, 6) as u16,
                    dest_tab_id: get_u64(r, 7) as u8,
                    timestamp: get_u64(r, 8),
                })
                .collect();

            let withdraw_rows = sqlx::query(LOAD_GUILD_MEMBER_WITHDRAW_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("LOAD_GUILD_MEMBER_WITHDRAW_SQL: {e}"))?;
            let member_withdraws = withdraw_rows
                .iter()
                .map(|r| LoadedGuildMemberWithdrawRowLikeCpp {
                    player_guid_low: get_u64(r, 0),
                    tab_slots: [
                        get_u64(r, 1) as u32,
                        get_u64(r, 2) as u32,
                        get_u64(r, 3) as u32,
                        get_u64(r, 4) as u32,
                        get_u64(r, 5) as u32,
                        get_u64(r, 6) as u32,
                        get_u64(r, 7) as u32,
                        get_u64(r, 8) as u32,
                    ],
                    money: get_u64(r, 9),
                })
                .collect();

            Ok(LoadedGuildSnapshotLikeCpp {
                guilds,
                ranks,
                members,
                bank_rights,
                event_logs,
                bank_tabs,
                bank_items,
                bank_event_logs,
                member_withdraws,
            })
        })
    }

    fn create_guild_like_cpp(
        &self,
        req: GuildCreatePersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = Vec::with_capacity(2 + req.ranks.len() * 9);
            stmts.push(stmt(CharStatements::INS_GUILD, |s| {
                s.set_u64(0, req.guild_id);
                s.set_string(1, &req.name);
                s.set_u64(2, req.leader_guid_low);
                s.set_string(3, "");
                s.set_string(4, "");
                s.set_u64(5, req.created_date);
                s.set_u8(6, 0);
                s.set_u8(7, 0);
                s.set_u8(8, 0);
                s.set_u8(9, 0);
                s.set_u8(10, 0);
                s.set_u64(11, 0);
            }));
            for rank in &req.ranks {
                push_rank_and_bank_rights(&mut stmts, req.guild_id, rank);
            }
            stmts.push(stmt(CharStatements::INS_GUILD_MEMBER, |s| {
                s.set_u64(0, req.guild_id);
                s.set_u64(1, req.leader_guid_low);
                s.set_u8(2, 0);
                s.set_string(3, "");
                s.set_string(4, "");
            }));
            self.commit_statements(stmts).await
        })
    }

    fn disband_guild_like_cpp(
        &self,
        guild_id: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmts = vec![
                stmt(CharStatements::DEL_GUILD_MEMBERS, |s| {
                    s.set_u64(0, guild_id)
                }),
                stmt(CharStatements::DEL_GUILD_RANKS, |s| s.set_u64(0, guild_id)),
                stmt(CharStatements::DEL_GUILD_BANK_RIGHTS, |s| {
                    s.set_u64(0, guild_id)
                }),
                stmt(CharStatements::DEL_GUILD_BANK_TABS, |s| {
                    s.set_u64(0, guild_id)
                }),
                stmt(CharStatements::DEL_GUILD_BANK_ITEMS, |s| {
                    s.set_u64(0, guild_id)
                }),
                stmt(CharStatements::DEL_GUILD_EVENTLOGS, |s| {
                    s.set_u64(0, guild_id)
                }),
                stmt(CharStatements::DEL_GUILD_BANK_EVENTLOGS, |s| {
                    s.set_u64(0, guild_id)
                }),
                stmt(CharStatements::DEL_GUILD, |s| s.set_u64(0, guild_id)),
            ];
            self.commit_statements(stmts).await
        })
    }

    fn add_member_like_cpp(
        &self,
        guild_id: u64,
        member_guid_low: u64,
        rank_id: u8,
        event_log: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = vec![stmt(CharStatements::INS_GUILD_MEMBER, |s| {
                s.set_u64(0, guild_id);
                s.set_u64(1, member_guid_low);
                s.set_u8(2, rank_id);
                s.set_string(3, "");
                s.set_string(4, "");
            })];
            push_event_log(&mut stmts, guild_id, event_log);
            self.commit_statements(stmts).await
        })
    }

    fn remove_member_like_cpp(
        &self,
        guild_id: u64,
        member_guid_low: u64,
        event_log: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = vec![stmt(CharStatements::DEL_GUILD_MEMBER, |s| {
                s.set_u64(0, member_guid_low);
            })];
            push_event_log(&mut stmts, guild_id, event_log);
            self.commit_statements(stmts).await
        })
    }

    fn update_member_rank_like_cpp(
        &self,
        guild_id: u64,
        member_guid_low: u64,
        new_rank: u8,
        event_log: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = vec![stmt(CharStatements::UPD_GUILD_MEMBER_RANK, |s| {
                s.set_u8(0, new_rank);
                s.set_u64(1, member_guid_low);
            })];
            push_event_log(&mut stmts, guild_id, event_log);
            self.commit_statements(stmts).await
        })
    }

    fn update_leader_like_cpp(
        &self,
        guild_id: u64,
        old_leader_guid_low: u64,
        old_leader_new_rank: u8,
        new_leader_guid_low: u64,
        new_leader_rank: u8,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmts = vec![
                stmt(CharStatements::UPD_GUILD_LEADER, |s| {
                    s.set_u64(0, new_leader_guid_low);
                    s.set_u64(1, guild_id);
                }),
                stmt(CharStatements::UPD_GUILD_MEMBER_RANK, |s| {
                    s.set_u8(0, old_leader_new_rank);
                    s.set_u64(1, old_leader_guid_low);
                }),
                stmt(CharStatements::UPD_GUILD_MEMBER_RANK, |s| {
                    s.set_u8(0, new_leader_rank);
                    s.set_u64(1, new_leader_guid_low);
                }),
            ];
            self.commit_statements(stmts).await
        })
    }

    fn update_motd_like_cpp(
        &self,
        guild_id: u64,
        motd: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(vec![stmt(CharStatements::UPD_GUILD_MOTD, |s| {
                s.set_string(0, &motd);
                s.set_u64(1, guild_id);
            })])
            .await
        })
    }

    fn update_info_text_like_cpp(
        &self,
        guild_id: u64,
        info_text: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(vec![stmt(CharStatements::UPD_GUILD_INFO, |s| {
                s.set_string(0, &info_text);
                s.set_u64(1, guild_id);
            })])
            .await
        })
    }

    fn update_member_note_like_cpp(
        &self,
        member_guid_low: u64,
        note: String,
        is_public: bool,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let kind = if is_public {
                CharStatements::UPD_GUILD_MEMBER_PNOTE
            } else {
                CharStatements::UPD_GUILD_MEMBER_OFFNOTE
            };
            self.commit_statements(vec![stmt(kind, |s| {
                s.set_string(0, &note);
                s.set_u64(1, member_guid_low);
            })])
            .await
        })
    }

    fn add_rank_like_cpp(
        &self,
        guild_id: u64,
        rank: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = Vec::with_capacity(9);
            push_rank_and_bank_rights(&mut stmts, guild_id, &rank);
            self.commit_statements(stmts).await
        })
    }

    fn delete_rank_like_cpp(
        &self,
        guild_id: u64,
        rank_id: u8,
        reordered_ranks: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = vec![
                stmt(CharStatements::DEL_GUILD_BANK_RIGHTS_FOR_RANK, |s| {
                    s.set_u64(0, guild_id);
                    s.set_u8(1, rank_id);
                }),
                stmt(CharStatements::DEL_GUILD_RANK, |s| {
                    s.set_u64(0, guild_id);
                    s.set_u8(1, rank_id);
                }),
            ];
            for (rid, order) in reordered_ranks {
                stmts.push(stmt(CharStatements::UPD_GUILD_RANK_ORDER, |s| {
                    s.set_u8(0, order);
                    s.set_u8(1, rid);
                    s.set_u64(2, guild_id);
                }));
            }
            self.commit_statements(stmts).await
        })
    }

    fn shift_rank_orders_like_cpp(
        &self,
        guild_id: u64,
        reordered_ranks: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmts = reordered_ranks
                .into_iter()
                .map(|(rid, order)| {
                    stmt(CharStatements::UPD_GUILD_RANK_ORDER, |s| {
                        s.set_u8(0, order);
                        s.set_u8(1, rid);
                        s.set_u64(2, guild_id);
                    })
                })
                .collect();
            self.commit_statements(stmts).await
        })
    }

    fn update_rank_permissions_like_cpp(
        &self,
        guild_id: u64,
        rank: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = vec![
                stmt(CharStatements::UPD_GUILD_RANK_NAME, |s| {
                    s.set_string(0, &rank.name);
                    s.set_u8(1, rank.rank_id);
                    s.set_u64(2, guild_id);
                }),
                stmt(CharStatements::UPD_GUILD_RANK_RIGHTS, |s| {
                    s.set_u32(0, rank.rights);
                    s.set_u8(1, rank.rank_id);
                    s.set_u64(2, guild_id);
                }),
                stmt(CharStatements::UPD_GUILD_RANK_BANK_MONEY, |s| {
                    s.set_u32(0, rank.bank_money_per_day);
                    s.set_u8(1, rank.rank_id);
                    s.set_u64(2, guild_id);
                }),
            ];
            for (tab_id, &(gbright, slots_per_day)) in rank.tab_rights.iter().enumerate() {
                stmts.push(stmt(CharStatements::INS_GUILD_BANK_RIGHT, |s| {
                    s.set_u64(0, guild_id);
                    s.set_u8(1, tab_id as u8);
                    s.set_u8(2, rank.rank_id);
                    s.set_i8(3, gbright);
                    s.set_i32(4, slots_per_day as i32);
                }));
            }
            self.commit_statements(stmts).await
        })
    }

    fn update_emblem_like_cpp(
        &self,
        guild_id: u64,
        style: i32,
        color: i32,
        border_style: i32,
        border_color: i32,
        background_color: i32,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(vec![stmt(CharStatements::UPD_GUILD_EMBLEM_INFO, |s| {
                s.set_u8(0, style as u8);
                s.set_u8(1, color as u8);
                s.set_u8(2, border_style as u8);
                s.set_u8(3, border_color as u8);
                s.set_u8(4, background_color as u8);
                s.set_u64(5, guild_id);
            })])
            .await
        })
    }

    fn buy_guild_bank_tab_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        event_log: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = vec![
                stmt(CharStatements::DEL_GUILD_BANK_TAB, |s| {
                    s.set_u64(0, guild_id);
                    s.set_u8(1, tab_id);
                }),
                stmt(CharStatements::INS_GUILD_BANK_TAB, |s| {
                    s.set_u64(0, guild_id);
                    s.set_u8(1, tab_id);
                }),
            ];
            push_bank_event_log(&mut stmts, guild_id, event_log);
            self.commit_statements(stmts).await
        })
    }

    fn update_guild_bank_tab_info_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        name: String,
        icon: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(vec![stmt(CharStatements::UPD_GUILD_BANK_TAB_INFO, |s| {
                s.set_string(0, &name);
                s.set_string(1, &icon);
                s.set_u64(2, guild_id);
                s.set_u8(3, tab_id);
            })])
            .await
        })
    }

    fn update_guild_bank_tab_text_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        text: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(vec![stmt(CharStatements::UPD_GUILD_BANK_TAB_TEXT, |s| {
                s.set_string(0, &text);
                s.set_u64(1, guild_id);
                s.set_u8(2, tab_id);
            })])
            .await
        })
    }

    fn update_guild_bank_money_like_cpp(
        &self,
        guild_id: u64,
        new_bank_money: u64,
        member_withdraw_money: Option<(u64, u64)>,
        event_log: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = vec![stmt(CharStatements::UPD_GUILD_BANK_MONEY, |s| {
                s.set_u64(0, new_bank_money);
                s.set_u64(1, guild_id);
            })];
            if let Some((player_guid_low, withdrawn_money)) = member_withdraw_money {
                stmts.push(stmt(CharStatements::INS_GUILD_MEMBER_WITHDRAW_MONEY, |s| {
                    s.set_u64(0, player_guid_low);
                    s.set_u64(1, withdrawn_money);
                }));
            }
            push_bank_event_log(&mut stmts, guild_id, event_log);
            self.commit_statements(stmts).await
        })
    }

    fn upsert_guild_bank_item_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        slot_id: u8,
        item_guid_low: Option<u64>,
        member_withdraw_tabs: Option<(u64, [u32; 8])>,
        event_log: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = vec![stmt(CharStatements::DEL_GUILD_BANK_ITEM, |s| {
                s.set_u64(0, guild_id);
                s.set_u8(1, tab_id);
                s.set_u8(2, slot_id);
            })];
            if let Some(item_guid_low) = item_guid_low {
                stmts.push(stmt(CharStatements::INS_GUILD_BANK_ITEM, |s| {
                    s.set_u64(0, guild_id);
                    s.set_u8(1, tab_id);
                    s.set_u8(2, slot_id);
                    s.set_u64(3, item_guid_low);
                }));
            }
            if let Some((player_guid_low, tabs)) = member_withdraw_tabs {
                stmts.push(stmt(CharStatements::INS_GUILD_MEMBER_WITHDRAW_TABS, |s| {
                    s.set_u64(0, player_guid_low);
                    for (idx, &val) in tabs.iter().enumerate() {
                        s.set_u32(idx + 1, val);
                    }
                }));
            }
            push_bank_event_log(&mut stmts, guild_id, event_log);
            self.commit_statements(stmts).await
        })
    }

    fn reset_guild_member_withdrawals_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(vec![stmt(
                CharStatements::DEL_GUILD_MEMBER_WITHDRAW,
                |_| {},
            )])
            .await
        })
    }

    fn load_all_petitions_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedPetitionSnapshotLikeCpp, String>> {
        Box::pin(crate::guild_petition_adapter::load_all_petitions_like_cpp(
            self,
        ))
    }

    fn buy_guild_petition_like_cpp(
        &self,
        request: BuyGuildPetitionPersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(crate::guild_petition_adapter::buy_guild_petition_like_cpp(
            self, request,
        ))
    }

    fn delete_petition_by_guid_like_cpp(
        &self,
        petition_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(
            crate::guild_petition_adapter::delete_petition_by_guid_like_cpp(
                self,
                petition_guid_low,
            ),
        )
    }

    fn delete_petitions_by_owner_like_cpp(
        &self,
        owner_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(
            crate::guild_petition_adapter::delete_petitions_by_owner_like_cpp(self, owner_guid_low),
        )
    }

    fn insert_petition_signature_like_cpp(
        &self,
        owner_guid_low: u64,
        petition_guid_low: u64,
        signer_guid_low: u64,
        signer_account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(
            crate::guild_petition_adapter::insert_petition_signature_like_cpp(
                self,
                owner_guid_low,
                petition_guid_low,
                signer_guid_low,
                signer_account_id,
            ),
        )
    }

    fn delete_signatures_by_signer_like_cpp(
        &self,
        signer_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(
            crate::guild_petition_adapter::delete_signatures_by_signer_like_cpp(
                self,
                signer_guid_low,
            ),
        )
    }

    fn update_petition_name_like_cpp(
        &self,
        petition_guid_low: u64,
        new_name: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(
            crate::guild_petition_adapter::update_petition_name_like_cpp(
                self,
                petition_guid_low,
                new_name,
            ),
        )
    }

    fn turn_in_guild_petition_like_cpp(
        &self,
        request: TurnInGuildPetitionPersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(crate::guild_petition_adapter::turn_in_guild_petition_like_cpp(self, request))
    }

    fn save_guild_emblem_with_money_like_cpp(
        &self,
        request: SaveGuildEmblemPersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(
            crate::guild_petition_adapter::save_guild_emblem_with_money_like_cpp(self, request),
        )
    }
}
