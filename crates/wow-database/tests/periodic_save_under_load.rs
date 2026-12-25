// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Cross-process verification of concurrent `Player::SaveToDB` periodic saves
//! against disposable InnoDB tables (#47).
//!
//! Exercises 8 parallel character sessions executing multi-wave full saves
//! through `MariaDbPlayerLifecycleAdapterLikeCpp::save_character_like_cpp`
//! across character scalars, spells/favorites, skills, reputations, currencies,
//! inventory items, quest statuses/objectives, equipment sets, CUF profiles and
//! tutorials — including an injected rollback negative control on one character
//! during concurrent writes, followed by a fresh child process verifying that
//! every committed periodic save survived without a logout save.

use std::{env, process::Command, sync::Arc};

use anyhow::{Context, Result, ensure};
use sqlx::{MySqlPool, mysql::MySqlConnectOptions};
use tokio::task::JoinSet;
use wow_database::player::lifecycle_adapter::MariaDbPlayerLifecycleAdapterLikeCpp;
use wow_database::{CharacterDatabase, LoginDatabase, WorldDatabase};
use wow_persistence::{
    PersistenceOutcomeLikeCpp, PlayerCharacterSaveRequestLikeCpp,
    PlayerCharacterSnapshotSaveLikeCpp, PlayerCufProfileSaveLikeCpp,
    PlayerCufProfileSlotSaveLikeCpp, PlayerCurrencySaveKindLikeCpp,
    PlayerCurrencySaveRequestLikeCpp, PlayerCurrencySaveRowLikeCpp, PlayerEquipmentSetSaveLikeCpp,
    PlayerEquipmentSetStateLikeCpp, PlayerEquipmentSetTypeLikeCpp, PlayerItemSaveLikeCpp,
    PlayerItemSaveStateLikeCpp, PlayerLifecyclePortLikeCpp, PlayerPlayedTimeSaveLikeCpp,
    PlayerPositionSaveLikeCpp, PlayerQuestStatusPersistenceRequestLikeCpp,
    PlayerReputationSaveLikeCpp, PlayerSkillSaveLikeCpp, PlayerSpellSaveGroupLikeCpp,
    PlayerSpellSaveLikeCpp, PlayerSpellStateLikeCpp, PlayerTraitConfigSaveMutationLikeCpp,
    PlayerTraitEntrySaveLikeCpp, PlayerTutorialsSaveLikeCpp, QuestObjectiveCountPersistenceLikeCpp,
    QuestStatusPersistenceLikeCpp,
};

const TEST: &str = "concurrent_periodic_saves_survive_process_restart";
const SOCKET_ENV: &str = "RUSTYCORE_PERIODIC_SAVE_TEST_SOCKET";
const EPOCH_ENV: &str = "RUSTYCORE_PERIODIC_SAVE_TEST_EPOCH";
const SCHEMA_ENV: &str = "RUSTYCORE_PERIODIC_SAVE_TEST_SCHEMA";
const SESSION_COUNT: u64 = 8;
const ROLLBACK_CHAR_GUID: u64 = 8;

struct WaveParams {
    wave: u32,
    spell_state: PlayerSpellStateLikeCpp,
    extra_spell: Option<PlayerSpellSaveLikeCpp>,
    item_state: PlayerItemSaveStateLikeCpp,
    removed_temp_item: bool,
    equip_set_state: PlayerEquipmentSetStateLikeCpp,
    currency_kind: PlayerCurrencySaveKindLikeCpp,
    tutorials_persisted: bool,
}

fn periodic_save_request(guid: u64, params: &WaveParams) -> PlayerCharacterSaveRequestLikeCpp {
    let wave = params.wave;
    let mut spells = vec![PlayerSpellSaveLikeCpp {
        spell_id: 1000 + guid as i32,
        active: true,
        disabled: false,
        dependent: false,
        favorite: wave % 2 == 0,
        state: params.spell_state,
    }];
    if let Some(extra) = params.extra_spell {
        spells.push(extra);
    }

    let primary_item_guid = 50_000 + guid * 10;
    let temp_item_guid = 50_000 + guid * 10 + 1;
    let mut inventory_items = vec![PlayerItemSaveLikeCpp {
        state: params.item_state,
        item_guid: primary_item_guid,
        item_entry: 6948,
        owner_guid: guid,
        creator_guid: 0,
        gift_creator_guid: 0,
        count: wave,
        expiration: 0,
        charges: "0 0 0 0 0".into(),
        dynamic_flags: 1,
        enchantments: String::new(),
        durability: 100 - wave * 5,
        played_time: 30 * wave,
        text: String::new(),
        battle_pet_species_id: 0,
        battle_pet_breed_data: 0,
        battle_pet_level: 0,
        battle_pet_display_id: 0,
        random_properties_id: 0,
        property_seed: 0,
        context: 0,
        bag_guid: 0,
        slot: 23,
        gems: None,
        transmog: None,
        wrapped: false,
    }];
    if wave == 1 {
        inventory_items.push(PlayerItemSaveLikeCpp {
            state: PlayerItemSaveStateLikeCpp::New,
            item_guid: temp_item_guid,
            item_entry: 159,
            owner_guid: guid,
            creator_guid: 0,
            gift_creator_guid: 0,
            count: 2,
            expiration: 0,
            charges: "0 0 0 0 0".into(),
            dynamic_flags: 0,
            enchantments: String::new(),
            durability: 0,
            played_time: 0,
            text: String::new(),
            battle_pet_species_id: 0,
            battle_pet_breed_data: 0,
            battle_pet_level: 0,
            battle_pet_display_id: 0,
            random_properties_id: 0,
            property_seed: 0,
            context: 0,
            bag_guid: 0,
            slot: 24,
            gems: None,
            transmog: None,
            wrapped: false,
        });
    } else if params.removed_temp_item {
        inventory_items.push(PlayerItemSaveLikeCpp {
            state: PlayerItemSaveStateLikeCpp::Removed,
            item_guid: temp_item_guid,
            item_entry: 159,
            owner_guid: guid,
            creator_guid: 0,
            gift_creator_guid: 0,
            count: 0,
            expiration: 0,
            charges: String::new(),
            dynamic_flags: 0,
            enchantments: String::new(),
            durability: 0,
            played_time: 0,
            text: String::new(),
            battle_pet_species_id: 0,
            battle_pet_breed_data: 0,
            battle_pet_level: 0,
            battle_pet_display_id: 0,
            random_properties_id: 0,
            property_seed: 0,
            context: 0,
            bag_guid: 0,
            slot: 24,
            gems: None,
            transmog: None,
            wrapped: false,
        });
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
            active_talent_group: 0,
            bonus_talent_groups: 0,
            explored_zones: "0 0 0 0".into(),
            dungeon_difficulty: 1,
            raid_difficulty: 14,
            legacy_raid_difficulty: 3,
            at_login_flags: 0,
            death_expire_time: 0,
        },
        item_durability: None,
        inventory_items: Some(inventory_items),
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
                kind: params.currency_kind,
            }],
        }),
        resurrection_sickness: None,
        ghost_wisp: None,
        general_auras: None,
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
        equipment_sets: Some(vec![PlayerEquipmentSetSaveLikeCpp {
            set_guid: 90_000 + guid,
            set_id: 0,
            set_type: PlayerEquipmentSetTypeLikeCpp::Equipment,
            state: params.equip_set_state,
            name: format!("Wave{wave}Set{guid}"),
            icon: "INV_Misc_QuestionMark".into(),
            ignore_mask: wave,
            assigned_spec_index: -1,
            pieces: vec![0; 19],
            appearances: Vec::new(),
            enchants: [0, 0],
        }]),
        void_storage: None,
        quest_statuses: Some(vec![PlayerQuestStatusPersistenceRequestLikeCpp::Save {
            owner_guid: guid,
            status: QuestStatusPersistenceLikeCpp {
                quest_id: 783,
                status: 3,
                explored: wave >= 2,
                accept_time_secs: 1_795_900_000,
                end_time_secs: 0,
                objectives: vec![QuestObjectiveCountPersistenceLikeCpp {
                    objective_index: 0,
                    count: (wave as i32) * 2 + guid as i32,
                }],
            },
        }]),
        tutorials: Some(PlayerTutorialsSaveLikeCpp {
            tutorials: [wave, guid as u32, 0, 0, 0, 0, 0, 0],
            already_persisted: params.tutorials_persisted,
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
        cuf_profiles: Some(vec![PlayerCufProfileSlotSaveLikeCpp {
            profile_id: 0,
            profile: Some(PlayerCufProfileSaveLikeCpp {
                profile_name: format!("Primary{wave}"),
                frame_height: 36,
                frame_width: 72 + (wave as u16) * 4,
                sort_by: 0,
                health_text: 1,
                bool_options: 1,
                top_point: 0,
                bottom_point: 0,
                left_point: 0,
                top_offset: 0,
                bottom_offset: 0,
                left_offset: 0,
            }),
        }]),
        trait_configs: {
            let mut mutations = vec![PlayerTraitConfigSaveMutationLikeCpp::Changed {
                trait_config_id: 10,
                config_type: 1,
                chr_specialization_id: 71,
                combat_config_flags: 4,
                local_identifier: wave as i32,
                skill_line_id: 0,
                trait_system_id: 0,
                name: format!("Wave{wave}Build{guid}"),
                entries: vec![PlayerTraitEntrySaveLikeCpp {
                    trait_node_id: 5000 + guid as i32,
                    trait_node_entry_id: 6000 + guid as i32,
                    rank: wave as i32,
                    granted_ranks: 1,
                }],
            }];
            if params.removed_temp_item {
                mutations.push(PlayerTraitConfigSaveMutationLikeCpp::Removed {
                    trait_config_id: 99,
                });
            } else {
                mutations.push(PlayerTraitConfigSaveMutationLikeCpp::Changed {
                    trait_config_id: 99,
                    config_type: 2,
                    chr_specialization_id: 0,
                    combat_config_flags: 0,
                    local_identifier: 0,
                    skill_line_id: 164,
                    trait_system_id: 0,
                    name: format!("TempProf{wave}"),
                    entries: Vec::new(),
                });
            }
            mutations
        },
        stats: None,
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
        "CREATE TABLE character_inventory (
            guid BIGINT UNSIGNED NOT NULL,
            bag BIGINT UNSIGNED NOT NULL DEFAULT 0,
            slot TINYINT UNSIGNED NOT NULL DEFAULT 0,
            item BIGINT UNSIGNED NOT NULL,
            PRIMARY KEY (item),
            KEY idx_guid (guid)
        ) ENGINE=InnoDB",
        "CREATE TABLE item_instance (
            guid BIGINT UNSIGNED PRIMARY KEY,
            itemEntry INT UNSIGNED NOT NULL DEFAULT 0,
            owner_guid BIGINT UNSIGNED NOT NULL DEFAULT 0,
            creatorGuid BIGINT UNSIGNED NOT NULL DEFAULT 0,
            giftCreatorGuid BIGINT UNSIGNED NOT NULL DEFAULT 0,
            count INT UNSIGNED NOT NULL DEFAULT 1,
            duration INT NOT NULL DEFAULT 0,
            charges TINYTEXT NOT NULL,
            flags INT UNSIGNED NOT NULL DEFAULT 0,
            enchantments TEXT NOT NULL,
            durability SMALLINT UNSIGNED NOT NULL DEFAULT 0,
            playedTime INT UNSIGNED NOT NULL DEFAULT 0,
            text TEXT NOT NULL,
            battlePetSpeciesId INT UNSIGNED NOT NULL DEFAULT 0,
            battlePetBreedData INT UNSIGNED NOT NULL DEFAULT 0,
            battlePetLevel SMALLINT UNSIGNED NOT NULL DEFAULT 0,
            battlePetDisplayId INT UNSIGNED NOT NULL DEFAULT 0,
            randomPropertiesId INT NOT NULL DEFAULT 0,
            randomPropertiesSeed INT NOT NULL DEFAULT 0,
            context TINYINT UNSIGNED NOT NULL DEFAULT 0
        ) ENGINE=InnoDB",
        "CREATE TABLE item_instance_gems (
            itemGuid BIGINT UNSIGNED PRIMARY KEY
        ) ENGINE=InnoDB",
        "CREATE TABLE item_instance_transmog (
            itemGuid BIGINT UNSIGNED PRIMARY KEY
        ) ENGINE=InnoDB",
        "CREATE TABLE character_queststatus (
            guid BIGINT UNSIGNED NOT NULL,
            quest INT UNSIGNED NOT NULL,
            status TINYINT UNSIGNED NOT NULL DEFAULT 0,
            explored TINYINT UNSIGNED NOT NULL DEFAULT 0,
            acceptTime BIGINT NOT NULL DEFAULT 0,
            endTime BIGINT NOT NULL DEFAULT 0,
            PRIMARY KEY (guid, quest)
        ) ENGINE=InnoDB",
        "CREATE TABLE character_queststatus_objectives (
            guid BIGINT UNSIGNED NOT NULL,
            quest INT UNSIGNED NOT NULL,
            objective TINYINT UNSIGNED NOT NULL,
            data INT NOT NULL DEFAULT 0,
            PRIMARY KEY (guid, quest, objective)
        ) ENGINE=InnoDB",
        "CREATE TABLE character_equipmentsets (
            guid BIGINT UNSIGNED NOT NULL,
            setguid BIGINT UNSIGNED PRIMARY KEY,
            setindex TINYINT UNSIGNED NOT NULL,
            name VARCHAR(31) NOT NULL,
            iconname VARCHAR(100) NOT NULL,
            ignore_mask INT UNSIGNED NOT NULL DEFAULT 0,
            AssignedSpecIndex INT NOT NULL DEFAULT -1,
            item0 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item1 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item2 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item3 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item4 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item5 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item6 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item7 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item8 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item9 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item10 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item11 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item12 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item13 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item14 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item15 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item16 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item17 BIGINT UNSIGNED NOT NULL DEFAULT 0,
            item18 BIGINT UNSIGNED NOT NULL DEFAULT 0
        ) ENGINE=InnoDB",
        "CREATE TABLE character_cuf_profiles (
            guid BIGINT UNSIGNED NOT NULL,
            id TINYINT UNSIGNED NOT NULL,
            name VARCHAR(12) NOT NULL,
            frameHeight SMALLINT UNSIGNED NOT NULL,
            frameWidth SMALLINT UNSIGNED NOT NULL,
            sortBy TINYINT UNSIGNED NOT NULL,
            healthText TINYINT UNSIGNED NOT NULL,
            boolOptions INT UNSIGNED NOT NULL,
            topPoint TINYINT UNSIGNED NOT NULL,
            bottomPoint TINYINT UNSIGNED NOT NULL,
            leftPoint TINYINT UNSIGNED NOT NULL,
            topOffset SMALLINT UNSIGNED NOT NULL,
            bottomOffset SMALLINT UNSIGNED NOT NULL,
            leftOffset SMALLINT UNSIGNED NOT NULL,
            PRIMARY KEY (guid, id)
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
        "CREATE TABLE character_trait_config (
            guid BIGINT UNSIGNED NOT NULL,
            traitConfigId INT NOT NULL,
            type INT NOT NULL,
            chrSpecializationId INT NULL,
            combatConfigFlags INT NULL,
            localIdentifier INT NULL,
            skillLineId INT NULL,
            traitSystemId INT NULL,
            name VARCHAR(255) NOT NULL DEFAULT '',
            PRIMARY KEY (guid, traitConfigId)
        ) ENGINE=InnoDB",
        "CREATE TABLE character_trait_entry (
            guid BIGINT UNSIGNED NOT NULL,
            traitConfigId INT NOT NULL,
            traitNodeId INT NOT NULL,
            traitNodeEntryId INT NOT NULL,
            `rank` INT NOT NULL DEFAULT 0,
            grantedRanks INT NOT NULL DEFAULT 0,
            PRIMARY KEY (guid, traitConfigId, traitNodeId, traitNodeEntryId)
        ) ENGINE=InnoDB",
        "CREATE TABLE character_action (
            guid BIGINT UNSIGNED NOT NULL,
            spec TINYINT UNSIGNED NOT NULL DEFAULT 0,
            traitConfigId INT NOT NULL DEFAULT 0,
            button TINYINT UNSIGNED NOT NULL DEFAULT 0,
            action INT UNSIGNED NOT NULL DEFAULT 0,
            type TINYINT UNSIGNED NOT NULL DEFAULT 0,
            PRIMARY KEY (guid, spec, traitConfigId, button)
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
                &WaveParams {
                    wave: 1,
                    spell_state: PlayerSpellStateLikeCpp::New,
                    extra_spell: None,
                    item_state: PlayerItemSaveStateLikeCpp::New,
                    removed_temp_item: false,
                    equip_set_state: PlayerEquipmentSetStateLikeCpp::New,
                    currency_kind: PlayerCurrencySaveKindLikeCpp::New,
                    tutorials_persisted: false,
                },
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
    // the tutorial write while characters 1..=7 commit concurrently.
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
                &WaveParams {
                    wave: 2,
                    spell_state: PlayerSpellStateLikeCpp::Changed,
                    extra_spell: Some(PlayerSpellSaveLikeCpp {
                        spell_id: 2000 + guid as i32,
                        active: true,
                        disabled: false,
                        dependent: false,
                        favorite: false,
                        state: PlayerSpellStateLikeCpp::New,
                    }),
                    item_state: PlayerItemSaveStateLikeCpp::Changed,
                    removed_temp_item: false,
                    equip_set_state: PlayerEquipmentSetStateLikeCpp::Changed,
                    currency_kind: PlayerCurrencySaveKindLikeCpp::Changed,
                    tutorials_persisted: true,
                },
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

    // Verify character 8's wave 2 rolled back atomically across every table.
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
    let char8_quest_obj: i32 = sqlx::query_scalar(
        "SELECT data FROM character_queststatus_objectives WHERE guid = 8 AND quest = 783 AND objective = 0",
    )
    .fetch_one(db.pool())
    .await?;
    ensure!(
        char8_quest_obj == 10,
        "rolled-back wave 2 must keep wave 1 quest objective count (10), got {char8_quest_obj}"
    );
    let char8_item_count: u32 =
        sqlx::query_scalar("SELECT count FROM item_instance WHERE guid = 50080")
            .fetch_one(db.pool())
            .await?;
    ensure!(
        char8_item_count == 1,
        "rolled-back wave 2 must keep wave 1 item count (1), got {char8_item_count}"
    );

    // Wave 3: remove fault and commit all 8 sessions concurrently (also deleting temp item).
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
                &WaveParams {
                    wave: 3,
                    spell_state: PlayerSpellStateLikeCpp::Changed,
                    extra_spell: Some(PlayerSpellSaveLikeCpp {
                        spell_id: 2000 + guid as i32,
                        active: true,
                        disabled: false,
                        dependent: false,
                        favorite: true,
                        state: extra_state,
                    }),
                    item_state: PlayerItemSaveStateLikeCpp::Changed,
                    removed_temp_item: true,
                    equip_set_state: PlayerEquipmentSetStateLikeCpp::Changed,
                    currency_kind: PlayerCurrencySaveKindLikeCpp::Changed,
                    tutorials_persisted: true,
                },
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

        // Inventory: primary item updated to count=3, durability=85; temp item deleted cleanly.
        let primary_item_guid = 50_000 + guid * 10;
        let temp_item_guid = 50_000 + guid * 10 + 1;
        let (count, durability): (u32, u16) =
            sqlx::query_as("SELECT count, durability FROM item_instance WHERE guid = ?")
                .bind(primary_item_guid)
                .fetch_one(db.pool())
                .await?;
        ensure!(count == 3 && durability == 85);
        let temp_left: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM character_inventory WHERE guid = ? AND item = ?",
        )
        .bind(guid)
        .bind(temp_item_guid)
        .fetch_one(db.pool())
        .await?;
        ensure!(
            temp_left == 0,
            "removed temp item must not remain in inventory"
        );
        let temp_instance_left: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM item_instance WHERE guid = ?")
                .bind(temp_item_guid)
                .fetch_one(db.pool())
                .await?;
        ensure!(
            temp_instance_left == 0,
            "removed temp item_instance must be deleted"
        );

        // Quest status & objectives.
        let (q_status, q_explored): (u8, u8) = sqlx::query_as(
            "SELECT status, explored FROM character_queststatus WHERE guid = ? AND quest = 783",
        )
        .bind(guid)
        .fetch_one(db.pool())
        .await?;
        ensure!(q_status == 3 && q_explored == 1);
        let q_obj: i32 = sqlx::query_scalar(
            "SELECT data FROM character_queststatus_objectives WHERE guid = ? AND quest = 783 AND objective = 0",
        )
        .bind(guid)
        .fetch_one(db.pool())
        .await?;
        ensure!(q_obj == 6 + guid as i32);

        // Equipment set.
        let (set_name, ignore_mask): (String, u32) = sqlx::query_as(
            "SELECT name, ignore_mask FROM character_equipmentsets WHERE guid = ? AND setguid = ?",
        )
        .bind(guid)
        .bind(90_000 + guid)
        .fetch_one(db.pool())
        .await?;
        ensure!(set_name == format!("Wave3Set{guid}") && ignore_mask == 3);

        // CUF profile.
        let (cuf_name, frame_width): (String, u16) = sqlx::query_as(
            "SELECT name, frameWidth FROM character_cuf_profiles WHERE guid = ? AND id = 0",
        )
        .bind(guid)
        .fetch_one(db.pool())
        .await?;
        ensure!(cuf_name == "Primary3" && frame_width == 84);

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

        // Trait configs (#524 _SaveTraits): config 10 persisted at wave 3, temp config 99 removed.
        let (trait_name, trait_local_id, trait_skill_line): (String, Option<i32>, Option<i32>) =
            sqlx::query_as(
                "SELECT name, localIdentifier, skillLineId FROM character_trait_config WHERE guid = ? AND traitConfigId = 10",
            )
            .bind(guid)
            .fetch_one(db.pool())
            .await?;
        ensure!(
            trait_name == format!("Wave3Build{guid}")
                && trait_local_id == Some(3)
                && trait_skill_line.is_none()
        );
        let (trait_rank, trait_granted): (i32, i32) = sqlx::query_as(
            "SELECT `rank`, grantedRanks FROM character_trait_entry WHERE guid = ? AND traitConfigId = 10",
        )
        .bind(guid)
        .fetch_one(db.pool())
        .await?;
        ensure!(trait_rank == 3 && trait_granted == 1);
        let removed_trait_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM character_trait_config WHERE guid = ? AND traitConfigId = 99",
        )
        .bind(guid)
        .fetch_one(db.pool())
        .await?;
        ensure!(
            removed_trait_count == 0,
            "removed trait config 99 must be deleted for guid {guid}"
        );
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
