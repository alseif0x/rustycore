//! MariaDB adapter for C++ character-list administration.

use std::sync::Arc;

use wow_persistence::{
    CharacterAdministrationLoadOutcomeLikeCpp as LoadOutcome,
    CharacterAdministrationMutationOutcomeLikeCpp as MutationOutcome,
    CharacterAdministrationPersistencePortLikeCpp, CharacterCreatePersistenceRequestLikeCpp,
    CharacterCustomizationPersistenceLikeCpp, CharacterCustomizeCandidateLikeCpp,
    CharacterDeletedInfoLikeCpp, CharacterRaceOrFactionChangeCommitLikeCpp,
    CharacterRenameCandidateLikeCpp, PersistenceFutureLikeCpp,
};

use crate::{
    CharStatements, CharacterDatabase, LoginDatabase, LoginStatements, SqlTransaction,
    WorldDatabase, WorldStatements,
};
use crate::{CharacterIdentityCacheEntryLikeCpp, CharacterIdentityCacheLikeCpp};

const CLASS_DEATH_KNIGHT_LIKE_CPP: u8 = 6;
const DEFAULT_START_PLAYER_LEVEL_LIKE_CPP: u8 = 1;
const DEFAULT_START_HEROIC_PLAYER_LEVEL_LIKE_CPP: u8 = 55;

/// C++ `Player::GetStartLevel` (`Player.cpp:22993-23027`): Death Knights spawn
/// at `CONFIG_START_DEATH_KNIGHT_PLAYER_LEVEL` (`StartHeroicPlayerLevel`, default 55),
/// while non-heroic WotLK classes spawn at level 1.
pub(crate) const fn starting_level_for_class_like_cpp(
    class: u8,
    start_heroic_player_level: u8,
) -> u8 {
    if class == CLASS_DEATH_KNIGHT_LIKE_CPP {
        if start_heroic_player_level == 0 {
            DEFAULT_START_HEROIC_PLAYER_LEVEL_LIKE_CPP
        } else {
            start_heroic_player_level
        }
    } else {
        DEFAULT_START_PLAYER_LEVEL_LIKE_CPP
    }
}

pub struct MariaDbCharacterAdministrationPersistenceAdapterLikeCpp {
    character_db: Arc<CharacterDatabase>,
    world_db: Arc<WorldDatabase>,
    login_db: Option<Arc<LoginDatabase>>,
    identity_cache: Arc<CharacterIdentityCacheLikeCpp>,
    start_heroic_player_level: u8,
}

impl MariaDbCharacterAdministrationPersistenceAdapterLikeCpp {
    pub fn new(
        character_db: Arc<CharacterDatabase>,
        world_db: Arc<WorldDatabase>,
        identity_cache: Arc<CharacterIdentityCacheLikeCpp>,
    ) -> Self {
        Self {
            character_db,
            world_db,
            login_db: None,
            identity_cache,
            start_heroic_player_level: DEFAULT_START_HEROIC_PLAYER_LEVEL_LIKE_CPP,
        }
    }

    #[must_use]
    pub fn with_start_heroic_player_level_like_cpp(mut self, level: u8) -> Self {
        self.start_heroic_player_level = level.max(1);
        self
    }

    #[must_use]
    pub fn with_login_db_like_cpp(mut self, login_db: Arc<LoginDatabase>) -> Self {
        self.login_db = Some(login_db);
        self
    }
}

impl CharacterAdministrationPersistencePortLikeCpp
    for MariaDbCharacterAdministrationPersistenceAdapterLikeCpp
{
    fn find_character_name_like_cpp(
        &self,
        name: &str,
    ) -> PersistenceFutureLikeCpp<'_, LoadOutcome<()>> {
        let name = name.to_owned();
        Box::pin(async move {
            let mut statement = self.character_db.prepare(CharStatements::SEL_CHECK_NAME);
            statement.set_string(0, &name);
            match self.character_db.query(&statement).await {
                Ok(result) if result.is_empty() => LoadOutcome::NotFound,
                Ok(_) => LoadOutcome::Loaded(()),
                Err(error) => LoadOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_account_character_count_like_cpp(
        &self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, LoadOutcome<u64>> {
        Box::pin(async move {
            let mut statement = self.character_db.prepare(CharStatements::SEL_SUM_CHARS);
            statement.set_u32(0, account_id);
            match self.character_db.query(&statement).await {
                Ok(result) if result.is_empty() => LoadOutcome::NotFound,
                Ok(result) => LoadOutcome::Loaded(result.try_read(0).unwrap_or(0)),
                Err(error) => LoadOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn create_character_like_cpp(
        &self,
        request: CharacterCreatePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MutationOutcome> {
        Box::pin(async move {
            let start_level =
                starting_level_for_class_like_cpp(request.class, self.start_heroic_player_level);
            let mut statement = self.character_db.prepare(CharStatements::INS_CHARACTER);
            statement.set_u64(0, request.guid);
            statement.set_u32(1, request.account_id);
            statement.set_string(2, &request.name);
            statement.set_u8(3, request.race);
            statement.set_u8(4, request.class);
            statement.set_u8(5, request.sex);
            statement.set_u8(6, start_level);
            statement.set_u64(7, 0);
            statement.set_u64(8, 0);
            statement.set_u32(9, 16);
            statement.set_u32(10, 0);
            statement.set_u8(11, request.rest_state);
            statement.set_u32(12, 0);
            statement.set_u32(13, 0);
            statement.set_i32(14, request.map_id);
            statement.set_u32(15, 0);
            statement.set_u8(16, 0);
            statement.set_u8(17, 0);
            statement.set_u8(18, 0);
            statement.set_f32(19, request.position[0]);
            statement.set_f32(20, request.position[1]);
            statement.set_f32(21, request.position[2]);
            statement.set_f32(22, request.position[3]);
            for index in 23..=26 {
                statement.set_f32(index, 0.0);
            }
            statement.set_u64(27, 0);
            statement.set_string(28, "");
            statement.set_i64(29, request.create_time);
            statement.set_u8(30, 0);
            statement.set_u8(31, 0);
            statement.set_u32(32, 0);
            statement.set_u32(33, 0);
            statement.set_f32(34, 0.0);
            statement.set_u64(35, request.create_time.max(0) as u64);
            statement.set_u8(36, 0);
            statement.set_u32(37, 0);
            statement.set_u32(38, 0);
            statement.set_u8(39, 0);
            statement.set_u8(40, 0);
            statement.set_u32(41, 0);
            statement.set_u32(42, 0);
            statement.set_u32(43, 0x20);
            statement.set_u32(44, 0);
            statement.set_string(45, "");
            for index in 46..=49 {
                statement.set_u32(index, 0);
            }
            statement.set_i32(50, 0);
            statement.set_u8(51, 0);
            statement.set_u32(52, request.health);
            statement.set_u32(53, request.power1);
            for index in 54..=64 {
                statement.set_u32(index, 0);
            }
            statement.set_string(65, "");
            // equipmentCache (param 66): starting-gear visuals from create
            statement.set_string(66, &request.equipment_cache);
            statement.set_string(67, "");
            statement.set_u8(68, 0);
            statement.set_u32(69, request.last_login_build);

            if let Err(error) = self.character_db.execute(&statement).await {
                return MutationOutcome::Failed {
                    reason: error.to_string(),
                };
            }

            if request.zone > 0 {
                let mut upd_zone = self.character_db.prepare(CharStatements::UPD_ZONE);
                upd_zone.set_u16(0, request.zone.min(u32::from(u16::MAX)) as u16);
                upd_zone.set_u64(1, request.guid);
                let _ = self.character_db.execute(&upd_zone).await;
            }

            // Preserve the existing best-effort order: character, choices,
            // then initial action buttons. C++-parity atomic creation remains
            // a gameplay gap; this boundary extraction does not alter it.
            for customization in &request.customizations {
                let mut statement = self
                    .character_db
                    .prepare(CharStatements::INS_CHAR_CUSTOMIZATION);
                statement.set_u64(0, request.guid);
                statement.set_i32(1, customization.option_id);
                statement.set_i32(2, customization.choice_id);
                let _ = self.character_db.execute(&statement).await;
            }

            for item in &request.starting_items {
                let mut ins_item = self.character_db.prepare(CharStatements::INS_ITEM_INSTANCE);
                ins_item.set_u64(0, item.guid);
                ins_item.set_u32(1, item.item_entry);
                ins_item.set_u64(2, request.guid);
                ins_item.set_u32(3, item.count.max(1));
                ins_item.set_u32(4, item.durability);
                if self.character_db.execute(&ins_item).await.is_ok() {
                    let mut ins_inv = self
                        .character_db
                        .prepare(CharStatements::INS_CHAR_INVENTORY);
                    ins_inv.set_u64(0, request.guid);
                    ins_inv.set_u8(1, item.slot);
                    ins_inv.set_u64(2, item.guid);
                    let _ = self.character_db.execute(&ins_inv).await;
                }
            }

            let action_statement = self
                .world_db
                .prepare(WorldStatements::SEL_PLAYER_CREATEINFO_ACTION);
            if let Ok(mut rows) = self.world_db.query(&action_statement).await {
                if !rows.is_empty() {
                    loop {
                        let race: u8 = rows.read(0);
                        let class: u8 = rows.read(1);
                        // Schema: `button` SMALLINT UNSIGNED, `action` INT UNSIGNED, `type` SMALLINT UNSIGNED.
                        let button: u8 = rows
                            .try_read::<u16>(2)
                            .and_then(|v| u8::try_from(v).ok())
                            .or_else(|| rows.try_read::<u8>(2))
                            .unwrap_or(u8::MAX);
                        let action: i32 = rows
                            .try_read::<u32>(3)
                            .and_then(|v| i32::try_from(v).ok())
                            .or_else(|| rows.try_read::<i32>(3))
                            .unwrap_or(0);
                        let action_type: u8 = rows
                            .try_read::<u16>(4)
                            .and_then(|v| u8::try_from(v).ok())
                            .or_else(|| rows.try_read::<u8>(4))
                            .unwrap_or(0);
                        if race == request.race
                            && class == request.class
                            && action > 0
                            && button != u8::MAX
                        {
                            let mut insert = self
                                .character_db
                                .prepare(CharStatements::INS_CHARACTER_ACTION);
                            insert.set_u64(0, request.guid);
                            insert.set_u8(1, button);
                            insert.set_i32(2, action);
                            insert.set_u8(3, action_type);
                            let _ = self.character_db.execute(&insert).await;
                        }
                        if !rows.next_row() {
                            break;
                        }
                    }
                }
            }
            self.identity_cache
                .upsert(CharacterIdentityCacheEntryLikeCpp {
                    guid_low: request.guid,
                    name: request.name,
                    account_id: request.account_id,
                    race: request.race,
                    class: request.class,
                    sex: request.sex,
                    level: start_level,
                    is_deleted: false,
                });
            MutationOutcome::Applied
        })
    }

    fn delete_owned_character_like_cpp(
        &self,
        guid: u64,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, MutationOutcome> {
        Box::pin(async move {
            let mut check = self
                .character_db
                .prepare(CharStatements::SEL_CHAR_DEL_CHECK);
            check.set_u32(0, guid as u32);
            check.set_u32(1, account_id);
            if let Ok(result) = self.character_db.query(&check).await {
                if result.is_empty() {
                    return MutationOutcome::Failed {
                        reason: "character is not owned by account".into(),
                    };
                }
            }
            let mut statement = self.character_db.prepare(CharStatements::DEL_CHARACTER);
            statement.set_u32(0, guid as u32);
            match self.character_db.execute(&statement).await {
                Ok(_) => {
                    self.identity_cache.remove(guid);
                    MutationOutcome::Applied
                }
                Err(error) => MutationOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_rename_candidate_like_cpp(
        &self,
        guid: u64,
        new_name: &str,
    ) -> PersistenceFutureLikeCpp<'_, LoadOutcome<CharacterRenameCandidateLikeCpp>> {
        let new_name = new_name.to_owned();
        Box::pin(async move {
            let mut statement = self.character_db.prepare(CharStatements::SEL_FREE_NAME);
            statement.set_u64(0, guid);
            statement.set_string(1, &new_name);
            match self.character_db.query(&statement).await {
                Ok(result) if result.is_empty() => LoadOutcome::NotFound,
                Ok(result) => LoadOutcome::Loaded(CharacterRenameCandidateLikeCpp {
                    old_name: result.read_string(0),
                    at_login_flags: result.try_read(1).unwrap_or(0),
                }),
                Err(error) => LoadOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn commit_rename_like_cpp(
        &self,
        guid: u64,
        new_name: &str,
        at_login_flags: u16,
    ) -> PersistenceFutureLikeCpp<'_, MutationOutcome> {
        let new_name = new_name.to_owned();
        Box::pin(async move {
            let mut transaction = SqlTransaction::new();
            let mut update = self
                .character_db
                .prepare(CharStatements::UPD_CHAR_NAME_AT_LOGIN);
            update.set_string(0, &new_name);
            update.set_u16(1, at_login_flags);
            update.set_u64(2, guid);
            transaction.append(update);
            let mut delete = self
                .character_db
                .prepare(CharStatements::DEL_CHAR_DECLINED_NAME);
            delete.set_u64(0, guid);
            transaction.append(delete);
            match self.character_db.commit_transaction(transaction).await {
                Ok(_) => {
                    self.identity_cache.update_name(guid, &new_name);
                    MutationOutcome::Applied
                }
                Err(error) => MutationOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_customize_candidate_like_cpp(
        &self,
        guid: u64,
    ) -> PersistenceFutureLikeCpp<'_, LoadOutcome<CharacterCustomizeCandidateLikeCpp>> {
        Box::pin(async move {
            let mut statement = self
                .character_db
                .prepare(CharStatements::SEL_CHAR_CUSTOMIZE_INFO);
            statement.set_u64(0, guid);
            match self.character_db.query(&statement).await {
                Ok(result) if result.is_empty() => LoadOutcome::NotFound,
                Ok(result) => LoadOutcome::Loaded(CharacterCustomizeCandidateLikeCpp {
                    old_name: result.read_string(0),
                    race: result.try_read(1).unwrap_or(0),
                    class: result.try_read(2).unwrap_or(0),
                    gender: result.try_read(3).unwrap_or(0),
                    at_login_flags: result.try_read(4).unwrap_or(0),
                }),
                Err(error) => LoadOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn commit_customize_like_cpp(
        &self,
        guid: u64,
        name: &str,
        at_login_flags: u16,
        customizations: Vec<CharacterCustomizationPersistenceLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, MutationOutcome> {
        let name = name.to_owned();
        Box::pin(async move {
            let mut transaction = SqlTransaction::new();
            let mut delete = self
                .character_db
                .prepare(CharStatements::DEL_CHARACTER_CUSTOMIZATIONS);
            delete.set_u64(0, guid);
            transaction.append(delete);
            for customization in customizations {
                let mut insert = self
                    .character_db
                    .prepare(CharStatements::INS_CHAR_CUSTOMIZATION);
                insert.set_u64(0, guid);
                insert.set_i32(1, customization.option_id);
                insert.set_i32(2, customization.choice_id);
                transaction.append(insert);
            }
            let mut update = self
                .character_db
                .prepare(CharStatements::UPD_CHAR_NAME_AT_LOGIN);
            update.set_string(0, &name);
            update.set_u16(1, at_login_flags);
            update.set_u64(2, guid);
            transaction.append(update);
            let mut delete_declined = self
                .character_db
                .prepare(CharStatements::DEL_CHAR_DECLINED_NAME);
            delete_declined.set_u64(0, guid);
            transaction.append(delete_declined);
            match self.character_db.commit_transaction(transaction).await {
                Ok(_) => {
                    self.identity_cache.update_name(guid, &name);
                    MutationOutcome::Applied
                }
                Err(error) => MutationOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn commit_race_or_faction_change_like_cpp(
        &self,
        request: CharacterRaceOrFactionChangeCommitLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MutationOutcome> {
        Box::pin(async move {
            let mut transaction = SqlTransaction::new();

            // 1. Name + at_login flags + clear declined names (`CharacterHandler.cpp:2150-2161`).
            let mut update_name = self
                .character_db
                .prepare(CharStatements::UPD_CHAR_NAME_AT_LOGIN);
            update_name.set_string(0, &request.name);
            update_name.set_u16(1, request.at_login_flags);
            update_name.set_u64(2, request.guid);
            transaction.append(update_name);

            let mut delete_declined = self
                .character_db
                .prepare(CharStatements::DEL_CHAR_DECLINED_NAME);
            delete_declined.set_u64(0, request.guid);
            transaction.append(delete_declined);

            // 2. Customizations (`CharacterHandler.cpp:2164`).
            let mut delete_cust = self
                .character_db
                .prepare(CharStatements::DEL_CHARACTER_CUSTOMIZATIONS);
            delete_cust.set_u64(0, request.guid);
            transaction.append(delete_cust);
            for customization in request.customizations {
                let mut insert_cust = self
                    .character_db
                    .prepare(CharStatements::INS_CHAR_CUSTOMIZATION);
                insert_cust.set_u64(0, request.guid);
                insert_cust.set_i32(1, customization.option_id);
                insert_cust.set_i32(2, customization.choice_id);
                transaction.append(insert_cust);
            }

            // 3. Race + `PLAYER_EXTRA_HAS_RACE_CHANGED` (`Player.h:525`, `CharacterHandler.cpp:2168-2174`).
            const PLAYER_EXTRA_HAS_RACE_CHANGED_LIKE_CPP: u16 = 0x0200;
            let mut update_race = self.character_db.prepare(CharStatements::UPD_CHAR_RACE);
            update_race.set_u8(0, request.new_race);
            update_race.set_u16(1, PLAYER_EXTRA_HAS_RACE_CHANGED_LIKE_CPP);
            update_race.set_u64(2, request.guid);
            transaction.append(update_race);

            // 4. Language skills & faction conversion (`CharacterHandler.cpp:2178-2336`).
            if request.old_race != request.new_race {
                let mut del_langs = self
                    .character_db
                    .prepare(CharStatements::DEL_CHAR_SKILL_LANGUAGES);
                del_langs.set_u64(0, request.guid);
                transaction.append(del_langs);

                let faction_lang_skill: u16 = if request.new_team_is_horde { 109 } else { 98 };
                let mut ins_faction_lang = self
                    .character_db
                    .prepare(CharStatements::INS_CHAR_SKILL_LANGUAGE);
                ins_faction_lang.set_u64(0, request.guid);
                ins_faction_lang.set_u16(1, faction_lang_skill);
                transaction.append(ins_faction_lang);

                let racial_lang_skill: Option<u16> = match request.new_race {
                    1 | 2 | 36 => None,   // Human, Orc, Mag'har Orc
                    3 | 34 => Some(111),  // Dwarf, Dark Iron Dwarf
                    11 | 30 => Some(759), // Draenei, Lightforged Draenei
                    7 => Some(313),       // Gnome
                    4 => Some(113),       // Night Elf
                    22 => Some(791),      // Worgen
                    5 => Some(673),       // Undead
                    6 | 28 => Some(115),  // Tauren, Highmountain Tauren
                    8 => Some(315),       // Troll
                    10 | 29 => Some(137), // Blood Elf, Void Elf
                    9 => Some(792),       // Goblin
                    27 => Some(2464),     // Nightborne
                    _ => None,
                };
                if let Some(lang_skill) = racial_lang_skill {
                    let mut ins_racial_lang = self
                        .character_db
                        .prepare(CharStatements::INS_CHAR_SKILL_LANGUAGE);
                    ins_racial_lang.set_u64(0, request.guid);
                    ins_racial_lang.set_u16(1, lang_skill);
                    transaction.append(ins_racial_lang);
                }

                if request.faction_change {
                    let mut clear_taxi = self
                        .character_db
                        .prepare(CharStatements::UPD_CHAR_TAXI_PATH);
                    clear_taxi.set_u64(0, request.guid);
                    transaction.append(clear_taxi);

                    let mut del_social_guid = self
                        .character_db
                        .prepare(CharStatements::DEL_CHAR_SOCIAL_BY_GUID);
                    del_social_guid.set_u64(0, request.guid);
                    transaction.append(del_social_guid);

                    let mut del_social_friend = self
                        .character_db
                        .prepare(CharStatements::DEL_CHAR_SOCIAL_BY_FRIEND);
                    del_social_friend.set_u64(0, request.guid);
                    transaction.append(del_social_friend);

                    let (map_id, zone_id, pos_x, pos_y, pos_z) = if request.new_team_is_horde {
                        (1u16, 1637u16, 1633.33f32, -4439.11f32, 15.7588f32)
                    } else {
                        (0u16, 1519u16, -8867.68f32, 673.373f32, 97.9034f32)
                    };

                    let mut del_homebind = self
                        .character_db
                        .prepare(CharStatements::DEL_PLAYER_HOMEBIND);
                    del_homebind.set_u64(0, request.guid);
                    transaction.append(del_homebind);

                    let mut ins_homebind = self
                        .character_db
                        .prepare(CharStatements::INS_PLAYER_HOMEBIND);
                    ins_homebind.set_u64(0, request.guid);
                    ins_homebind.set_u16(1, map_id);
                    ins_homebind.set_u16(2, zone_id);
                    ins_homebind.set_f32(3, pos_x);
                    ins_homebind.set_f32(4, pos_y);
                    ins_homebind.set_f32(5, pos_z);
                    ins_homebind.set_f32(6, 0.0);
                    transaction.append(ins_homebind);

                    let mut upd_pos = self
                        .character_db
                        .prepare(CharStatements::UPD_CHARACTER_POSITION);
                    upd_pos.set_f32(0, pos_x);
                    upd_pos.set_f32(1, pos_y);
                    upd_pos.set_f32(2, pos_z);
                    upd_pos.set_f32(3, 0.0);
                    upd_pos.set_u16(4, map_id);
                    upd_pos.set_u16(5, zone_id);
                    upd_pos.set_u64(6, request.guid);
                    transaction.append(upd_pos);
                }
            }

            match self.character_db.commit_transaction(transaction).await {
                Ok(_) => {
                    self.identity_cache.update_identity(
                        request.guid,
                        &request.name,
                        Some(request.new_race),
                        Some(request.new_sex),
                    );
                    MutationOutcome::Applied
                }
                Err(error) => MutationOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn reorder_characters_like_cpp(
        &self,
        account_id: u32,
        entries: Vec<(u64, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, MutationOutcome> {
        Box::pin(async move {
            if entries.is_empty() {
                return MutationOutcome::Applied;
            }
            let mut transaction = SqlTransaction::new();
            for (guid, new_position) in entries {
                let mut stmt = self
                    .character_db
                    .prepare(CharStatements::UPD_CHAR_LIST_SLOT);
                stmt.set_u8(0, new_position);
                stmt.set_u64(1, guid);
                stmt.set_u32(2, account_id);
                transaction.append(stmt);
            }
            match self.character_db.commit_transaction(transaction).await {
                Ok(_) => MutationOutcome::Applied,
                Err(error) => MutationOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_last_char_undelete_like_cpp(
        &self,
        battlenet_account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, LoadOutcome<u32>> {
        Box::pin(async move {
            let Some(login_db) = self.login_db.as_ref() else {
                return LoadOutcome::NotFound;
            };
            let mut stmt = login_db.prepare(LoginStatements::SEL_LAST_CHAR_UNDELETE);
            stmt.set_u32(0, battlenet_account_id);
            match login_db.query(&stmt).await {
                Ok(result) if result.is_empty() => LoadOutcome::NotFound,
                Ok(result) => LoadOutcome::Loaded(result.try_read::<u32>(0).unwrap_or(0)),
                Err(error) => LoadOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_deleted_character_info_like_cpp(
        &self,
        guid: u64,
    ) -> PersistenceFutureLikeCpp<'_, LoadOutcome<CharacterDeletedInfoLikeCpp>> {
        Box::pin(async move {
            let mut stmt = self
                .character_db
                .prepare(CharStatements::SEL_CHAR_DEL_INFO_BY_GUID);
            stmt.set_u64(0, guid);
            match self.character_db.query(&stmt).await {
                Ok(result) if result.is_empty() => LoadOutcome::NotFound,
                Ok(result) => LoadOutcome::Loaded(CharacterDeletedInfoLikeCpp {
                    guid: result.try_read(0).unwrap_or(guid),
                    name: result.try_read(1).unwrap_or_default(),
                    account_id: result.try_read(2).unwrap_or(0),
                    delete_date: result.try_read(3).unwrap_or(0),
                }),
                Err(error) => LoadOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn restore_deleted_character_like_cpp(
        &self,
        guid: u64,
        account_id: u32,
        battlenet_account_id: u32,
        name: &str,
    ) -> PersistenceFutureLikeCpp<'_, MutationOutcome> {
        let name = name.to_owned();
        Box::pin(async move {
            let mut stmt = self
                .character_db
                .prepare(CharStatements::UPD_RESTORE_DELETE_INFO);
            stmt.set_string(0, &name);
            stmt.set_u32(1, account_id);
            stmt.set_u64(2, guid);
            if let Err(error) = self.character_db.execute(&stmt).await {
                return MutationOutcome::Failed {
                    reason: error.to_string(),
                };
            }
            if let Some(login_db) = self.login_db.as_ref() {
                let mut login_stmt = login_db.prepare(LoginStatements::UPD_LAST_CHAR_UNDELETE);
                login_stmt.set_u32(0, battlenet_account_id);
                let _ = login_db.execute(&login_stmt).await;
            }
            self.identity_cache.update_deleted(guid, false, &name);
            MutationOutcome::Applied
        })
    }

    fn load_character_name_by_guid_like_cpp(
        &self,
        guid: u64,
    ) -> PersistenceFutureLikeCpp<'_, LoadOutcome<String>> {
        Box::pin(async move {
            match self.identity_cache.get(guid) {
                Some(entry) if !entry.is_deleted => LoadOutcome::Loaded(entry.name),
                _ => LoadOutcome::NotFound,
            }
        })
    }

    fn save_player_declined_names_like_cpp(
        &self,
        guid: u64,
        declined_names: [String; 5],
    ) -> PersistenceFutureLikeCpp<'_, MutationOutcome> {
        Box::pin(async move {
            let mut transaction = SqlTransaction::new();
            let mut del = self
                .character_db
                .prepare(CharStatements::DEL_CHAR_DECLINED_NAME);
            del.set_u64(0, guid);
            transaction.append(del);

            let mut ins = self
                .character_db
                .prepare(CharStatements::INS_CHAR_DECLINED_NAME);
            ins.set_u64(0, guid);
            for (idx, form) in declined_names.iter().enumerate() {
                ins.set_string(idx + 1, form);
            }
            transaction.append(ins);

            match self.character_db.commit_transaction(transaction).await {
                Ok(_) => MutationOutcome::Applied,
                Err(error) => MutationOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CLASS_DEATH_KNIGHT_LIKE_CPP, DEFAULT_START_HEROIC_PLAYER_LEVEL_LIKE_CPP,
        DEFAULT_START_PLAYER_LEVEL_LIKE_CPP, starting_level_for_class_like_cpp,
    };

    #[test]
    fn death_knight_uses_start_heroic_player_level_and_other_classes_start_at_one_like_cpp() {
        assert_eq!(
            starting_level_for_class_like_cpp(
                CLASS_DEATH_KNIGHT_LIKE_CPP,
                DEFAULT_START_HEROIC_PLAYER_LEVEL_LIKE_CPP,
            ),
            55
        );
        assert_eq!(
            starting_level_for_class_like_cpp(CLASS_DEATH_KNIGHT_LIKE_CPP, 58),
            58
        );
        assert_eq!(
            starting_level_for_class_like_cpp(CLASS_DEATH_KNIGHT_LIKE_CPP, 0),
            55
        );
        for class in [1u8, 2, 3, 4, 5, 7, 8, 9, 11] {
            assert_eq!(
                starting_level_for_class_like_cpp(
                    class,
                    DEFAULT_START_HEROIC_PLAYER_LEVEL_LIKE_CPP,
                ),
                DEFAULT_START_PLAYER_LEVEL_LIKE_CPP,
                "non-heroic class {class} must start at level 1"
            );
        }
    }
}
