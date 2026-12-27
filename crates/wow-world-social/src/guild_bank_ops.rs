// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild bank helper operations and the 10 guild bank item-transfer handlers
//! (`GuildHandler.cpp`, Part-2 Wave P2.1d / #48).

use tracing::warn;
use wow_constants::InventoryResult;
use wow_core::ObjectGuid;
use wow_entities::{INVENTORY_SLOT_BAG_0, NULL_SLOT, is_inventory_pos};
use wow_packet::packets::guild::{
    MergeGuildBankItemWithGuildBankItem, MergeGuildBankItemWithItem, MergeItemWithGuildBankItem,
    MoveGuildBankItem, SplitGuildBankItem, SplitGuildBankItemToInventory, SplitItemToGuildBank,
    StoreGuildBankItem, SwapGuildBankItemWithGuildBankItem, SwapItemWithGuildBankItem,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::connection_identity::unix_now;
use wow_world_inventory::RepresentedGuildBankTabActionKindLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
use wow_world_inventory::{
    RepresentedGuildBankInventoryMoveLikeCpp, RepresentedGuildBankListRequestLikeCpp,
    RepresentedGuildBankMoneyMoveLikeCpp, RepresentedGuildBankTabActionLikeCpp,
};

use crate::guild_bank_handlers::GuildBankHandlerCxLikeCpp;

impl GuildBankHandlerCxLikeCpp<'_> {
    pub(crate) fn represented_guild_bank_can_interact_like_cpp(
        &self,
        banker: ObjectGuid,
    ) -> Option<u64> {
        self.represented_guild_bank_gameobject_can_interact_like_cpp(banker)?;
        let guild_id = self.resolved_represented_guild_id_like_cpp()?;
        (guild_id != 0).then_some(guild_id)
    }

    #[cfg_attr(not(any(test, feature = "test-fixtures")), allow(unused_variables))]
    pub(crate) fn record_guild_bank_list_request_like_cpp(
        &mut self,
        banker: ObjectGuid,
        tab: u8,
        full_update: bool,
    ) -> bool {
        let Some(guild_id) = self.represented_guild_bank_can_interact_like_cpp(banker) else {
            return false;
        };
        #[cfg(any(test, feature = "test-fixtures"))]
        if self.world_test_consumer {
            self.inventory
                .record_represented_guild_bank_list_request_like_cpp(
                    RepresentedGuildBankListRequestLikeCpp {
                        banker,
                        guild_id,
                        tab,
                        full_update,
                    },
                );
        }
        true
    }

    #[cfg_attr(not(any(test, feature = "test-fixtures")), allow(unused_variables))]
    pub(crate) fn guild_bank_inventory_move_like_cpp(
        &mut self,
        banker: ObjectGuid,
        to_char: bool,
        bank_tab: u8,
        bank_slot: u8,
        player_bag: u8,
        player_slot: u8,
        stack_count: u32,
    ) -> bool {
        let Some(guild_id) = self.represented_guild_bank_can_interact_like_cpp(banker) else {
            return false;
        };

        let auto_store_to_char_slot =
            player_bag == INVENTORY_SLOT_BAG_0 && player_slot == NULL_SLOT;
        if !auto_store_to_char_slot && !is_inventory_pos(player_bag, player_slot) {
            self.hub.shared().core.send_equip_error(
                InventoryResult::InternalBagError,
                None,
                None,
                0,
                0,
            );
            return false;
        }

        #[cfg(any(test, feature = "test-fixtures"))]
        if self.world_test_consumer {
            self.inventory
                .record_represented_guild_bank_inventory_move_like_cpp(
                    RepresentedGuildBankInventoryMoveLikeCpp {
                        banker,
                        guild_id,
                        to_char,
                        bank_tab,
                        bank_slot,
                        player_bag,
                        player_slot,
                        stack_count,
                    },
                );
        }
        true
    }

    #[cfg_attr(not(any(test, feature = "test-fixtures")), allow(unused_variables))]
    pub(crate) fn guild_bank_money_move_like_cpp(
        &mut self,
        banker: ObjectGuid,
        deposit: bool,
        money: u64,
    ) -> bool {
        if money == 0 {
            return false;
        }

        let Some(guild_id) = self.represented_guild_bank_can_interact_like_cpp(banker) else {
            return false;
        };

        if deposit
            && !self
                .inventory
                .resolved_player_money_like_cpp(self.hub.shared())
                .is_some_and(|player_money| player_money >= money)
        {
            return false;
        }

        if let (Some(actor_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.as_ref(),
        ) && reg.guild_id_for_player(&actor_guid) == Some(guild_id)
        {
            let now = unix_now().max(0) as u64;
            let op = if deposit {
                reg.deposit_bank_money_like_cpp(actor_guid, money, now)
            } else {
                reg.withdraw_bank_money_like_cpp(actor_guid, money, false, now)
            };
            if op.is_err() {
                return false;
            }
        }

        #[cfg(any(test, feature = "test-fixtures"))]
        if self.world_test_consumer {
            self.inventory
                .record_represented_guild_bank_money_move_like_cpp(
                    RepresentedGuildBankMoneyMoveLikeCpp {
                        banker,
                        guild_id,
                        deposit,
                        money,
                    },
                );
        }
        true
    }

    #[cfg_attr(not(any(test, feature = "test-fixtures")), allow(unused_variables))]
    pub(crate) fn guild_bank_buy_tab_like_cpp(&mut self, banker: ObjectGuid, tab: u8) -> bool {
        if !banker.is_empty()
            && self
                .represented_guild_bank_gameobject_can_interact_like_cpp(banker)
                .is_none()
        {
            return false;
        }

        let Some(guild_id) = self.resolved_represented_guild_id_like_cpp() else {
            return false;
        };
        if guild_id == 0 {
            return false;
        }

        if let (Some(actor_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.as_ref(),
        ) && reg.guild_id_for_player(&actor_guid) == Some(guild_id)
            && reg
                .buy_bank_tab_like_cpp(actor_guid, tab, unix_now().max(0) as u64)
                .is_err()
        {
            return false;
        }

        #[cfg(any(test, feature = "test-fixtures"))]
        if self.world_test_consumer {
            self.inventory
                .record_represented_guild_bank_tab_action_like_cpp(
                    RepresentedGuildBankTabActionLikeCpp {
                        banker: (!banker.is_empty()).then_some(banker),
                        guild_id,
                        tab: i32::from(tab),
                        action: RepresentedGuildBankTabActionKindLikeCpp::Buy,
                    },
                );
        }
        true
    }

    #[cfg_attr(not(any(test, feature = "test-fixtures")), allow(unused_variables))]
    pub(crate) fn guild_bank_update_tab_like_cpp(
        &mut self,
        banker: ObjectGuid,
        tab: u8,
        name: String,
        icon: String,
    ) -> bool {
        if name.is_empty() || icon.is_empty() {
            return false;
        }

        let Some(guild_id) = self.represented_guild_bank_can_interact_like_cpp(banker) else {
            return false;
        };

        if let (Some(actor_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.as_ref(),
        ) && reg.guild_id_for_player(&actor_guid) == Some(guild_id)
            && reg
                .update_bank_tab_info_like_cpp(actor_guid, tab, name.clone(), icon.clone())
                .is_err()
        {
            return false;
        }

        #[cfg(any(test, feature = "test-fixtures"))]
        if self.world_test_consumer {
            self.inventory
                .record_represented_guild_bank_tab_action_like_cpp(
                    RepresentedGuildBankTabActionLikeCpp {
                        banker: Some(banker),
                        guild_id,
                        tab: i32::from(tab),
                        action: RepresentedGuildBankTabActionKindLikeCpp::Update { name, icon },
                    },
                );
        }
        true
    }

    pub(crate) fn guild_bank_log_query_like_cpp(&mut self, tab: i32) -> bool {
        self.guild_bank_tab_action_without_banker_like_cpp(
            tab,
            RepresentedGuildBankTabActionKindLikeCpp::LogQuery,
        )
    }

    pub(crate) fn guild_bank_text_query_like_cpp(&mut self, tab: i32) -> bool {
        self.guild_bank_tab_action_without_banker_like_cpp(
            tab,
            RepresentedGuildBankTabActionKindLikeCpp::TextQuery,
        )
    }

    pub(crate) fn guild_bank_set_tab_text_like_cpp(&mut self, tab: i32, text: String) -> bool {
        if let (Some(actor_guid), Some(reg), Ok(tab_u8)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.as_ref(),
            u8::try_from(tab),
        ) && let Some(guild_id) = self.resolved_represented_guild_id_like_cpp()
            && reg.guild_id_for_player(&actor_guid) == Some(guild_id)
            && reg
                .set_bank_tab_text_like_cpp(actor_guid, tab_u8, text.clone())
                .is_err()
        {
            return false;
        }
        self.guild_bank_tab_action_without_banker_like_cpp(
            tab,
            RepresentedGuildBankTabActionKindLikeCpp::SetText { text },
        )
    }

    #[cfg_attr(not(any(test, feature = "test-fixtures")), allow(unused_variables))]
    fn guild_bank_tab_action_without_banker_like_cpp(
        &mut self,
        tab: i32,
        action: RepresentedGuildBankTabActionKindLikeCpp,
    ) -> bool {
        let Some(guild_id) = self.resolved_represented_guild_id_like_cpp() else {
            return false;
        };
        if guild_id == 0 {
            return false;
        }

        #[cfg(any(test, feature = "test-fixtures"))]
        if self.world_test_consumer {
            self.inventory
                .record_represented_guild_bank_tab_action_like_cpp(
                    RepresentedGuildBankTabActionLikeCpp {
                        banker: None,
                        guild_id,
                        tab,
                        action,
                    },
                );
        }
        true
    }

    /// `CMSG_STORE_GUILD_BANK_ITEM` (`GuildHandler.cpp:HandleStoreGuildBankItem`).
    pub async fn handle_store_guild_bank_item(&mut self, mut pkt: WorldPacket) {
        let Ok(StoreGuildBankItem(req)) = StoreGuildBankItem::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "StoreGuildBankItem parse failed"
            );
            return;
        };
        let bag = req.container_slot.unwrap_or(INVENTORY_SLOT_BAG_0);
        self.handle_live_guild_bank_inventory_transfer_like_cpp(
            req.banker,
            false,
            req.bank_tab,
            req.bank_slot,
            bag,
            req.container_item_slot,
            0,
        )
        .await;
    }

    /// `CMSG_SWAP_ITEM_WITH_GUILD_BANK_ITEM` (`GuildHandler.cpp:HandleSwapItemWithGuildBankItem`).
    pub async fn handle_swap_item_with_guild_bank_item(&mut self, mut pkt: WorldPacket) {
        let Ok(SwapItemWithGuildBankItem(req)) = SwapItemWithGuildBankItem::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "SwapItemWithGuildBankItem parse failed"
            );
            return;
        };
        let bag = req.container_slot.unwrap_or(INVENTORY_SLOT_BAG_0);
        self.handle_live_guild_bank_inventory_transfer_like_cpp(
            req.banker,
            true,
            req.bank_tab,
            req.bank_slot,
            bag,
            req.container_item_slot,
            0,
        )
        .await;
    }

    /// `CMSG_SWAP_GUILD_BANK_ITEM_WITH_GUILD_BANK_ITEM` (`GuildHandler.cpp`).
    pub async fn handle_swap_guild_bank_item_with_guild_bank_item(&mut self, mut pkt: WorldPacket) {
        let Ok(req) = SwapGuildBankItemWithGuildBankItem::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "SwapGuildBankItemWithGuildBankItem parse failed"
            );
            return;
        };
        self.handle_live_guild_bank_vault_transfer_like_cpp(
            req.banker,
            req.bank_tab[0],
            req.bank_slot[0],
            req.bank_tab[1],
            req.bank_slot[1],
            0,
        )
        .await;
    }

    /// `CMSG_MOVE_GUILD_BANK_ITEM` (`GuildHandler.cpp:HandleMoveGuildBankItem`).
    pub async fn handle_move_guild_bank_item(&mut self, mut pkt: WorldPacket) {
        let Ok(req) = MoveGuildBankItem::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "MoveGuildBankItem parse failed"
            );
            return;
        };
        self.handle_live_guild_bank_vault_transfer_like_cpp(
            req.banker,
            req.bank_tab,
            req.bank_slot,
            req.bank_tab1,
            req.bank_slot1,
            0,
        )
        .await;
    }

    /// `CMSG_MERGE_ITEM_WITH_GUILD_BANK_ITEM` (`GuildHandler.cpp`).
    pub async fn handle_merge_item_with_guild_bank_item(&mut self, mut pkt: WorldPacket) {
        let Ok(MergeItemWithGuildBankItem(req)) = MergeItemWithGuildBankItem::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "MergeItemWithGuildBankItem parse failed"
            );
            return;
        };
        let bag = req.container_slot.unwrap_or(INVENTORY_SLOT_BAG_0);
        self.handle_live_guild_bank_inventory_transfer_like_cpp(
            req.banker,
            false,
            req.bank_tab,
            req.bank_slot,
            bag,
            req.container_item_slot,
            req.stack_count,
        )
        .await;
    }

    /// `CMSG_SPLIT_ITEM_TO_GUILD_BANK` (`GuildHandler.cpp`).
    pub async fn handle_split_item_to_guild_bank(&mut self, mut pkt: WorldPacket) {
        let Ok(SplitItemToGuildBank(req)) = SplitItemToGuildBank::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "SplitItemToGuildBank parse failed"
            );
            return;
        };
        let bag = req.container_slot.unwrap_or(INVENTORY_SLOT_BAG_0);
        self.handle_live_guild_bank_inventory_transfer_like_cpp(
            req.banker,
            false,
            req.bank_tab,
            req.bank_slot,
            bag,
            req.container_item_slot,
            req.stack_count,
        )
        .await;
    }

    /// `CMSG_MERGE_GUILD_BANK_ITEM_WITH_ITEM` (`GuildHandler.cpp`).
    pub async fn handle_merge_guild_bank_item_with_item(&mut self, mut pkt: WorldPacket) {
        let Ok(MergeGuildBankItemWithItem(req)) = MergeGuildBankItemWithItem::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "MergeGuildBankItemWithItem parse failed"
            );
            return;
        };
        let bag = req.container_slot.unwrap_or(INVENTORY_SLOT_BAG_0);
        self.handle_live_guild_bank_inventory_transfer_like_cpp(
            req.banker,
            true,
            req.bank_tab,
            req.bank_slot,
            bag,
            req.container_item_slot,
            req.stack_count,
        )
        .await;
    }

    /// `CMSG_SPLIT_GUILD_BANK_ITEM_TO_INVENTORY` (`GuildHandler.cpp`).
    pub async fn handle_split_guild_bank_item_to_inventory(&mut self, mut pkt: WorldPacket) {
        let Ok(SplitGuildBankItemToInventory(req)) = SplitGuildBankItemToInventory::read(&mut pkt)
        else {
            warn!(
                account = self.hub.shared().core.account_id,
                "SplitGuildBankItemToInventory parse failed"
            );
            return;
        };
        let bag = req.container_slot.unwrap_or(INVENTORY_SLOT_BAG_0);
        self.handle_live_guild_bank_inventory_transfer_like_cpp(
            req.banker,
            true,
            req.bank_tab,
            req.bank_slot,
            bag,
            req.container_item_slot,
            req.stack_count,
        )
        .await;
    }

    /// `CMSG_MERGE_GUILD_BANK_ITEM_WITH_GUILD_BANK_ITEM` (`GuildHandler.cpp`).
    pub async fn handle_merge_guild_bank_item_with_guild_bank_item(
        &mut self,
        mut pkt: WorldPacket,
    ) {
        let Ok(MergeGuildBankItemWithGuildBankItem(req)) =
            MergeGuildBankItemWithGuildBankItem::read(&mut pkt)
        else {
            warn!(
                account = self.hub.shared().core.account_id,
                "MergeGuildBankItemWithGuildBankItem parse failed"
            );
            return;
        };
        self.handle_live_guild_bank_vault_transfer_like_cpp(
            req.banker,
            req.bank_tab,
            req.bank_slot,
            req.bank_tab1,
            req.bank_slot1,
            0,
        )
        .await;
    }

    /// `CMSG_SPLIT_GUILD_BANK_ITEM` (`GuildHandler.cpp`).
    pub async fn handle_split_guild_bank_item(&mut self, mut pkt: WorldPacket) {
        let Ok(SplitGuildBankItem(req)) = SplitGuildBankItem::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "SplitGuildBankItem parse failed"
            );
            return;
        };
        self.handle_live_guild_bank_vault_transfer_like_cpp(
            req.banker,
            req.bank_tab,
            req.bank_slot,
            req.bank_tab1,
            req.bank_slot1,
            req.stack_count,
        )
        .await;
    }
}

/// Validated pre-commit parameters for `SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB (173)`
/// (`SpellEffects.cpp:5265-5274`, `Guild.cpp:1612-1648`, `L3`/`L27` / `#48`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedGuildVaultTabUnlockLikeCpp {
    pub guild_id: u64,
    pub tab_id: u8,
    pub price_copper: u64,
    pub event_log: wow_persistence::GuildBankEventLogPersistRowLikeCpp,
}

/// Validate preconditions for unlocking guild bank `tab_id` under short read locks
/// (no locks are returned or held across `.await`).
pub fn prepare_unlock_guild_vault_tab_like_cpp(
    hub: wow_world_core::session::HubRef<'_>,
    player_guid: ObjectGuid,
    tab_id: u8,
    player_money: u64,
    now_unix: u64,
) -> Option<PreparedGuildVaultTabUnlockLikeCpp> {
    if usize::from(tab_id) >= wow_social::guild::GUILD_BANK_MAX_TABS {
        return None;
    }
    let reg = hub.core.directory.guild_registry.as_ref()?;
    let guild = reg.get_by_player(&player_guid)?;
    let guild_id = guild.id;
    if !guild.is_leader(&player_guid) || tab_id != guild.bank_tabs_count {
        return None;
    }
    // C++ `Guild.cpp:1633-1640`: tabs 0..6 cost `GetGuildBankTabPrice(tabId) * GOLD`;
    // tabs 6..8 (7th & 8th tabs unlocked by guild perks/spells) cost 0 copper.
    let price_copper = if usize::from(tab_id) < wow_social::guild::GUILD_BANK_MAX_TABS - 2 {
        wow_social::guild::guild_bank_tab_price_copper_like_cpp(tab_id).unwrap_or(0)
    } else {
        0
    };
    if player_money < price_copper {
        return None;
    }
    let next_log_guid = guild
        .bank_money_log
        .back()
        .map_or(1, |entry| entry.log_guid.saturating_add(1));
    let event_log = wow_persistence::GuildBankEventLogPersistRowLikeCpp {
        log_guid: next_log_guid,
        tab_id: wow_social::guild::GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP,
        event_type: wow_social::guild::GuildBankEventLogTypeLikeCpp::BuySlot as u8,
        player_guid_low: player_guid.counter() as u64,
        item_or_money: price_copper,
        item_stack_count: 0,
        dest_tab_id: tab_id,
        timestamp: now_unix,
    };
    Some(PreparedGuildVaultTabUnlockLikeCpp {
        guild_id,
        tab_id,
        price_copper,
        event_log,
    })
}

/// Execute the durable COMMIT fence for unlocking a guild bank tab via
/// `GuildPersistencePortLikeCpp::buy_guild_bank_tab_like_cpp`.
///
/// Returns `true` only on `Committed` (or when no persistence port is installed in
/// in-memory unit tests); returns `false` on `DefinitelyRolledBack` or `CommitOutcomeUnknown`.
pub async fn commit_unlock_guild_vault_tab_like_cpp(
    hub: wow_world_core::session::HubRef<'_>,
    prepared: &PreparedGuildVaultTabUnlockLikeCpp,
) -> bool {
    let Some(port) = hub.core.directory.guild_persistence.clone() else {
        return true;
    };
    matches!(
        port.buy_guild_bank_tab_like_cpp(
            prepared.guild_id,
            prepared.tab_id,
            Some(prepared.event_log),
        )
        .await,
        wow_persistence::GuildPersistenceOutcomeLikeCpp::Committed
    )
}

/// Apply the post-commit in-memory guild bank tab creation, broadcast
/// `SMSG_GUILD_EVENT_TAB_ADDED` (`0x29F3`, `CONNECTION_TYPE_REALM`) to all online guild
/// members, and send `SMSG_GUILD_PERMISSIONS_QUERY_RESULTS` (`Guild.cpp:1642-1648`).
pub fn apply_and_broadcast_unlocked_guild_vault_tab_like_cpp(
    hub: wow_world_core::session::HubRef<'_>,
    player_guid: ObjectGuid,
    tab_id: u8,
    now_unix: u64,
) -> bool {
    use wow_packet::ServerPacket;
    use wow_packet::packets::guild::{GuildPermissionsQueryResults, GuildRankTabPermissionsWire};
    use wow_packet::packets::misc::GuildEventTabAdded;

    let Some(reg) = hub.core.directory.guild_registry.as_ref() else {
        return false;
    };
    if reg
        .buy_bank_tab_like_cpp(player_guid, tab_id, now_unix)
        .is_err()
    {
        return false;
    }
    let Some(guild) = reg.get_by_player(&player_guid) else {
        return false;
    };
    let member_guids: Vec<ObjectGuid> = guild.members.keys().copied().collect();
    let tab_added_bytes = GuildEventTabAdded.to_bytes();
    if !wow_world_core::session::directory::send_realm_packet_to_guids_from_core_like_cpp(
        hub.core,
        &member_guids,
        &tab_added_bytes,
    ) {
        hub.core.send_packet_realm(&GuildEventTabAdded);
    }

    if let Some(member) = guild.member(&player_guid)
        && let Some(rank) = guild.rank_by_id(member.rank_id)
    {
        let tabs = (0..usize::from(guild.bank_tabs_count)
            .min(wow_social::guild::GUILD_BANK_MAX_TABS))
            .map(|i| GuildRankTabPermissionsWire {
                flags: i32::from(rank.tab_rights[i].flags),
                withdraw_item_limit: rank.tab_rights[i].withdraw_item_limit as i32,
            })
            .collect();
        hub.core.send_packet_realm(&GuildPermissionsQueryResults {
            rank_id: u32::from(rank.rank_id),
            flags: rank.rights as i32,
            withdraw_gold_limit: rank.bank_money_per_day as i32,
            num_tabs: i32::from(guild.bank_tabs_count),
            tabs,
        });
    }
    true
}
