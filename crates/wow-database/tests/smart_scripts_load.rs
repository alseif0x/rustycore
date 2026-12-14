// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Real MariaDB integration test for `load_smart_script_rows_like_cpp` against
//! the exact TrinityCore 3.4.3 `smart_scripts` 32-column schema (Wave P2.2b / #48).
//!
//! Run against a disposable local MariaDB Unix socket:
//! `RUSTYCORE_DB_IT_USER=$USER RUSTYCORE_DB_IT_SOCKET=/tmp/.../mysql.sock RUSTYCORE_DB_IT_WORLD_DB=test_world cargo test -p wow-database --test smart_scripts_load -- --ignored --nocapture`

use anyhow::{Context, Result};
use sqlx::mysql::{MySqlConnectOptions, MySqlPoolOptions};
use wow_database::WorldDatabase;
use wow_database::world::load_smart_script_rows_like_cpp;

const SMART_SCRIPTS_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS `smart_scripts` (
  `entryorguid` bigint NOT NULL DEFAULT '0',
  `source_type` tinyint unsigned NOT NULL DEFAULT '0',
  `id` smallint unsigned NOT NULL DEFAULT '0',
  `link` smallint unsigned NOT NULL DEFAULT '0',
  `Difficulties` varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT '',
  `event_type` tinyint unsigned NOT NULL DEFAULT '0',
  `event_phase_mask` smallint unsigned NOT NULL DEFAULT '0',
  `event_chance` tinyint unsigned NOT NULL DEFAULT '100',
  `event_flags` smallint unsigned NOT NULL DEFAULT '0',
  `event_param1` int unsigned NOT NULL DEFAULT '0',
  `event_param2` int unsigned NOT NULL DEFAULT '0',
  `event_param3` int unsigned NOT NULL DEFAULT '0',
  `event_param4` int unsigned NOT NULL DEFAULT '0',
  `event_param5` int unsigned NOT NULL DEFAULT '0',
  `event_param_string` varchar(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT '',
  `action_type` tinyint unsigned NOT NULL DEFAULT '0',
  `action_param1` int unsigned NOT NULL DEFAULT '0',
  `action_param2` int unsigned NOT NULL DEFAULT '0',
  `action_param3` int unsigned NOT NULL DEFAULT '0',
  `action_param4` int unsigned NOT NULL DEFAULT '0',
  `action_param5` int unsigned NOT NULL DEFAULT '0',
  `action_param6` int unsigned NOT NULL DEFAULT '0',
  `action_param7` int unsigned NOT NULL DEFAULT '0',
  `target_type` tinyint unsigned NOT NULL DEFAULT '0',
  `target_param1` int unsigned NOT NULL DEFAULT '0',
  `target_param2` int unsigned NOT NULL DEFAULT '0',
  `target_param3` int unsigned NOT NULL DEFAULT '0',
  `target_param4` int unsigned NOT NULL DEFAULT '0',
  `target_x` float NOT NULL DEFAULT '0',
  `target_y` float NOT NULL DEFAULT '0',
  `target_z` float NOT NULL DEFAULT '0',
  `target_o` float NOT NULL DEFAULT '0',
  `comment` mediumtext CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  PRIMARY KEY (`entryorguid`,`source_type`,`id`,`link`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
"#;

async fn connect_test_world_db() -> Result<WorldDatabase> {
    let user = std::env::var("RUSTYCORE_DB_IT_USER")
        .context("RUSTYCORE_DB_IT_USER is required")?;
    let database = std::env::var("RUSTYCORE_DB_IT_WORLD_DB")
        .context("RUSTYCORE_DB_IT_WORLD_DB is required")?;
    let mut opts = MySqlConnectOptions::new()
        .username(&user)
        .password(&std::env::var("RUSTYCORE_DB_IT_PASS").unwrap_or_default())
        .host(&std::env::var("RUSTYCORE_DB_IT_HOST").unwrap_or_else(|_| "127.0.0.1".into()))
        .port(
            std::env::var("RUSTYCORE_DB_IT_PORT")
                .unwrap_or_else(|_| "3306".into())
                .parse()?,
        )
        .database(&database);
    if let Ok(socket) = std::env::var("RUSTYCORE_DB_IT_SOCKET") {
        opts = opts.socket(socket);
    }
    let pool = MySqlPoolOptions::new()
        .max_connections(2)
        .connect_with(opts)
        .await?;
    Ok(WorldDatabase::from_pool(pool))
}

#[tokio::test]
#[ignore = "requires disposable MariaDB (RUSTYCORE_DB_IT_USER + RUSTYCORE_DB_IT_WORLD_DB)"]
async fn smart_scripts_loader_decodes_all_32_columns_from_mariadb() -> Result<()> {
    let world_db = connect_test_world_db().await?;
    sqlx::query("DROP TABLE IF EXISTS `smart_scripts`")
        .execute(world_db.pool())
        .await?;
    sqlx::query(SMART_SCRIPTS_DDL)
        .execute(world_db.pool())
        .await?;

    // 1. Creature template row with Difficulties CSV, event_param_string, floats, and all params.
    sqlx::query(
        "INSERT INTO `smart_scripts` VALUES \
         (299, 0, 1, 2, '1,2, 14', 4, 3, 75, 1, 100, 200, 300, 400, 500, 'boss_enrage', \
          11, 133, 2, 3, 4, 5, 6, 7, 2, 11, 22, 33, 44, 1.5, -2.25, 3.75, 1.25, 'template cast'), \
         (-55001, 0, 0, 0, '', 63, 0, 100, 0, 0, 0, 0, 0, 0, '', \
          1, 4, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0.0, 0.0, 0.0, 0.0, 'per-guid talk'), \
         (29900, 9, 0, 0, '', 0, 0, 100, 0, 1000, 1000, 0, 0, 0, '', \
          5, 15, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0.0, 0.0, 0.0, 0.0, 'timed action list emote')",
    )
    .execute(world_db.pool())
    .await?;

    let rows = load_smart_script_rows_like_cpp(&world_db).await?;
    assert_eq!(rows.len(), 3);

    // Ordered by entryorguid ASC: -55001, 299, 29900.
    let neg = &rows[0];
    assert_eq!(neg.entry_or_guid, -55001);
    assert_eq!(neg.source_type, 0);
    assert_eq!(neg.event_type, 63);
    assert_eq!(neg.action_type, 1);
    assert_eq!(neg.action_params[0], 4);
    assert_eq!(neg.action_params[2], 1);
    let talk = neg.as_smart_talk_row_like_cpp().expect("talk projection");
    assert_eq!(talk.text_group, 4);
    assert!(talk.use_talk_target);

    let tpl = &rows[1];
    assert_eq!(tpl.entry_or_guid, 299);
    assert_eq!(tpl.id, 1);
    assert_eq!(tpl.link, 2);
    assert_eq!(tpl.difficulties, vec![1, 2, 14]);
    assert_eq!(tpl.event_type, 4);
    assert_eq!(tpl.event_phase_mask, 3);
    assert_eq!(tpl.event_chance, 75);
    assert_eq!(tpl.event_flags, 1);
    assert_eq!(tpl.event_params, [100, 200, 300, 400, 500]);
    assert_eq!(tpl.event_param_string, "boss_enrage");
    assert_eq!(tpl.action_type, 11);
    assert_eq!(tpl.action_params, [133, 2, 3, 4, 5, 6, 7]);
    assert_eq!(tpl.target_type, 2);
    assert_eq!(tpl.target_params, [11, 22, 33, 44]);
    assert!((tpl.target_x - 1.5).abs() < 1e-5);
    assert!((tpl.target_y - (-2.25)).abs() < 1e-5);
    assert!((tpl.target_z - 3.75).abs() < 1e-5);
    assert!((tpl.target_o - 1.25).abs() < 1e-5);

    let tal = &rows[2];
    assert_eq!(tal.entry_or_guid, 29900);
    assert_eq!(tal.source_type, 9);
    assert_eq!(tal.event_params[0], 1000);
    assert_eq!(tal.action_type, 5);
    assert_eq!(tal.action_params[0], 15);

    world_db.pool().close().await;
    Ok(())
}
