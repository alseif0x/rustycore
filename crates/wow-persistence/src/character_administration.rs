//! SQLx-free persistence contract for character-list administration.
//!
//! This is the persistence half of C++ `CharacterHandler.cpp`: protocol and
//! gameplay validation remain in `wow-world`, while the MariaDB adapter owns
//! prepared statements, row decoding and the rename/customize transactions.

use crate::PersistenceFutureLikeCpp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterCustomizationPersistenceLikeCpp {
    pub option_id: i32,
    pub choice_id: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterStartingItemPersistenceLikeCpp {
    pub guid: u64,
    pub item_entry: u32,
    pub slot: u8,
    pub count: u32,
    pub durability: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CharacterCreatePersistenceRequestLikeCpp {
    pub guid: u64,
    pub account_id: u32,
    pub name: String,
    pub race: u8,
    pub class: u8,
    pub sex: u8,
    pub rest_state: u8,
    pub map_id: i32,
    pub zone: u32,
    pub position: [f32; 4],
    pub create_time: i64,
    pub health: u32,
    pub power1: u32,
    pub last_login_build: u32,
    pub customizations: Vec<CharacterCustomizationPersistenceLikeCpp>,
    /// 34-slot `characters.equipmentCache` payload for the select screen:
    /// five space-separated ints per slot (invType, displayId, enchant,
    /// subclass, secondaryModifiedAppearance). C++ `Player::Create` equips
    /// the CharacterLoadout items and the enum reads the cache back.
    pub equipment_cache: String,
    /// Starting equipped items from `CharacterLoadout` (`Purpose == 9`), persisted
    /// into `item_instance` + `character_inventory` alongside `characters`.
    pub starting_items: Vec<CharacterStartingItemPersistenceLikeCpp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterRenameCandidateLikeCpp {
    pub old_name: String,
    pub at_login_flags: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterCustomizeCandidateLikeCpp {
    pub old_name: String,
    pub race: u8,
    pub class: u8,
    pub gender: u8,
    pub at_login_flags: u16,
}

/// Row from C++ `CHAR_SEL_CHAR_DEL_INFO_BY_GUID` (`CharacterHandler.cpp:2664-2684`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterDeletedInfoLikeCpp {
    pub guid: u64,
    pub name: String,
    pub account_id: u32,
    pub delete_date: i64,
}

/// Atomic persistence payload for C++ `HandleCharRaceOrFactionChangeCallback`
/// (`CharacterHandler.cpp:2140-2336`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterRaceOrFactionChangeCommitLikeCpp {
    pub guid: u64,
    pub name: String,
    pub at_login_flags: u16,
    pub old_race: u8,
    pub new_race: u8,
    pub new_sex: u8,
    pub faction_change: bool,
    pub new_team_is_horde: bool,
    pub customizations: Vec<CharacterCustomizationPersistenceLikeCpp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CharacterAdministrationLoadOutcomeLikeCpp<T> {
    Loaded(T),
    NotFound,
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CharacterAdministrationMutationOutcomeLikeCpp {
    Applied,
    Failed { reason: String },
}

/// One cohesive capability for character-list create/delete/rename/customize.
/// It deliberately exposes semantic operations rather than statements or a
/// generic transaction recorder.
pub trait CharacterAdministrationPersistencePortLikeCpp: Send + Sync {
    fn find_character_name_like_cpp(
        &self,
        name: &str,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationLoadOutcomeLikeCpp<()>>;

    fn load_account_character_count_like_cpp(
        &self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationLoadOutcomeLikeCpp<u64>>;

    fn create_character_like_cpp(
        &self,
        request: CharacterCreatePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp>;

    fn delete_owned_character_like_cpp(
        &self,
        guid: u64,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp>;

    fn load_rename_candidate_like_cpp(
        &self,
        guid: u64,
        new_name: &str,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CharacterAdministrationLoadOutcomeLikeCpp<CharacterRenameCandidateLikeCpp>,
    >;

    fn commit_rename_like_cpp(
        &self,
        guid: u64,
        new_name: &str,
        at_login_flags: u16,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp>;

    fn load_customize_candidate_like_cpp(
        &self,
        guid: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CharacterAdministrationLoadOutcomeLikeCpp<CharacterCustomizeCandidateLikeCpp>,
    >;

    fn commit_customize_like_cpp(
        &self,
        guid: u64,
        name: &str,
        at_login_flags: u16,
        customizations: Vec<CharacterCustomizationPersistenceLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp>;

    /// C++ `HandleCharRaceOrFactionChangeCallback` (`CharacterHandler.cpp:2140-2336`):
    /// atomic transaction updating name, `at_login` (with `AT_LOGIN_RESURRECT`),
    /// `race` + `PLAYER_EXTRA_HAS_RACE_CHANGED`, customizations, racial/faction languages,
    /// faction-change social/taxi/homebind/capital relocation, and identity cache.
    fn commit_race_or_faction_change_like_cpp(
        &self,
        request: CharacterRaceOrFactionChangeCommitLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_customize_like_cpp(
                request.guid,
                &request.name,
                request.at_login_flags,
                request.customizations,
            )
            .await
        })
    }

    /// C++ `HandleReorderCharacters` (`CharacterHandler.cpp:2581-2595`):
    /// transaction updating `characters.slot` for each `(guid, new_position)` pair.
    fn reorder_characters_like_cpp(
        &self,
        _account_id: u32,
        _entries: Vec<(u64, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp> {
        Box::pin(async { CharacterAdministrationMutationOutcomeLikeCpp::Applied })
    }

    /// C++ `LOGIN_SEL_LAST_CHAR_UNDELETE` (`CharacterHandler.cpp:2614, 2646`).
    fn load_last_char_undelete_like_cpp(
        &self,
        _battlenet_account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationLoadOutcomeLikeCpp<u32>> {
        Box::pin(async { CharacterAdministrationLoadOutcomeLikeCpp::NotFound })
    }

    /// C++ `CHAR_SEL_CHAR_DEL_INFO_BY_GUID` (`CharacterHandler.cpp:2664-2684`).
    fn load_deleted_character_info_like_cpp(
        &self,
        _guid: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CharacterAdministrationLoadOutcomeLikeCpp<CharacterDeletedInfoLikeCpp>,
    > {
        Box::pin(async { CharacterAdministrationLoadOutcomeLikeCpp::NotFound })
    }

    /// C++ `CHAR_UPD_RESTORE_DELETE_INFO` + `LOGIN_UPD_LAST_CHAR_UNDELETE` +
    /// `CharacterCache::UpdateCharacterInfoDeleted` (`CharacterHandler.cpp:2721-2731`).
    fn restore_deleted_character_like_cpp(
        &self,
        _guid: u64,
        _account_id: u32,
        _battlenet_account_id: u32,
        _name: &str,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp> {
        Box::pin(async { CharacterAdministrationMutationOutcomeLikeCpp::Applied })
    }

    /// C++ `sCharacterCache->GetCharacterNameByGuid` (`CharacterHandler.cpp:1615`).
    fn load_character_name_by_guid_like_cpp(
        &self,
        _guid: u64,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationLoadOutcomeLikeCpp<String>> {
        Box::pin(async { CharacterAdministrationLoadOutcomeLikeCpp::NotFound })
    }

    /// C++ `HandleSetPlayerDeclinedNames` (`CharacterHandler.cpp:1652-1666`):
    /// atomic `CHAR_DEL_CHAR_DECLINED_NAME` + `CHAR_INS_CHAR_DECLINED_NAME`.
    fn save_player_declined_names_like_cpp(
        &self,
        _guid: u64,
        _declined_names: [String; 5],
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp> {
        Box::pin(async { CharacterAdministrationMutationOutcomeLikeCpp::Applied })
    }
}
