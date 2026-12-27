// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Cross-process InnoDB durability and restart verification for Part-2 P2.1c (Guilds, #48)
//! against a disposable MariaDB instance.
//!
//! Exercises real SQL execution of `MariaDbGuildPersistenceAdapterLikeCpp`:
//! create guild (with default ranks + bank rights), add members, promote/demote/assign rank,
//! update MOTD/info/public & officer notes, add/shift/edit/delete rank, save emblem,
//! transfer GM, kick member, disband a second guild, and reload across a fresh OS process
//! via `load_all_guilds_like_cpp()`.

use std::{env, process::Command, sync::Arc};

use anyhow::{Context, Result, ensure};
use sqlx::{MySqlPool, mysql::MySqlConnectOptions};
use wow_database::{CharacterDatabase, MariaDbGuildPersistenceAdapterLikeCpp};
use wow_persistence::{
    GuildCreatePersistRequestLikeCpp, GuildEventLogPersistRowLikeCpp,
    GuildPersistenceOutcomeLikeCpp, GuildPersistencePortLikeCpp, GuildRankPersistRowLikeCpp,
};

const TEST: &str = "guild_lifecycle_survives_process_restart";
const SOCKET_ENV: &str = "RUSTYCORE_GUILD_TEST_SOCKET";
const EPOCH_ENV: &str = "RUSTYCORE_GUILD_TEST_EPOCH";
const SCHEMA_ENV: &str = "RUSTYCORE_GUILD_TEST_SCHEMA";

async fn create_schema_tables(pool: &MySqlPool) -> Result<()> {
    let ddls = [
        "CREATE TABLE `characters` (
            `guid` bigint unsigned NOT NULL DEFAULT '0',
            `account` int unsigned NOT NULL DEFAULT '0',
            `name` varchar(12) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
            `race` tinyint unsigned NOT NULL DEFAULT '1',
            `class` tinyint unsigned NOT NULL DEFAULT '1',
            `gender` tinyint unsigned NOT NULL DEFAULT '0',
            `level` tinyint unsigned NOT NULL DEFAULT '80',
            `zone` smallint unsigned NOT NULL DEFAULT '0',
            `logout_time` int unsigned NOT NULL DEFAULT '0',
            PRIMARY KEY (`guid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `guild` (
            `guildid` bigint unsigned NOT NULL DEFAULT '0',
            `name` varchar(24) NOT NULL DEFAULT '',
            `leaderguid` bigint unsigned NOT NULL DEFAULT '0',
            `EmblemStyle` tinyint unsigned NOT NULL DEFAULT '0',
            `EmblemColor` tinyint unsigned NOT NULL DEFAULT '0',
            `BorderStyle` tinyint unsigned NOT NULL DEFAULT '0',
            `BorderColor` tinyint unsigned NOT NULL DEFAULT '0',
            `BackgroundColor` tinyint unsigned NOT NULL DEFAULT '0',
            `info` varchar(500) NOT NULL DEFAULT '',
            `motd` varchar(256) NOT NULL DEFAULT '',
            `createdate` int unsigned NOT NULL DEFAULT '0',
            `BankMoney` bigint unsigned NOT NULL DEFAULT '0',
            PRIMARY KEY (`guildid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `guild_rank` (
            `guildid` bigint unsigned NOT NULL DEFAULT '0',
            `rid` tinyint unsigned NOT NULL,
            `RankOrder` tinyint unsigned NOT NULL DEFAULT '0',
            `rname` varchar(20) NOT NULL DEFAULT '',
            `rights` int unsigned NOT NULL DEFAULT '0',
            `BankMoneyPerDay` int unsigned NOT NULL DEFAULT '0',
            PRIMARY KEY (`guildid`,`rid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `guild_member` (
            `guildid` bigint unsigned NOT NULL DEFAULT '0',
            `guid` bigint unsigned NOT NULL,
            `rank` tinyint unsigned NOT NULL,
            `pnote` varchar(31) NOT NULL DEFAULT '',
            `offnote` varchar(31) NOT NULL DEFAULT '',
            UNIQUE KEY `guid_key` (`guid`),
            KEY `guildid_key` (`guildid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `guild_bank_right` (
            `guildid` bigint unsigned NOT NULL DEFAULT '0',
            `TabId` tinyint unsigned NOT NULL DEFAULT '0',
            `rid` tinyint unsigned NOT NULL DEFAULT '0',
            `gbright` tinyint NOT NULL DEFAULT '0',
            `SlotPerDay` int NOT NULL DEFAULT '0',
            PRIMARY KEY (`guildid`,`TabId`,`rid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `guild_bank_tab` (
            `guildid` bigint unsigned NOT NULL DEFAULT '0',
            `TabId` tinyint unsigned NOT NULL DEFAULT '0',
            `TabName` varchar(16) NOT NULL DEFAULT '',
            `TabIcon` varchar(100) NOT NULL DEFAULT '',
            `TabText` varchar(500) DEFAULT NULL,
            PRIMARY KEY (`guildid`,`TabId`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `guild_bank_item` (
            `guildid` bigint unsigned NOT NULL DEFAULT '0',
            `TabId` tinyint unsigned NOT NULL DEFAULT '0',
            `SlotId` tinyint unsigned NOT NULL DEFAULT '0',
            `item_guid` bigint unsigned NOT NULL DEFAULT '0',
            PRIMARY KEY (`guildid`,`TabId`,`SlotId`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `guild_eventlog` (
            `guildid` bigint unsigned NOT NULL,
            `LogGuid` int unsigned NOT NULL,
            `EventType` tinyint unsigned NOT NULL,
            `PlayerGuid1` bigint unsigned NOT NULL,
            `PlayerGuid2` bigint unsigned NOT NULL,
            `NewRank` tinyint unsigned NOT NULL,
            `TimeStamp` bigint NOT NULL,
            PRIMARY KEY (`guildid`,`LogGuid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `guild_bank_eventlog` (
            `guildid` bigint unsigned NOT NULL DEFAULT '0',
            `LogGuid` int unsigned NOT NULL DEFAULT '0',
            `TabId` tinyint unsigned NOT NULL DEFAULT '0',
            `EventType` tinyint unsigned NOT NULL DEFAULT '0',
            `PlayerGuid` bigint unsigned NOT NULL DEFAULT '0',
            `ItemOrMoney` bigint unsigned NOT NULL DEFAULT '0',
            `ItemStackCount` smallint unsigned NOT NULL DEFAULT '0',
            `DestTabId` tinyint unsigned NOT NULL DEFAULT '0',
            `TimeStamp` bigint NOT NULL DEFAULT '0',
            PRIMARY KEY (`guildid`,`LogGuid`,`TabId`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    ];
    for ddl in ddls {
        sqlx::query(ddl).execute(pool).await?;
    }
    Ok(())
}

fn default_ranks() -> Vec<GuildRankPersistRowLikeCpp> {
    let names = ["Guild Master", "Officer", "Veteran", "Member", "Initiate"];
    names
        .iter()
        .enumerate()
        .map(|(i, name)| GuildRankPersistRowLikeCpp {
            rank_id: i as u8,
            rank_order: i as u8,
            name: (*name).to_owned(),
            rights: if i == 0 { 0x00DD_FFBF } else { 0x43 },
            bank_money_per_day: if i == 0 { u32::MAX } else { 0 },
            tab_rights: [(0, 0); 8],
        })
        .collect()
}

async fn write_epoch(
    db: Arc<CharacterDatabase>,
    port: Arc<MariaDbGuildPersistenceAdapterLikeCpp>,
) -> Result<()> {
    create_schema_tables(db.pool()).await?;
    for (guid, acc, name, race, class, zone) in [
        (101u64, 10u32, "Tirion", 1u8, 2u8, 1519u16),
        (102, 11, "Darion", 1, 6, 4395),
        (103, 12, "Koltira", 1, 6, 4395),
        (201, 20, "Doomed", 2, 1, 1637),
    ] {
        sqlx::query(
            "INSERT INTO characters (guid, account, name, race, class, gender, level, zone, logout_time) \
             VALUES (?, ?, ?, ?, ?, 0, 80, ?, 1700000100)",
        )
        .bind(guid)
        .bind(acc)
        .bind(name)
        .bind(race)
        .bind(class)
        .bind(zone)
        .execute(db.pool())
        .await?;
    }

    // 1. Create Guild 1 ("Argent Crusade") + Guild 2 ("Ephemeral")
    ensure!(
        port.create_guild_like_cpp(GuildCreatePersistRequestLikeCpp {
            guild_id: 1,
            name: "Argent Crusade".into(),
            leader_guid_low: 101,
            created_date: 1_700_000_000,
            ranks: default_ranks(),
        })
        .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );
    ensure!(
        port.create_guild_like_cpp(GuildCreatePersistRequestLikeCpp {
            guild_id: 2,
            name: "Ephemeral".into(),
            leader_guid_low: 201,
            created_date: 1_700_000_005,
            ranks: default_ranks(),
        })
        .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );

    // 2. Add members 102 & 103 to Guild 1 with event logs
    ensure!(
        port.add_member_like_cpp(
            1,
            102,
            4,
            Some(GuildEventLogPersistRowLikeCpp {
                log_guid: 1,
                event_type: 2,
                player_guid_1_low: 102,
                player_guid_2_low: 0,
                new_rank: 0,
                timestamp: 1_700_000_010,
            })
        )
        .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );
    ensure!(
        port.add_member_like_cpp(
            1,
            103,
            4,
            Some(GuildEventLogPersistRowLikeCpp {
                log_guid: 2,
                event_type: 2,
                player_guid_1_low: 103,
                player_guid_2_low: 0,
                new_rank: 0,
                timestamp: 1_700_000_020,
            })
        )
        .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );

    // 3. Promote 102 to Officer (rank 1), kick 103
    ensure!(
        port.update_member_rank_like_cpp(
            1,
            102,
            1,
            Some(GuildEventLogPersistRowLikeCpp {
                log_guid: 3,
                event_type: 3,
                player_guid_1_low: 101,
                player_guid_2_low: 102,
                new_rank: 1,
                timestamp: 1_700_000_030,
            })
        )
        .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );
    ensure!(
        port.remove_member_like_cpp(
            1,
            103,
            Some(GuildEventLogPersistRowLikeCpp {
                log_guid: 4,
                event_type: 5,
                player_guid_1_low: 101,
                player_guid_2_low: 103,
                new_rank: 0,
                timestamp: 1_700_000_040,
            })
        )
        .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );

    // 4. MOTD, Info, Notes, Emblem
    ensure!(
        port.update_motd_like_cpp(1, "ICC 25H tonight".into()).await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );
    ensure!(
        port.update_info_text_like_cpp(1, "Northrend Vanguard".into())
            .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );
    ensure!(
        port.update_member_note_like_cpp(102, "Main Tank".into(), true)
            .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );
    ensure!(
        port.update_member_note_like_cpp(102, "Loot Council".into(), false)
            .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );
    ensure!(
        port.update_emblem_like_cpp(1, 12, 3, 4, 5, 6).await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );

    // 5. Add rank 5 ("Trial"), shift ranks, edit Officer rank 1 + bank tab right, delete rank 5
    ensure!(
        port.add_rank_like_cpp(
            1,
            GuildRankPersistRowLikeCpp {
                rank_id: 5,
                rank_order: 5,
                name: "Trial".into(),
                rights: 0x43,
                bank_money_per_day: 0,
                tab_rights: [(0, 0); 8],
            }
        )
        .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );
    ensure!(
        port.shift_rank_orders_like_cpp(1, vec![(0, 0), (1, 1), (2, 2), (3, 3), (5, 4), (4, 5)])
            .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );
    let mut tab_rights = [(0i8, 0u32); 8];
    tab_rights[0] = (3, 25);
    ensure!(
        port.update_rank_permissions_like_cpp(
            1,
            GuildRankPersistRowLikeCpp {
                rank_id: 1,
                rank_order: 1,
                name: "Captain".into(),
                rights: 0x0001_0073,
                bank_money_per_day: 500,
                tab_rights,
            }
        )
        .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );
    ensure!(
        port.delete_rank_like_cpp(1, 5, vec![(0, 0), (1, 1), (2, 2), (3, 3), (4, 4)])
            .await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );

    // 6. Transfer GM 101 -> 102, disband Guild 2
    ensure!(
        port.update_leader_like_cpp(1, 101, 1, 102, 0).await
            == GuildPersistenceOutcomeLikeCpp::Committed
    );
    ensure!(port.disband_guild_like_cpp(2).await == GuildPersistenceOutcomeLikeCpp::Committed);
    Ok(())
}

async fn restart_verify_epoch(port: Arc<MariaDbGuildPersistenceAdapterLikeCpp>) -> Result<()> {
    let snap = port
        .load_all_guilds_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(snap.guilds.len() == 1, "only guild 1 must survive restart");
    let g = &snap.guilds[0];
    ensure!(g.guild_id == 1);
    ensure!(g.name == "Argent Crusade");
    ensure!(g.leader_guid_low == 102);
    ensure!(g.motd == "ICC 25H tonight");
    ensure!(g.info_text == "Northrend Vanguard");
    ensure!(
        (
            g.emblem_style,
            g.emblem_color,
            g.border_style,
            g.border_color,
            g.background_color
        ) == (12, 3, 4, 5, 6)
    );

    ensure!(snap.ranks.len() == 5, "rank 5 deleted, 5 ranks remain");
    let officer = snap
        .ranks
        .iter()
        .find(|r| r.rank_id == 1)
        .context("rank 1")?;
    ensure!(officer.name == "Captain");
    ensure!(officer.rights == 0x0001_0073);
    ensure!(officer.bank_money_per_day == 500);

    let tab0 = snap
        .bank_rights
        .iter()
        .find(|br| br.guild_id == 1 && br.rank_id == 1 && br.tab_id == 0)
        .context("tab 0 bank right")?;
    ensure!(tab0.rights == 3 && tab0.slots_per_day == 25);

    ensure!(
        snap.members.len() == 2,
        "members 101 & 102 survive, 103 kicked"
    );
    let m101 = snap
        .members
        .iter()
        .find(|m| m.player_guid_low == 101)
        .context("101")?;
    let m102 = snap
        .members
        .iter()
        .find(|m| m.player_guid_low == 102)
        .context("102")?;
    ensure!(m101.name == "Tirion" && m101.rank_id == 1);
    ensure!(
        m102.name == "Darion"
            && m102.rank_id == 0
            && m102.public_note == "Main Tank"
            && m102.officer_note == "Loot Council"
    );

    ensure!(snap.event_logs.len() == 4, "all 4 guild event logs survive");
    Ok(())
}

#[tokio::test]
#[ignore = "requires a disposable MariaDB Unix socket in RUSTYCORE_GUILD_TEST_SOCKET"]
async fn guild_lifecycle_survives_process_restart() -> Result<()> {
    let socket = env::var(SOCKET_ENV).context("supply a disposable MariaDB Unix socket")?;
    let user = env::var("USER")?;
    if let Ok(epoch) = env::var(EPOCH_ENV) {
        let schema = env::var(SCHEMA_ENV)?;
        let url = wow_database::database::build_connection_string_with_ssl_like_cpp(
            "localhost",
            &socket,
            &user,
            "",
            &schema,
            false,
        );
        let db = Arc::new(CharacterDatabase::open(&url).await?);
        let port = Arc::new(MariaDbGuildPersistenceAdapterLikeCpp::new(Arc::clone(&db)));
        return match epoch.as_str() {
            "write" => write_epoch(db, port).await,
            "restart_verify" => restart_verify_epoch(port).await,
            other => anyhow::bail!("unknown epoch {other}"),
        };
    }

    let server =
        MySqlPool::connect_with(MySqlConnectOptions::new().username(&user).socket(&socket)).await?;
    let schema = format!("rustycore_guild_it_{}", std::process::id());
    sqlx::query(&format!("CREATE DATABASE `{schema}`"))
        .execute(&server)
        .await?;
    let result = (|| -> Result<()> {
        for epoch in ["write", "restart_verify"] {
            let status = Command::new(env::current_exe()?)
                .args(["--ignored", "--exact", TEST, "--nocapture"])
                .env(EPOCH_ENV, epoch)
                .env(SCHEMA_ENV, &schema)
                .status()?;
            ensure!(status.success(), "{epoch} process exited with {status}");
        }
        Ok(())
    })();
    sqlx::query(&format!("DROP DATABASE `{schema}`"))
        .execute(&server)
        .await?;
    result
}
