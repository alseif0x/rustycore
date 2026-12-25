// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild charter petition domain authority (`PetitionMgr.{h,cpp}`, Part-2 P2.1d / #48).

use wow_core::ObjectGuid;

use super::{
    GUILD_NAME_MAX_BYTES, GuildCommandError, GuildCommandType, GuildMemberSeed, GuildOpError,
    GuildRegistry,
};

/// C++ `GUILD_CHARTER_ITEM_ID` (`PetitionsHandler.cpp:35`).
pub const GUILD_CHARTER_ITEM_ID_LIKE_CPP: u32 = 5863;

/// Default guild charter purchase cost in copper (`CONFIG_CHARTER_COST_GUILD = 1000`, 10 silver).
pub const DEFAULT_GUILD_CHARTER_COST_COPPER: u32 = 1_000;

/// Default required signatures to turn in a guild charter (`CONFIG_MIN_PETITION_SIGNS = 4` in WotLK Classic).
pub const DEFAULT_MIN_PETITION_SIGNS: usize = 4;

/// Maximum client signatures on a guild charter (`PetitionsHandler.cpp:258`, `++signs > 10`).
pub const MAX_PETITION_SIGNS_LIKE_CPP: usize = 10;

/// C++ `PetitionTurns` (`PetitionMgr.h:27-35`).
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PetitionTurnResult {
    Ok = 0,
    AlreadyInGuild = 2,
    NeedMoreSignatures = 4,
    GuildPermissions = 11,
    GuildNameInvalid = 12,
    HasRestriction = 13,
}

/// C++ `PetitionSigns` (`PetitionMgr.h:37-48`).
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PetitionSignResult {
    Ok = 0,
    AlreadySigned = 1,
    AlreadyInGuild = 2,
    CantSignOwn = 3,
    NotServer = 5,
    Full = 8,
    AlreadySignedOther = 10,
    RestrictedAccountTrial = 11,
    HasRestriction = 13,
}

/// Canonical active guild charter petition (`PetitionMgr.h:53-70`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildPetition {
    pub item_guid: ObjectGuid,
    pub owner_guid: ObjectGuid,
    pub owner_account_id: u32,
    pub owner_race: u8,
    pub title: String,
    /// `(signer_account_id, signer_guid, signer_seed)` pairs.
    pub signatures: Vec<(u32, ObjectGuid, GuildMemberSeed)>,
}

impl GuildPetition {
    #[must_use]
    pub fn is_signed_by_account(&self, account_id: u32) -> bool {
        self.signatures.iter().any(|(acc, _, _)| *acc == account_id)
    }

    #[must_use]
    pub fn petition_id(&self) -> i32 {
        self.item_guid.counter() as i32
    }
}

/// Basic C++ `ObjectMgr::IsValidCharterName` validation.
#[must_use]
pub fn is_valid_charter_name_like_cpp(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed.len() <= GUILD_NAME_MAX_BYTES
        && trimmed == name
        && !trimmed.contains("  ")
        && trimmed
            .chars()
            .all(|c| c.is_alphabetic() || c == ' ' || c == '\'')
}

impl GuildRegistry {
    /// Register a newly purchased guild charter petition (`PetitionMgr::AddPetition`).
    pub fn add_petition(
        &self,
        item_guid: ObjectGuid,
        owner_guid: ObjectGuid,
        owner_account_id: u32,
        owner_race: u8,
        title: String,
    ) -> Result<GuildPetition, GuildOpError> {
        if self.guild_id_for_player(&owner_guid).is_some() {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::AlreadyInGuild,
                "",
            ));
        }
        if !is_valid_charter_name_like_cpp(&title) {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameInvalid,
                &title,
            ));
        }
        if self.get_by_name(&title).is_some() {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameExistsS,
                &title,
            ));
        }
        // Clear any stale prior petition owned by this character (C++ `HandlePetitionBuy`).
        let stale: Vec<ObjectGuid> = self
            .guild_petitions
            .iter()
            .filter_map(|e| (e.owner_guid == owner_guid).then_some(*e.key()))
            .collect();
        for guid in stale {
            self.guild_petitions.remove(&guid);
        }
        let petition = GuildPetition {
            item_guid,
            owner_guid,
            owner_account_id,
            owner_race,
            title,
            signatures: Vec::new(),
        };
        self.guild_petitions.insert(item_guid, petition.clone());
        Ok(petition)
    }

    #[must_use]
    pub fn get_petition(&self, item_guid: &ObjectGuid) -> Option<GuildPetition> {
        self.guild_petitions.get(item_guid).map(|p| p.clone())
    }

    #[must_use]
    pub fn get_petition_by_owner(&self, owner_guid: &ObjectGuid) -> Option<GuildPetition> {
        self.guild_petitions
            .iter()
            .find_map(|p| (p.owner_guid == *owner_guid).then(|| p.clone()))
    }

    /// Insert one hydrated petition during startup (`PetitionMgr::LoadPetitions`).
    pub fn hydrate_petition_like_cpp(&self, petition: GuildPetition) {
        self.guild_petitions.insert(petition.item_guid, petition);
    }

    pub fn remove_petition(&self, item_guid: &ObjectGuid) -> Option<GuildPetition> {
        self.guild_petitions.remove(item_guid).map(|(_, p)| p)
    }

    /// Remove all petitions owned by `owner_guid` (`PetitionMgr::RemovePetitionsByOwner`).
    pub fn remove_petitions_by_owner(&self, owner_guid: &ObjectGuid) -> Vec<ObjectGuid> {
        let owned: Vec<ObjectGuid> = self
            .guild_petitions
            .iter()
            .filter_map(|e| (e.owner_guid == *owner_guid).then_some(*e.key()))
            .collect();
        for guid in &owned {
            self.guild_petitions.remove(guid);
        }
        owned
    }

    /// Remove any signature cast by `signer_guid` across all petitions (`PetitionMgr::RemoveSignaturesBySigner`),
    /// returning `(petition_item_guid, owner_guid)` for each affected petition.
    pub fn remove_signatures_by_signer(
        &self,
        signer_guid: &ObjectGuid,
    ) -> Vec<(ObjectGuid, ObjectGuid)> {
        let mut affected = Vec::new();
        for mut entry in self.guild_petitions.iter_mut() {
            let before = entry.signatures.len();
            entry.signatures.retain(|(_, g, _)| g != signer_guid);
            if entry.signatures.len() != before {
                affected.push((entry.item_guid, entry.owner_guid));
            }
        }
        affected
    }

    /// Rename an active guild charter petition (`HandlePetitionRenameGuild`).
    pub fn rename_petition(
        &self,
        owner_guid: ObjectGuid,
        item_guid: ObjectGuid,
        new_name: &str,
    ) -> Result<String, GuildOpError> {
        if !is_valid_charter_name_like_cpp(new_name) {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameInvalid,
                new_name,
            ));
        }
        if self.get_by_name(new_name).is_some() {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameExistsS,
                new_name,
            ));
        }
        let Some(mut petition) = self.guild_petitions.get_mut(&item_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::Internal,
                "",
            ));
        };
        if petition.owner_guid != owner_guid {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        petition.title = new_name.to_owned();
        Ok(petition.title.clone())
    }

    /// Record a signer on a guild charter petition (`HandleSignPetition`).
    pub fn sign_petition(
        &self,
        item_guid: ObjectGuid,
        signer: GuildMemberSeed,
    ) -> Result<(ObjectGuid, usize), PetitionSignResult> {
        if self.guild_id_for_player(&signer.guid).is_some() {
            return Err(PetitionSignResult::AlreadyInGuild);
        }
        let Some(mut petition) = self.guild_petitions.get_mut(&item_guid) else {
            return Err(PetitionSignResult::NotServer);
        };
        if petition.owner_guid == signer.guid {
            return Err(PetitionSignResult::CantSignOwn);
        }
        if petition.signatures.len() >= MAX_PETITION_SIGNS_LIKE_CPP {
            return Err(PetitionSignResult::Full);
        }
        if petition.is_signed_by_account(signer.account_id) {
            return Err(PetitionSignResult::AlreadySigned);
        }
        petition
            .signatures
            .push((signer.account_id, signer.guid, signer));
        Ok((petition.owner_guid, petition.signatures.len()))
    }
}
