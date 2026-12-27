// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.209 Guild Bank vault stack merge, stack split, atomic
//! inventory<->vault swap, and metadata preservation (`Guild.cpp:2916-2955`).

use wow_core::ObjectGuid;

use super::{
    GUILD_BANK_MAX_SLOTS_LIKE_CPP, GUILD_BANK_MAX_TABS, GuildBankEventLogTypeLikeCpp,
    GuildBankItemMetadataLikeCpp, GuildBankSlotItemLikeCpp, GuildCommandError, GuildCommandType,
    GuildOpError, GuildRegistry, bank_rights,
};

/// Read-only pre-validated plan for a vault-to-vault transfer so callers can
/// enforce a COMMIT fence strictly BEFORE mutating canonical guild memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankToBankPlanLikeCpp {
    pub guild_id: u64,
    pub src_after: Option<ObjectGuid>,
    pub dst_after: Option<ObjectGuid>,
    pub log_guid: u32,
    pub event_type: GuildBankEventLogTypeLikeCpp,
    pub item_entry: u32,
    pub moved_count: u16,
    pub member_guids: Vec<ObjectGuid>,
}

impl GuildRegistry {
    /// Pre-validate a vault-to-vault move/merge/swap/split without mutating
    /// memory so the caller can persist before applying.
    #[allow(clippy::too_many_arguments)]
    pub fn plan_bank_to_bank_transfer_like_cpp(
        &self,
        actor_guid: ObjectGuid,
        src_tab: u8,
        src_slot: u8,
        dst_tab: u8,
        dst_slot: u8,
        split_count: u32,
        new_split_guid: ObjectGuid,
    ) -> Result<Option<BankToBankPlanLikeCpp>, GuildOpError> {
        if src_slot >= GUILD_BANK_MAX_SLOTS_LIKE_CPP || dst_slot >= GUILD_BANK_MAX_SLOTS_LIKE_CPP {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        if src_tab == dst_tab && src_slot == dst_slot {
            return Ok(None);
        }
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let guild = self.guilds.get(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.member_has_tab_rights_like_cpp(&actor_guid, src_tab, bank_rights::DEPOSIT_ITEM)
            || !guild.member_has_tab_rights_like_cpp(
                &actor_guid,
                dst_tab,
                bank_rights::DEPOSIT_ITEM,
            )
        {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        if usize::from(src_tab) >= usize::from(guild.bank_tabs_count)
            || usize::from(dst_tab) >= usize::from(guild.bank_tabs_count)
        {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let Some(src_item) = guild
            .bank_tabs
            .get(usize::from(src_tab))
            .and_then(|t| t.slots.get(&src_slot))
        else {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        };
        let dst_item = guild
            .bank_tabs
            .get(usize::from(dst_tab))
            .and_then(|t| t.slots.get(&dst_slot));

        let (src_after, dst_after, moved_count) = if split_count > 0 {
            let move_amt = split_count.min(src_item.count);
            if move_amt == 0 {
                return Ok(None);
            }
            if let Some(d) = dst_item {
                if d.item_entry != src_item.item_entry {
                    return Err(GuildOpError::new(
                        GuildCommandType::MoveItem,
                        GuildCommandError::PermissionsOrLeaderLeave,
                        "",
                    ));
                }
                let free = d.max_stack.max(1).saturating_sub(d.count);
                let actual = move_amt.min(free);
                if actual == 0 {
                    return Err(GuildOpError::new(
                        GuildCommandType::MoveItem,
                        GuildCommandError::PermissionsOrLeaderLeave,
                        "",
                    ));
                }
                let rem = src_item.count - actual;
                (
                    (rem > 0).then_some(src_item.item_guid),
                    Some(d.item_guid),
                    actual,
                )
            } else {
                let rem = src_item.count - move_amt;
                let dst_guid = if rem == 0 {
                    src_item.item_guid
                } else {
                    new_split_guid
                };
                (
                    (rem > 0).then_some(src_item.item_guid),
                    Some(dst_guid),
                    move_amt,
                )
            }
        } else if let Some(d) = dst_item
            && d.item_entry == src_item.item_entry
            && d.count < d.max_stack.max(1)
        {
            let free = d.max_stack.max(1).saturating_sub(d.count);
            let actual = src_item.count.min(free);
            let rem = src_item.count - actual;
            (
                (rem > 0).then_some(src_item.item_guid),
                Some(d.item_guid),
                actual,
            )
        } else {
            (
                dst_item.map(|d| d.item_guid),
                Some(src_item.item_guid),
                src_item.count,
            )
        };

        let next_log_guid = guild
            .bank_tabs
            .get(usize::from(src_tab))
            .and_then(|t| t.item_log.back())
            .map_or(1, |e| e.log_guid.saturating_add(1));
        let event_type = if src_tab == dst_tab {
            GuildBankEventLogTypeLikeCpp::MoveItem
        } else {
            GuildBankEventLogTypeLikeCpp::MoveItem2
        };

        Ok(Some(BankToBankPlanLikeCpp {
            guild_id,
            src_after,
            dst_after,
            log_guid: next_log_guid,
            event_type,
            item_entry: src_item.item_entry,
            moved_count: moved_count.min(u32::from(u16::MAX)) as u16,
            member_guids: guild.members.keys().copied().collect(),
        }))
    }
    /// Locate a stackable or first free slot (`0..98`) in `tab_id` for
    /// `CMSG_AUTO_GUILD_BANK_ITEM` (`bank_slot == NULL_SLOT`).
    #[must_use]
    pub fn find_free_or_stackable_bank_slot_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        item_entry: u32,
        count: u32,
        max_stack: u32,
    ) -> Option<u8> {
        let guild = self.guilds.get(&guild_id)?;
        let tab = guild.bank_tabs.get(usize::from(tab_id))?;
        let cap = max_stack.max(1);
        if cap > 1 {
            for slot in 0..GUILD_BANK_MAX_SLOTS_LIKE_CPP {
                if let Some(existing) = tab.slots.get(&slot)
                    && existing.item_entry == item_entry
                    && existing.count.saturating_add(count) <= existing.max_stack.max(cap)
                {
                    return Some(slot);
                }
            }
        }
        (0..GUILD_BANK_MAX_SLOTS_LIKE_CPP).find(|slot| !tab.slots.contains_key(slot))
    }

    /// Store optional item metadata (enchantments/charges/flags/gems/random props)
    /// alongside a vaulted slot item.
    pub fn set_bank_slot_metadata_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        slot: u8,
        meta: GuildBankItemMetadataLikeCpp,
    ) {
        if let Some(mut guild) = self.guilds.get_mut(&guild_id)
            && let Some(tab) = guild.bank_tabs.get_mut(usize::from(tab_id))
        {
            tab.slot_metadata.insert(slot, meta);
        }
    }

    /// Read cloned item metadata for a vaulted slot item, if any.
    #[must_use]
    pub fn get_bank_slot_metadata_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        slot: u8,
    ) -> Option<GuildBankItemMetadataLikeCpp> {
        let guild = self.guilds.get(&guild_id)?;
        guild
            .bank_tabs
            .get(usize::from(tab_id))?
            .slot_metadata
            .get(&slot)
            .cloned()
    }

    /// Atomically swap or deposit/withdraw one item between a player inventory
    /// slot and `(tab_id, slot)`, enforcing `DEPOSIT_ITEM` and daily tab slot
    /// withdrawal limits when extracting an existing vaulted item.
    ///
    /// Returns `(Option<extracted_item>, Option<extracted_metadata>)`.
    pub fn swap_bank_item_with_player_item_like_cpp(
        &self,
        actor_guid: ObjectGuid,
        tab_id: u8,
        slot: u8,
        incoming: Option<(GuildBankSlotItemLikeCpp, GuildBankItemMetadataLikeCpp)>,
        now_unix: u64,
    ) -> Result<Option<(GuildBankSlotItemLikeCpp, GuildBankItemMetadataLikeCpp)>, GuildOpError>
    {
        if slot >= GUILD_BANK_MAX_SLOTS_LIKE_CPP {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        guild.ensure_tabs_initialized();
        if usize::from(tab_id) >= guild.bank_tabs.len() {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        if incoming.is_some()
            && !guild.member_has_tab_rights_like_cpp(&actor_guid, tab_id, bank_rights::DEPOSIT_ITEM)
        {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let has_existing = guild.bank_tabs[usize::from(tab_id)]
            .slots
            .contains_key(&slot);
        if has_existing && guild.member_remaining_tab_slots_like_cpp(&actor_guid, tab_id) == 0 {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::WithdrawLimit,
                "",
            ));
        }

        let extracted = {
            let tab = &mut guild.bank_tabs[usize::from(tab_id)];
            let old_item = tab.slots.remove(&slot);
            let old_meta = tab.slot_metadata.remove(&slot).unwrap_or_default();
            if let Some((new_item, new_meta)) = incoming.as_ref() {
                tab.slots.insert(slot, new_item.clone());
                tab.slot_metadata.insert(slot, new_meta.clone());
            }
            old_item.map(|item| (item, old_meta))
        };

        if let Some((ref old_item, _)) = extracted {
            if let Some(member) = guild.members.get_mut(&actor_guid)
                && usize::from(tab_id) < GUILD_BANK_MAX_TABS
            {
                member.bank_withdraw_tab_slots[usize::from(tab_id)] =
                    member.bank_withdraw_tab_slots[usize::from(tab_id)].saturating_add(1);
            }
            guild.push_bank_log_like_cpp(
                tab_id,
                GuildBankEventLogTypeLikeCpp::WithdrawItem,
                actor_guid,
                u64::from(old_item.item_entry),
                old_item.count.min(u32::from(u16::MAX)) as u16,
                tab_id,
                now_unix,
            );
        }
        if let Some((new_item, _)) = incoming {
            guild.push_bank_log_like_cpp(
                tab_id,
                GuildBankEventLogTypeLikeCpp::DepositItem,
                actor_guid,
                u64::from(new_item.item_entry),
                new_item.count.min(u32::from(u16::MAX)) as u16,
                tab_id,
                now_unix,
            );
        }

        Ok(extracted)
    }

    /// Move, merge, swap, or split items between two guild bank slots
    /// (`CMSG_SWAP_GUILD_BANK_ITEM_WITH_GUILD_BANK_ITEM`,
    /// `CMSG_MOVE_GUILD_BANK_ITEM`, `CMSG_MERGE_GUILD_BANK_ITEM_WITH_GUILD_BANK_ITEM`,
    /// `CMSG_SPLIT_GUILD_BANK_ITEM`).
    ///
    /// When `split_count > 0`, splits `split_count` items from `(src_tab, src_slot)`
    /// into `(dst_tab, dst_slot)` (merging into an existing same-entry stack or
    /// placing into an empty slot with `new_split_guid`). When `split_count == 0`,
    /// merges if same entry with room, else swaps the two slots.
    #[allow(clippy::too_many_arguments)]
    pub fn transfer_bank_to_bank_items_like_cpp(
        &self,
        actor_guid: ObjectGuid,
        src_tab: u8,
        src_slot: u8,
        dst_tab: u8,
        dst_slot: u8,
        split_count: u32,
        new_split_guid: ObjectGuid,
        now_unix: u64,
    ) -> Result<(Option<ObjectGuid>, Option<ObjectGuid>), GuildOpError> {
        if src_slot >= GUILD_BANK_MAX_SLOTS_LIKE_CPP || dst_slot >= GUILD_BANK_MAX_SLOTS_LIKE_CPP {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        if src_tab == dst_tab && src_slot == dst_slot {
            return Ok((None, None));
        }
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.member_has_tab_rights_like_cpp(&actor_guid, src_tab, bank_rights::DEPOSIT_ITEM)
            || !guild.member_has_tab_rights_like_cpp(
                &actor_guid,
                dst_tab,
                bank_rights::DEPOSIT_ITEM,
            )
        {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        guild.ensure_tabs_initialized();
        if usize::from(src_tab) >= guild.bank_tabs.len()
            || usize::from(dst_tab) >= guild.bank_tabs.len()
        {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }

        let Some(src_snapshot) = guild.bank_tabs[usize::from(src_tab)]
            .slots
            .get(&src_slot)
            .cloned()
        else {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        };
        let src_meta = guild.bank_tabs[usize::from(src_tab)]
            .slot_metadata
            .get(&src_slot)
            .cloned()
            .unwrap_or_default();
        let dst_snapshot = guild.bank_tabs[usize::from(dst_tab)]
            .slots
            .get(&dst_slot)
            .cloned();
        let dst_meta = guild.bank_tabs[usize::from(dst_tab)]
            .slot_metadata
            .get(&dst_slot)
            .cloned()
            .unwrap_or_default();

        let moved_entry = src_snapshot.item_entry;
        let moved_count: u32;

        if split_count > 0 {
            let move_amt = split_count.min(src_snapshot.count);
            if move_amt == 0 {
                return Ok((
                    Some(src_snapshot.item_guid),
                    dst_snapshot.map(|d| d.item_guid),
                ));
            }
            if let Some(mut dst_item) = dst_snapshot {
                if dst_item.item_entry != src_snapshot.item_entry {
                    return Err(GuildOpError::new(
                        GuildCommandType::MoveItem,
                        GuildCommandError::PermissionsOrLeaderLeave,
                        "",
                    ));
                }
                let free = dst_item.max_stack.max(1).saturating_sub(dst_item.count);
                let actual = move_amt.min(free);
                if actual == 0 {
                    return Err(GuildOpError::new(
                        GuildCommandType::MoveItem,
                        GuildCommandError::PermissionsOrLeaderLeave,
                        "",
                    ));
                }
                dst_item.count += actual;
                moved_count = actual;
                guild.bank_tabs[usize::from(dst_tab)]
                    .slots
                    .insert(dst_slot, dst_item);
                let remaining = src_snapshot.count - actual;
                if remaining == 0 {
                    guild.bank_tabs[usize::from(src_tab)]
                        .slots
                        .remove(&src_slot);
                    guild.bank_tabs[usize::from(src_tab)]
                        .slot_metadata
                        .remove(&src_slot);
                } else if let Some(s) = guild.bank_tabs[usize::from(src_tab)]
                    .slots
                    .get_mut(&src_slot)
                {
                    s.count = remaining;
                }
            } else {
                moved_count = move_amt;
                let remaining = src_snapshot.count - move_amt;
                let split_guid = if remaining == 0 {
                    src_snapshot.item_guid
                } else {
                    new_split_guid
                };
                guild.bank_tabs[usize::from(dst_tab)].slots.insert(
                    dst_slot,
                    GuildBankSlotItemLikeCpp {
                        item_guid: split_guid,
                        item_entry: src_snapshot.item_entry,
                        count: move_amt,
                        max_stack: src_snapshot.max_stack,
                    },
                );
                guild.bank_tabs[usize::from(dst_tab)]
                    .slot_metadata
                    .insert(dst_slot, src_meta);
                if remaining == 0 {
                    guild.bank_tabs[usize::from(src_tab)]
                        .slots
                        .remove(&src_slot);
                    guild.bank_tabs[usize::from(src_tab)]
                        .slot_metadata
                        .remove(&src_slot);
                } else if let Some(s) = guild.bank_tabs[usize::from(src_tab)]
                    .slots
                    .get_mut(&src_slot)
                {
                    s.count = remaining;
                }
            }
        } else if let Some(ref dst_item) = dst_snapshot
            && dst_item.item_entry == src_snapshot.item_entry
            && dst_item.count < dst_item.max_stack.max(1)
        {
            let mut merged_dst = dst_item.clone();
            let free = merged_dst.max_stack.max(1).saturating_sub(merged_dst.count);
            let actual = src_snapshot.count.min(free);
            merged_dst.count += actual;
            moved_count = actual;
            guild.bank_tabs[usize::from(dst_tab)]
                .slots
                .insert(dst_slot, merged_dst);
            let remaining = src_snapshot.count - actual;
            if remaining == 0 {
                guild.bank_tabs[usize::from(src_tab)]
                    .slots
                    .remove(&src_slot);
                guild.bank_tabs[usize::from(src_tab)]
                    .slot_metadata
                    .remove(&src_slot);
            } else if let Some(s) = guild.bank_tabs[usize::from(src_tab)]
                .slots
                .get_mut(&src_slot)
            {
                s.count = remaining;
            }
        } else {
            moved_count = src_snapshot.count;
            guild.bank_tabs[usize::from(src_tab)]
                .slots
                .remove(&src_slot);
            guild.bank_tabs[usize::from(src_tab)]
                .slot_metadata
                .remove(&src_slot);
            guild.bank_tabs[usize::from(dst_tab)]
                .slots
                .remove(&dst_slot);
            guild.bank_tabs[usize::from(dst_tab)]
                .slot_metadata
                .remove(&dst_slot);
            guild.bank_tabs[usize::from(dst_tab)]
                .slots
                .insert(dst_slot, src_snapshot);
            guild.bank_tabs[usize::from(dst_tab)]
                .slot_metadata
                .insert(dst_slot, src_meta);
            if let Some(d_item) = dst_snapshot {
                guild.bank_tabs[usize::from(src_tab)]
                    .slots
                    .insert(src_slot, d_item);
                guild.bank_tabs[usize::from(src_tab)]
                    .slot_metadata
                    .insert(src_slot, dst_meta);
            }
        }

        let log_type = if src_tab == dst_tab {
            GuildBankEventLogTypeLikeCpp::MoveItem
        } else {
            GuildBankEventLogTypeLikeCpp::MoveItem2
        };
        guild.push_bank_log_like_cpp(
            src_tab,
            log_type,
            actor_guid,
            u64::from(moved_entry),
            moved_count.min(u32::from(u16::MAX)) as u16,
            dst_tab,
            now_unix,
        );

        let src_after = guild.bank_tabs[usize::from(src_tab)]
            .slots
            .get(&src_slot)
            .map(|i| i.item_guid);
        let dst_after = guild.bank_tabs[usize::from(dst_tab)]
            .slots
            .get(&dst_slot)
            .map(|i| i.item_guid);
        Ok((src_after, dst_after))
    }

    /// Returns all member GUIDs across all guilds (for daily withdrawal reset broadcast).
    #[must_use]
    pub fn all_guild_member_guids_like_cpp(&self) -> Vec<ObjectGuid> {
        let mut out = Vec::new();
        for entry in self.guilds.iter() {
            out.extend(entry.value().members.keys().copied());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guild::GuildMemberSeed;

    fn seed(low: i64, name: &str) -> GuildMemberSeed {
        GuildMemberSeed {
            guid: ObjectGuid::create_player(1, low),
            account_id: low as u32,
            name: name.to_owned(),
            level: 80,
            class_id: 1,
            race_id: 1,
            gender: 0,
            area_id: 12,
            online: true,
            now_unix: 1000,
        }
    }

    #[test]
    fn vault_merge_split_and_swap_preserve_counts_and_metadata() {
        let reg = GuildRegistry::new();
        let gm = seed(10, "VaultGM");
        let g = reg.create_guild("VaultOps", gm.clone(), 1000).unwrap();
        reg.buy_bank_tab_like_cpp(gm.guid, 0, 1001).unwrap();
        reg.buy_bank_tab_like_cpp(gm.guid, 1, 1002).unwrap();

        let g1 = ObjectGuid::create_item(1, 9001);
        let g2 = ObjectGuid::create_item(1, 9002);
        let g3 = ObjectGuid::create_item(1, 9003);
        reg.deposit_bank_item_like_cpp(
            gm.guid,
            0,
            0,
            GuildBankSlotItemLikeCpp {
                item_guid: g1,
                item_entry: 36909,
                count: 10,
                max_stack: 20,
            },
            1010,
        )
        .unwrap();
        reg.set_bank_slot_metadata_like_cpp(
            g.id,
            0,
            0,
            GuildBankItemMetadataLikeCpp {
                enchantment_id: 3789,
                ..Default::default()
            },
        );

        // Split 4 from tab 0 slot 0 -> tab 1 slot 5.
        let (src_after, dst_after) = reg
            .transfer_bank_to_bank_items_like_cpp(gm.guid, 0, 0, 1, 5, 4, g2, 1020)
            .unwrap();
        assert_eq!(src_after, Some(g1));
        assert_eq!(dst_after, Some(g2));
        let snap = reg.get_by_id(g.id).unwrap();
        assert_eq!(snap.bank_tabs[0].slots[&0].count, 6);
        assert_eq!(snap.bank_tabs[1].slots[&5].count, 4);
        assert_eq!(snap.bank_tabs[1].slot_metadata[&5].enchantment_id, 3789);

        // Merge tab 1 slot 5 back into tab 0 slot 0 (split_count = 0 -> full merge).
        let (s2, d2) = reg
            .transfer_bank_to_bank_items_like_cpp(gm.guid, 1, 5, 0, 0, 0, g3, 1030)
            .unwrap();
        assert_eq!(s2, None);
        assert_eq!(d2, Some(g1));
        let snap2 = reg.get_by_id(g.id).unwrap();
        assert_eq!(snap2.bank_tabs[0].slots[&0].count, 10);
        assert!(!snap2.bank_tabs[1].slots.contains_key(&5));
    }
}
