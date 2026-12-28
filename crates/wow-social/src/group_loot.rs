// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! WotLK Classic 3.4.3 group loot-method constants and atomic `GroupRegistry`
//! transitions (`WorldSession::HandleSetLootMethodOpcode`, `GroupHandler.cpp:362-399`;
//! `Group::SetLootMethod` / `SetMasterLooterGuid` / `SetLootThreshold`, `Group.cpp:1406-1424`).
//!
//! Lives as a sibling of `group/` (`0/0/0` audited hotspot headroom) and adds
//! inherent operations on `crate::group::GroupInfo` and `crate::group::GroupRegistry`.

use wow_core::ObjectGuid;

use crate::group::{
    GroupInfo, GroupRegistry, GroupTransitionOutcomeLikeCpp, ITEM_QUALITY_UNCOMMON_LIKE_CPP,
};

pub const LOOT_METHOD_ROUND_ROBIN_LIKE_CPP: u8 = 1;

pub const LOOT_METHOD_MASTER_LIKE_CPP: u8 = 2;

pub const LOOT_METHOD_GROUP_LIKE_CPP: u8 = 3;

pub const LOOT_METHOD_NEED_BEFORE_GREED_LIKE_CPP: u8 = 4;

pub const ITEM_QUALITY_ARTIFACT_LIKE_CPP: u8 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetLootMethodErrorLikeCpp {
    MissingGroup,
    NotLeader,
    LfgGroup,
    InvalidLootMethod,
    InvalidLootThreshold,
    MissingMember,
}

impl GroupInfo {
    /// WotLK Classic 3.4.3 `Group::SetLootMethod` / `SetMasterLooterGuid` / `SetLootThreshold`
    /// (`Group.cpp:1406-1424`, `GroupHandler.cpp:394-397`).
    pub fn set_loot_method_like_cpp(
        &mut self,
        loot_method: u8,
        master_looter_guid: ObjectGuid,
        loot_threshold: u8,
    ) {
        self.loot_method = loot_method;
        self.master_looter_guid = if loot_method == LOOT_METHOD_MASTER_LIKE_CPP {
            master_looter_guid
        } else {
            ObjectGuid::EMPTY
        };
        self.loot_threshold = loot_threshold;
        self.sequence_num += 1;
    }
}

impl GroupRegistry {
    /// C++ `WorldSession::HandleSetLootMethodOpcode` (`GroupHandler.cpp:362-398`;
    /// WotLK Classic 3.4.3.54261 supports methods `0..=4` and rejects `5`/`PERSONAL_LOOT`
    /// which yields `"ERROR!"` in `GetLootMethod()`).
    pub fn set_loot_method_transition_like_cpp(
        &self,
        group_guid: u64,
        actor_guid: ObjectGuid,
        loot_method: u8,
        master_looter_guid: ObjectGuid,
        loot_threshold: u32,
    ) -> Result<GroupTransitionOutcomeLikeCpp<()>, SetLootMethodErrorLikeCpp> {
        let mut group = self
            .groups
            .get_mut(&group_guid)
            .ok_or(SetLootMethodErrorLikeCpp::MissingGroup)?;
        if !group.is_leader_like_cpp(actor_guid) {
            return Err(SetLootMethodErrorLikeCpp::NotLeader);
        }
        if group.is_lfg_group_like_cpp() {
            return Err(SetLootMethodErrorLikeCpp::LfgGroup);
        }
        if loot_method > LOOT_METHOD_NEED_BEFORE_GREED_LIKE_CPP {
            return Err(SetLootMethodErrorLikeCpp::InvalidLootMethod);
        }
        if loot_threshold < u32::from(ITEM_QUALITY_UNCOMMON_LIKE_CPP)
            || loot_threshold > u32::from(ITEM_QUALITY_ARTIFACT_LIKE_CPP)
        {
            return Err(SetLootMethodErrorLikeCpp::InvalidLootThreshold);
        }
        if loot_method == LOOT_METHOD_MASTER_LIKE_CPP
            && !group.members.contains(&master_looter_guid)
        {
            return Err(SetLootMethodErrorLikeCpp::MissingMember);
        }

        group.set_loot_method_like_cpp(loot_method, master_looter_guid, loot_threshold as u8);
        Ok(GroupTransitionOutcomeLikeCpp {
            persistence: Vec::new(),
            group: group.clone(),
            facts: (),
        })
    }

    /// C++ `Group::UpdateLooterGuid(pLootedObject, true)` (`ifneed = true`).
    pub fn ensure_looter_transition_like_cpp(
        &self,
        group_guid: u64,
        eligible_members: impl IntoIterator<Item = ObjectGuid>,
    ) -> Result<GroupTransitionOutcomeLikeCpp<bool>, SetLootMethodErrorLikeCpp> {
        let mut group = self
            .groups
            .get_mut(&group_guid)
            .ok_or(SetLootMethodErrorLikeCpp::MissingGroup)?;
        let facts = group.update_looter_guid_like_cpp(eligible_members, true);
        Ok(GroupTransitionOutcomeLikeCpp {
            persistence: Vec::new(),
            group: group.clone(),
            facts,
        })
    }
}
