// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Cross-process verification of concurrent `Player::SaveToDB` periodic saves
//! against disposable InnoDB tables (#47).
//!
//! Exercises 8 parallel character sessions executing multi-wave full saves
//! through `MariaDbPlayerLifecycleAdapterLikeCpp::save_character_like_cpp`,
//! including an injected rollback negative control on one character during
//! concurrent writes, followed by a fresh child process verifying that every
//! committed periodic save survived without a logout save.

use std::{env, process::Command, sync::Arc};

use anyhow::{Context, Result, ensure};
use sqlx::{MySqlPool, mysql::MySqlConnectOptions};
use tokio::task::JoinSet;
use wow_database::player::lifecycle_adapter::MariaDbPlayerLifecycleAdapterLikeCpp;
use wow_database::{CharacterDatabase, LoginDatabase, WorldDatabase};
use wow_persistence::{
    PersistenceOutcomeLikeCpp, PlayerCharacterSaveRequestLikeCpp,
    PlayerCharacterSnapshotSaveLikeCpp, PlayerCurrencySaveKindLikeCpp,
    PlayerCurrencySaveRequestLikeCpp, PlayerCurrencySaveRowLikeCpp, PlayerLifecyclePortLikeCpp,
    PlayerPlayedTimeSaveLikeCpp, PlayerPositionSaveLikeCpp, PlayerReputationSaveLikeCpp,
    PlayerSkillSaveLikeCpp, PlayerSpellSaveGroupLikeCpp, PlayerSpellSaveLikeCpp,
    PlayerSpellStateLikeCpp, PlayerTutorialsSaveLikeCpp,
};

const TEST: &str = "concurrent_periodic_saves_survive_process_restart";
const SOCKET_ENV: &str = "RUSTYCORE_PERIODIC_SAVE_TEST_SOCKET";
const EPOCH_ENV: &str = "RUSTYCORE_PERIODIC_SAVE_TEST_EPOCH";
const SCHEMA_ENV: &str = "RUSTYCORE_PERIODIC_SAVE_TEST_SCHEMA";
const SESSION_COUNT: u64 = 8;
const ROLLBACK_CHAR_GUID: u64 = 8;

fn periodic_save_request(
    guid: u64,
    wave: u32,
    spell_state: PlayerSpellStateLikeCpp,
    extra_spell: Option<PlayerSpellSaveLikeCpp>,
    currency_kind: PlayerCurrencySaveKindLikeCpp,
    tutorials_persisted: bool,
) -> PlayerCharacterSaveRequestLikeCpp {
    let mut spells = vec![PlayerSpellSaveLikeCpp {
        spell_id: 1000 + guid as i32,
        active: true,
        disabled: false,
        dependent: false,
        favorite: wave % 2 == 0,
        state: spell_state,
    }];
    if let Some(extra) = extra_spell {
        spells.push(extra);
    }

    let base_x = -8900.0_f32 + (guid as f32) * 10.0 + (wave as f32) * 2.5;
    let base_y = -130.0_f32 + (wave as f32) * 1.5;
    let base_z = 83.5_f32;

    PlayerCharacterSaveRequestLikeCpp {
        player_guid: guid,
        account_id: guid as u32,
        wall_clock_unix_secs: 1_795_900_000 + i64::from(wave) * 30,
        character: PlayerCharacterSnapshotSaveLikeCpp {
            position: PlayerPositionSaveLikeCpp {
                x: base_x,
                y: base_y,
                z: base_z,
                orientation: 0.5 * (wave as f32),
                map_id: 0,
                instance_id: 0,
                zone_id: 12,
            },
            level: (10 + wave) as u8,
            xp: 100 * wave + guid as u32,
            money: 1_000 * guid + 250 * u64::from(wave),
            rest_state: 1,
            player_flags: 0,
            rest_bonus: 50.0 * (wave as f32),
            logout_time: 1_795_900_000 + u64::from(wave) * 30,
            is_logout_resting: false,
            health: 200 + 10 * wave,
            powers: None,
            talent_reset_cost: 0,
            talent_reset_time: 0,
            explored_zones: "0 0 0 0".into(),
            dungeon_difficulty: 1,
            raid_difficulty: 14,
            legacy_raid_difficulty: 3,
            at_login_flags: 0,
            death_expire_time: 0,
        },
        item_durability: None,
        inventory_items: None,
        currencies: Some(PlayerCurrencySaveRequestLikeCpp {
            player_guid: guid,
            rows: vec![PlayerCurrencySaveRowLikeCpp {
                currency_id: 42,
                quantity: 10 * wave + guid as u32,
                weekly_quantity: wave,
                tracked_quantity: wave,
                increased_cap_quantity: 0,
                earned_quantity: 10 * wave + guid as u32,
                flags: 0,
                kind: currency_kind,
            }],
        }),
        resurrection_sickness: None,
        ghost_wisp: None,
        spells: Some(PlayerSpellSaveGroupLikeCpp::Complete {
            rows: spells,
            fallback_rows_were_present: false,
        }),
        skills: Some(vec![PlayerSkillSaveLikeCpp {
            skill_id: 164,
            value: (50 + 5 * wave + guid as u32) as u16,
            max: 300,
            profession_slot: 0,
        }]),
        glyphs: None,
        talents: None,
        spell_cooldowns: None,
        spell_charges: None,
        action_buttons: None,
        equipment_sets: None,
        void_storage: None,
        quest_statuses: None,
        tutorials: Some(PlayerTutorialsSaveLikeCpp {
            tutorials: [wave, guid as u32, 0, 0, 0, 0, 0, 0],
            already_persisted: tutorials_persisted,
        }),
        instance_lock_times: Vec::new(),
        played_time: PlayerPlayedTimeSaveLikeCpp {
            total_time: 600 + 30 * wave + guid as u32,
            level_time: 120 + 30 * wave,
        },
        reputations: vec![PlayerReputationSaveLikeCpp {
            faction_id: 72,
            standing: 3000 + (wave as i32) * 100 + (guid as i32),
            flags: 1,
        }],
        cuf_profiles: None,
    }
}

async fn create_disposable_schema(pool: &MySqlPool) -> Result<()> {
    for ddl in [
        "CREATE TABLE characters (
            guid BIGINT UNSIGNED PRIMARY KEY,
            account INT UNSIGNED NOT NULL,
            online TINYINT UNSIGNED NOT NULL DEFAULT 1,
            position_x FLOAT NOT NULL DEFAULT 0,
            position_y FLOAT NOT NULL DEFAULT 0,
            position_z FLOAT NOT NULL DEFAULT 0,
            orientation FLOAT NOT NULL DEFAULT 0,
            map SMALLINT UNSIGNED NOT NULL DEFAULT 0,
            instance_id INT UNSIGNED NOT NULL DEFAULT 0,
            zone SMALLINT UNSIGNED NOT NULL DEFAULT 0,
            level TINYINT UNSIGNED NOT NULL DEFAULT 1,
            xp INT UNSIGNED NOT NULL DEFAULT 0,
            money BIGINT UNSIGNED NOT NULL DEFAULT 0,
            restState TINYINT UNSIGNED NOT NULL DEFAULT 0,
            playerFlags INT UNSIGNED NOT NULL DEFAULT 0,
            rest_bonus FLOAT NOT NULL DEFAULT 0,
            logout_time INT UNSIGNED NOT NULL DEFAULT 0,
            is_logout_resting TINYINT UNSIGNED NOT NULL DEFAULT 0,
            health INT UNSIGNED NOT NULL DEFAULT 100,
            at_login SMALLINT UNSIGNED NOT NULL DEFAULT 0,
            death_expire_time BIGINT NOT NULL DEFAULT 0,
            resettalents_cost INT UNSIGNED NOT NULL DEFAULT 0,
            resettalents_time INT UNSIGNED NOT NULL DEFAULT 0,
            exploredZones LONGTEXT NOT NULL,
            dungeonDifficulty TINYINT UNSIGNED NOT NULL DEFAULT 1,
            raidDifficulty TINYINT UNSIGNED NOT NULL DEFAULT 14,
            legacyRaidDifficulty TINYINT UNSIGNED NOT NULL DEFAULT 3,
            totaltime INT UNSIGNED NOT NULL DEFAULT 0,
            leveltime INT UNSIGNED NOT NULL DEFAULT 0
        ) ENGINE=InnoDB",
        "CREATE TABLE character_spell (
            guid BIGINT UNSIGNED NOT NULL,
            spell INT UNSIGNED NOT NULL,
            active TINYINT UNSIGNED NOT NULL DEFAULT 1,
            disabled TINYINT UNSIGNED NOT NULL DEFAULT 0,
            PRIMARY KEY (guid, spell)
        ) ENGINE=InnoDB",
        "CREATE TABLE character_spell_favorite (
            guid BIGINT UNSIGNED NOT NULL,
            spell INT UNSIGNED NOT NULL,
            PRIMARY KEY (guid, spell)
        ) ENGINE=InnoDB",
        "CREATE TABLE character_skills (
            guid BIGINT UNSIGNED NOT NULL,
            skill SMALLINT UNSIGNED NOT NULL,
            value SMALLINT UNSIGNED NOT NULL,
            max SMALLINT UNSIGNED NOT NULL,
            professionSlot TINYINT NOT NULL DEFAULT -1,
            PRIMARY KEY (guid, skill)
        ) ENGINE=InnoDB",
        "CREATE TABLE character_reputation (
            guid BIGINT UNSIGNED NOT NULL,
            faction SMALLINT UNSIGNED NOT NULL,
            standing INT NOT NULL DEFAULT 0,
            flags SMALLINT UNSIGNED NOT NULL DEFAULT 0,
            PRIMARY KEY (guid, faction)
        ) ENGINE=InnoDB",
        "CREATE TABLE character_currency (
            CharacterGuid BIGINT UNSIGNED NOT NULL,
            Currency SMALLINT UNSIGNED NOT NULL,
            Quantity INT UNSIGNED NOT NULL,
            WeeklyQuantity INT UNSIGNED NOT NULL,
            TrackedQuantity INT UNSIGNED NOT NULL,
            IncreasedCapQuantity INT UNSIGNED NOT NULL,
            EarnedQuantity INT UNSIGNED NOT NULL,
            Flags TINYINT UNSIGNED NOT NULL,
            PRIMARY KEY (CharacterGuid, Currency)
        ) ENGINE=InnoDB",
        "CREATE TABLE account_tutorial (
            accountId INT UNSIGNED PRIMARY KEY,
            tut0 INT UNSIGNED NOT NULL DEFAULT 0,
            tut1 INT UNSIGNED NOT NULL DEFAULT 0,
            tut2 INT UNSIGNED NOT NULL DEFAULT 0,
            tut3 INT UNSIGNED NOT NULL DEFAULT 0,
            tut4 INT UNSIGNED NOT NULL DEFAULT 0,
            tut5 INT UNSIGNED NOT NULL DEFAULT 0,
            tut6 INT UNSIGNED NOT NULL DEFAULT 0,
            tut7 INT UNSIGNED NOT NULL DEFAULT 0
        ) ENGINE=InnoDB",
    ] {
        sqlx::query(ddl).execute(pool).await?;
    }

    for guid in 1..=SESSION_COUNT {
        sqlx::query(
            "INSERT INTO characters (guid, account, online, exploredZones) VALUES (?, ?, 1, '')",
        )
        .bind(guid)
        .bind(guid as u32)
        .execute(pool)
        .await?;
    }
    Ok(())
}

async fn run_concurrent_wave(
    adapter: &Arc<MariaDbPlayerLifecycleAdapterLikeCpp>,
    requests: Vec<PlayerCharacterSaveRequestLikeCpp>,
) -> Result<Vec<(u64, PersistenceOutcomeLikeCpp)>> {
    let mut set = JoinSet::new();
    for request in requests {
        let adapter = Arc::clone(adapter);
        let guid = request.player_guid;
        set.spawn(async move {
            let result = adapter.save_character_like_cpp(request).await;
            (guid, result.outcome)
        });
    }
    let mut outcomes = Vec::with_capacity(SESSION_COUNT as usize);
    while let Some(joined) = set.join_next().await {
        outcomes.push(joined?);
    }
    outcomes.sort_by_key(|(guid, _)| *guid);
    Ok(outcomes)
}

async fn save_waves_epoch(
    db: Arc<CharacterDatabase>,
    adapter: Arc<MariaDbPlayerLifecycleAdapterLikeCpp>,
) -> Result<()> {
    create_disposable_schema(db.pool()).await?;

    // Wave 1: 8 sessions run their first periodic save concurrently.
    let wave1 = (1..=SESSION_COUNT)
        .map(|guid| {
            periodic_save_request(
                guid,
                1,
                PlayerSpellStateLikeCpp::New,
                None,
                PlayerCurrencySaveKindLikeCpp::New,
                false,
            )
        })
        .collect();
    for (guid, outcome) in run_concurrent_wave(&adapter, wave1).await? {
        ensure!(
            matches!(outcome, PersistenceOutcomeLikeCpp::Applied { .. }),
            "wave 1 periodic save for guid {guid} failed: {outcome:?}"
        );
    }

    // Negative control: force character 8's wave 2 transaction to roll back on
    // the final tutorial write while characters 1..=7 commit concurrently.
    sqlx::query(
        "CREATE TRIGGER fail_char8_wave2 BEFORE UPDATE ON account_tutorial
         FOR EACH ROW
         BEGIN
             IF NEW.accountId = 8 AND NEW.tut0 = 2 THEN
                 SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'injected periodic-save rollback';
             END IF;
         END",
    )
    .execute(db.pool())
    .await?;

    let wave2 = (1..=SESSION_COUNT)
        .map(|guid| {
            periodic_save_request(
                guid,
                2,
                PlayerSpellStateLikeCpp::Changed,
                Some(PlayerSpellSaveLikeCpp {
                    spell_id: 2000 + guid as i32,
                    active: true,
                    disabled: false,
                    dependent: false,
                    favorite: false,
                    state: PlayerSpellStateLikeCpp::New,
                }),
                PlayerCurrencySaveKindLikeCpp::Changed,
                true,
            )
        })
        .collect();
    for (guid, outcome) in run_concurrent_wave(&adapter, wave2).await? {
        if guid == ROLLBACK_CHAR_GUID {
            ensure!(
                matches!(outcome, PersistenceOutcomeLikeCpp::Failed { .. }),
                "expected injected wave 2 rollback for guid 8, got {outcome:?}"
            );
        } else {
            ensure!(
                matches!(outcome, PersistenceOutcomeLikeCpp::Applied { .. }),
                "wave 2 periodic save for guid {guid} failed: {outcome:?}"
            );
        }
    }

    // Verify character 8's wave 2 rolled back atomically: all wave 1 rows remain intact
    // and wave 2's extra spell 2008 was NOT leaked.
    let (char8_level, char8_money): (u8, u64) =
        sqlx::query_as("SELECT level, money FROM characters WHERE guid = 8")
            .fetch_one(db.pool())
            .await?;
    ensure!(char8_level == 11 && char8_money == 8_250);
    let leaked_spell: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM character_spell WHERE guid = 8 AND spell = 2008")
            .fetch_one(db.pool())
            .await?;
    ensure!(
        leaked_spell == 0,
        "rolled-back wave 2 must not leak partial spell insert"
    );

    // Wave 3: remove fault and commit all 8 sessions concurrently.
    // For character 8, spell 2008 is still New because wave 2 rolled back;
    // for characters 1..=7, spell 2000+guid was committed in wave 2 so wave 3 updates it.
    sqlx::query("DROP TRIGGER fail_char8_wave2")
        .execute(db.pool())
        .await?;

    let wave3 = (1..=SESSION_COUNT)
        .map(|guid| {
            let extra_state = if guid == ROLLBACK_CHAR_GUID {
                PlayerSpellStateLikeCpp::New
            } else {
                PlayerSpellStateLikeCpp::Changed
            };
            periodic_save_request(
                guid,
                3,
                PlayerSpellStateLikeCpp::Changed,
                Some(PlayerSpellSaveLikeCpp {
                    spell_id: 2000 + guid as i32,
                    active: true,
                    disabled: false,
                    dependent: false,
                    favorite: true,
                    state: extra_state,
                }),
                PlayerCurrencySaveKindLikeCpp::Changed,
                true,
            )
        })
        .collect();
    for (guid, outcome) in run_concurrent_wave(&adapter, wave3).await? {
        ensure!(
            matches!(outcome, PersistenceOutcomeLikeCpp::Applied { .. }),
            "wave 3 periodic save for guid {guid} failed: {outcome:?}"
        );
    }
    Ok(())
}

async fn restart_verify_epoch(db: Arc<CharacterDatabase>) -> Result<()> {
    for guid in 1..=SESSION_COUNT {
        let (online, x, y, z, level, xp, money, totaltime, leveltime): (
            u8,
            f32,
            f32,
            f32,
            u8,
            u32,
            u64,
            u32,
            u32,
        ) = sqlx::query_as(
            "SELECT online, position_x, position_y, position_z, level, xp, money, totaltime, leveltime
             FROM characters WHERE guid = ?",
        )
        .bind(guid)
        .fetch_one(db.pool())
        .await?;

        let expected_x = -8900.0_f32 + (guid as f32) * 10.0 + 7.5;
        let expected_y = -130.0_f32 + 4.5;
        ensure!(
            online == 1,
            "guid {guid} should still have online=1 (no logout save ran)"
        );
        ensure!(
            (x - expected_x).abs() < 1e-3
                && (y - expected_y).abs() < 1e-3
                && (z - 83.5).abs() < 1e-3
        );
        ensure!(level == 13 && xp == 300 + guid as u32 && money == 1_000 * guid + 750);
        ensure!(totaltime == 690 + guid as u32 && leveltime == 210);

        let spell_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM character_spell WHERE guid = ?")
                .bind(guid)
                .fetch_one(db.pool())
                .await?;
        ensure!(spell_count == 2, "guid {guid} expected 2 persisted spells");

        let fav_spell: u32 =
            sqlx::query_scalar("SELECT spell FROM character_spell_favorite WHERE guid = ?")
                .bind(guid)
                .fetch_one(db.pool())
                .await?;
        ensure!(fav_spell == 2000 + guid as u32);

        let skill_value: u16 =
            sqlx::query_scalar("SELECT value FROM character_skills WHERE guid = ? AND skill = 164")
                .bind(guid)
                .fetch_one(db.pool())
                .await?;
        ensure!(skill_value == (65 + guid as u32) as u16);

        let standing: i32 = sqlx::query_scalar(
            "SELECT standing FROM character_reputation WHERE guid = ? AND faction = 72",
        )
        .bind(guid)
        .fetch_one(db.pool())
        .await?;
        ensure!(standing == 3300 + guid as i32);

        let quantity: u32 = sqlx::query_scalar(
            "SELECT Quantity FROM character_currency WHERE CharacterGuid = ? AND Currency = 42",
        )
        .bind(guid)
        .fetch_one(db.pool())
        .await?;
        ensure!(quantity == 30 + guid as u32);

        let (tut0, tut1): (u32, u32) =
            sqlx::query_as("SELECT tut0, tut1 FROM account_tutorial WHERE accountId = ?")
                .bind(guid as u32)
                .fetch_one(db.pool())
                .await?;
        ensure!(tut0 == 3 && tut1 == guid as u32);
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires a disposable MariaDB Unix socket in RUSTYCORE_PERIODIC_SAVE_TEST_SOCKET"]
async fn concurrent_periodic_saves_survive_process_restart() -> Result<()> {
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
        let login_db = Arc::new(LoginDatabase::open(&url).await?);
        let world_db = Arc::new(WorldDatabase::open(&url).await?);
        let adapter = Arc::new(MariaDbPlayerLifecycleAdapterLikeCpp::new(
            Arc::clone(&db),
            login_db,
            world_db,
        ));
        return match epoch.as_str() {
            "save_waves" => save_waves_epoch(db, adapter).await,
            "restart_verify" => restart_verify_epoch(db).await,
            other => anyhow::bail!("unknown epoch {other}"),
        };
    }

    let server =
        MySqlPool::connect_with(MySqlConnectOptions::new().username(&user).socket(&socket)).await?;
    let schema = format!("rustycore_periodic_save_it_{}", std::process::id());
    sqlx::query(&format!("CREATE DATABASE `{schema}`"))
        .execute(&server)
        .await?;
    let result = (|| -> Result<()> {
        for epoch in ["save_waves", "restart_verify"] {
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
