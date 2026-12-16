// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild bank handler family.
//!
//! C++ source of truth: `GuildHandler.cpp` (`HandleGuildBankActivate`,
//! `HandleGuildBankQueryTab`, `HandleGuildBankBuyTab`, `HandleGuildBankUpdateTab`,
//! `HandleGuildBankDepositMoney`, `HandleGuildBankWithdrawMoney`,
//! `HandleGuildBankLogQuery`, `HandleGuildBankTextQuery`,
//! `HandleGuildBankSetTabText`, `HandleAutoGuildBankItem`,
//! `HandleAutoStoreGuildBankItem`). The family owns the packet bodies, the
//! guild-bank GameObject interaction gate and the represented request records;
//! the World session only lends the hub, inventory, social and world-entity
//! state (#1263 F5). Bodies are moved unchanged from the World shell.

use crate::SessionSocialLimits;
use tracing::warn;
use wow_constants::ClientOpcodes;
use wow_core::ObjectGuid;
use wow_entities::GAMEOBJECT_TYPE_GUILD_BANK;
use wow_handler::{
    DuplicateHandlerRegistrationLikeCpp, HandlerFuture, PacketHandlerEntry, PacketProcessing,
    RegistryBuilder, SessionStatus,
};
use wow_packet::packets::misc::{
    AutoGuildBankItem, AutoStoreGuildBankItem, GuildBankActivate, GuildBankBuyTab,
    GuildBankDepositMoney, GuildBankLogQuery, GuildBankQueryTab, GuildBankSetTabText,
    GuildBankTextQuery, GuildBankUpdateTab, GuildBankWithdrawMoney, GuildCommandResult,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::HubMut;
use wow_world_entities::WorldEntitiesState;
use wow_world_inventory::InventoryState;

/// Borrowed inputs of one guild bank handler invocation.
pub struct GuildBankHandlerCxLikeCpp<'a> {
    pub(crate) hub: HubMut<'a>,
    pub(crate) inventory: &'a mut InventoryState,
    pub(crate) social: &'a SessionSocialLimits,
    pub(crate) world_entities: &'a WorldEntitiesState,
    /// The host's World-test flag (World passes `cfg!(test)`); the represented
    /// request records are World-test evidence only.
    #[cfg_attr(not(any(test, feature = "test-fixtures")), allow(dead_code))]
    pub(crate) world_test_consumer: bool,
}

impl<'a> GuildBankHandlerCxLikeCpp<'a> {
    pub fn new(
        hub: HubMut<'a>,
        inventory: &'a mut InventoryState,
        social: &'a SessionSocialLimits,
        world_entities: &'a WorldEntitiesState,
        world_test_consumer: bool,
    ) -> Self {
        Self {
            hub,
            inventory,
            social,
            world_entities,
            world_test_consumer,
        }
    }

    pub(crate) fn resolved_represented_guild_id_like_cpp(&self) -> Option<u64> {
        crate::resolved_represented_guild_id_like_cpp(&self.hub.shared(), self.social)
    }

    /// C++ `Player::GetGameObjectIfCanInteractWith(guid, GAMEOBJECT_TYPE_GUILD_BANK)`.
    pub(crate) fn represented_guild_bank_gameobject_can_interact_like_cpp(
        &self,
        banker: ObjectGuid,
    ) -> Option<()> {
        let state = self
            .world_entities
            .represented_gameobject_use_state_like_cpp(banker)?;
        if state.go_type.map(u32::from) != Some(GAMEOBJECT_TYPE_GUILD_BANK) {
            return None;
        }

        self.world_entities
            .represented_gameobject_can_interact_with_like_cpp(self.hub.shared(), banker, 10.0)
            .map(|_| ())
    }

    /// CMSG_GUILD_BANK_ACTIVATE — click a guild-bank GameObject.
    ///
    /// C++ ref: `WorldSession::HandleGuildBankActivate`.
    pub async fn handle_guild_bank_activate(&mut self, mut pkt: WorldPacket) {
        let packet = match GuildBankActivate::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildBankActivate parse failed: {error}"
                );
                return;
            }
        };

        if self
            .represented_guild_bank_gameobject_can_interact_like_cpp(packet.banker)
            .is_none()
        {
            return;
        }

        match self.resolved_represented_guild_id_like_cpp() {
            Some(0) => {
                self.hub
                    .shared()
                    .core
                    .send_packet(&GuildCommandResult::player_not_in_guild_view_tab_like_cpp());
                return;
            }
            Some(_) => {}
            None => return,
        }

        let _accepted =
            self.record_guild_bank_list_request_like_cpp(packet.banker, 0, packet.full_update);
    }

    /// CMSG_GUILD_BANK_QUERY_TAB — request a single guild-bank tab.
    ///
    /// C++ ref: `WorldSession::HandleGuildBankQueryTab`.
    pub async fn handle_guild_bank_query_tab(&mut self, mut pkt: WorldPacket) {
        let packet = match GuildBankQueryTab::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildBankQueryTab parse failed: {error}"
                );
                return;
            }
        };

        if self
            .represented_guild_bank_gameobject_can_interact_like_cpp(packet.banker)
            .is_none()
        {
            return;
        }

        if self
            .resolved_represented_guild_id_like_cpp()
            .is_none_or(|guild_id| guild_id == 0)
        {
            return;
        }

        let _accepted =
            self.record_guild_bank_list_request_like_cpp(packet.banker, packet.tab, true);
    }

    /// CMSG_GUILD_BANK_BUY_TAB — buy a guild-bank tab.
    ///
    /// C++ ref: `WorldSession::HandleGuildBankBuyTab`.
    pub async fn handle_guild_bank_buy_tab(&mut self, mut pkt: WorldPacket) {
        let packet = match GuildBankBuyTab::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildBankBuyTab parse failed: {error}"
                );
                return;
            }
        };

        if self.guild_bank_buy_tab_like_cpp(packet.banker, packet.bank_tab)
            && let Some(guild_id) = self.resolved_represented_guild_id_like_cpp()
            && let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref()
            && let Some(g) = reg.get_by_id(guild_id)
        {
            let ev = g.bank_money_log.back().map(|e| {
                wow_persistence::GuildBankEventLogPersistRowLikeCpp {
                    log_guid: e.log_guid,
                    tab_id: e.tab_id,
                    event_type: e.event_type as u8,
                    player_guid_low: e.player_guid.counter() as u64,
                    item_or_money: e.item_or_money,
                    item_stack_count: e.item_stack_count,
                    dest_tab_id: e.dest_tab_id,
                    timestamp: e.timestamp,
                }
            });
            self.persist_buy_bank_tab(guild_id, packet.bank_tab, ev).await;
        }
    }

    /// CMSG_GUILD_BANK_UPDATE_TAB — rename/update a guild-bank tab.
    ///
    /// C++ ref: `WorldSession::HandleGuildBankUpdateTab`.
    pub async fn handle_guild_bank_update_tab(&mut self, mut pkt: WorldPacket) {
        let packet = match GuildBankUpdateTab::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildBankUpdateTab parse failed: {error}"
                );
                return;
            }
        };

        let name = packet.name.clone();
        let icon = packet.icon.clone();
        if self.guild_bank_update_tab_like_cpp(packet.banker, packet.bank_tab, packet.name, packet.icon)
            && let Some(guild_id) = self.resolved_represented_guild_id_like_cpp()
        {
            self.persist_bank_tab_info(guild_id, packet.bank_tab, name, icon).await;
        }
    }

    /// CMSG_GUILD_BANK_DEPOSIT_MONEY — deposit player money into the guild bank.
    ///
    /// C++ ref: `WorldSession::HandleGuildBankDepositMoney`.
    pub async fn handle_guild_bank_deposit_money(&mut self, mut pkt: WorldPacket) {
        let packet = match GuildBankDepositMoney::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildBankDepositMoney parse failed: {error}"
                );
                return;
            }
        };

        if self.guild_bank_money_move_like_cpp(packet.banker, true, packet.money)
            && let Some(guild_id) = self.resolved_represented_guild_id_like_cpp()
            && let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref()
            && let Some(g) = reg.get_by_id(guild_id)
        {
            let ev = g.bank_money_log.back().map(|e| {
                wow_persistence::GuildBankEventLogPersistRowLikeCpp {
                    log_guid: e.log_guid,
                    tab_id: e.tab_id,
                    event_type: e.event_type as u8,
                    player_guid_low: e.player_guid.counter() as u64,
                    item_or_money: e.item_or_money,
                    item_stack_count: e.item_stack_count,
                    dest_tab_id: e.dest_tab_id,
                    timestamp: e.timestamp,
                }
            });
            self.persist_bank_money(guild_id, g.bank_money, None, ev).await;
        }
    }

    /// CMSG_GUILD_BANK_WITHDRAW_MONEY — withdraw money from the guild bank.
    ///
    /// C++ ref: `WorldSession::HandleGuildBankWithdrawMoney`.
    pub async fn handle_guild_bank_withdraw_money(&mut self, mut pkt: WorldPacket) {
        let packet = match GuildBankWithdrawMoney::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildBankWithdrawMoney parse failed: {error}"
                );
                return;
            }
        };

        if self.guild_bank_money_move_like_cpp(packet.banker, false, packet.money)
            && let Some(guild_id) = self.resolved_represented_guild_id_like_cpp()
            && let Some(actor_guid) = self.hub.shared().core.player_guid()
            && let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref()
            && let Some(g) = reg.get_by_id(guild_id)
        {
            let withdraw_row = g
                .members
                .get(&actor_guid)
                .map(|m| (actor_guid.counter() as u64, m.bank_withdraw_money));
            let ev = g.bank_money_log.back().map(|e| {
                wow_persistence::GuildBankEventLogPersistRowLikeCpp {
                    log_guid: e.log_guid,
                    tab_id: e.tab_id,
                    event_type: e.event_type as u8,
                    player_guid_low: e.player_guid.counter() as u64,
                    item_or_money: e.item_or_money,
                    item_stack_count: e.item_stack_count,
                    dest_tab_id: e.dest_tab_id,
                    timestamp: e.timestamp,
                }
            });
            self.persist_bank_money(guild_id, g.bank_money, withdraw_row, ev)
                .await;
        }
    }

    /// CMSG_GUILD_BANK_LOG_QUERY — request a guild-bank tab log.
    ///
    /// C++ ref: `WorldSession::HandleGuildBankLogQuery`.
    pub async fn handle_guild_bank_log_query(&mut self, mut pkt: WorldPacket) {
        let packet = match GuildBankLogQuery::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildBankLogQuery parse failed: {error}"
                );
                return;
            }
        };

        let _accepted = self.guild_bank_log_query_like_cpp(packet.tab);
    }

    /// CMSG_GUILD_BANK_TEXT_QUERY — request a guild-bank tab text.
    ///
    /// C++ ref: `WorldSession::HandleGuildBankTextQuery`.
    pub async fn handle_guild_bank_text_query(&mut self, mut pkt: WorldPacket) {
        let packet = match GuildBankTextQuery::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildBankTextQuery parse failed: {error}"
                );
                return;
            }
        };

        let _accepted = self.guild_bank_text_query_like_cpp(packet.tab);
    }

    /// CMSG_GUILD_BANK_SET_TAB_TEXT — update a guild-bank tab text.
    ///
    /// C++ ref: `WorldSession::HandleGuildBankSetTabText`.
    pub async fn handle_guild_bank_set_tab_text(&mut self, mut pkt: WorldPacket) {
        let packet = match GuildBankSetTabText::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildBankSetTabText parse failed: {error}"
                );
                return;
            }
        };

        let text = packet.tab_text.clone();
        if self.guild_bank_set_tab_text_like_cpp(packet.tab, packet.tab_text)
            && let Ok(tab_id) = u8::try_from(packet.tab)
            && let Some(guild_id) = self.resolved_represented_guild_id_like_cpp()
        {
            self.persist_bank_tab_text(guild_id, tab_id, text).await;
        }
    }

    /// CMSG_AUTO_GUILD_BANK_ITEM — move from player inventory into a guild-bank slot.
    ///
    /// C++ ref: `WorldSession::HandleAutoGuildBankItem`.
    pub async fn handle_auto_guild_bank_item(&mut self, mut pkt: WorldPacket) {
        let packet = match AutoGuildBankItem::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "AutoGuildBankItem parse failed: {error}"
                );
                return;
            }
        };

        let player_bag = packet
            .container_slot
            .unwrap_or(wow_entities::INVENTORY_SLOT_BAG_0);
        let _accepted = self.guild_bank_inventory_move_like_cpp(
            packet.banker,
            false,
            packet.bank_tab,
            packet.bank_slot,
            player_bag,
            packet.container_item_slot,
            0,
        );
    }

    /// CMSG_AUTO_STORE_GUILD_BANK_ITEM — auto-store from a guild-bank slot into inventory.
    ///
    /// C++ ref: `WorldSession::HandleAutoStoreGuildBankItem`.
    pub async fn handle_auto_store_guild_bank_item(&mut self, mut pkt: WorldPacket) {
        let packet = match AutoStoreGuildBankItem::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "AutoStoreGuildBankItem parse failed: {error}"
                );
                return;
            }
        };

        let _accepted = self.guild_bank_inventory_move_like_cpp(
            packet.banker,
            true,
            packet.bank_tab,
            packet.bank_slot,
            wow_entities::INVENTORY_SLOT_BAG_0,
            wow_entities::NULL_SLOT,
            0,
        );
    }
}

/// Builds a guild bank handler context from a host's state.
pub trait GuildBankHandlerHostLikeCpp<C> {
    fn guild_bank_handler_cx_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a C,
    ) -> GuildBankHandlerCxLikeCpp<'a>;
}

fn handle_guild_bank_activate_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_bank_handler_cx_like_cpp(catalogs)
            .handle_guild_bank_activate(pkt)
            .await;
    })
}

fn handle_guild_bank_query_tab_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_bank_handler_cx_like_cpp(catalogs)
            .handle_guild_bank_query_tab(pkt)
            .await;
    })
}

fn handle_guild_bank_buy_tab_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_bank_handler_cx_like_cpp(catalogs)
            .handle_guild_bank_buy_tab(pkt)
            .await;
    })
}

fn handle_guild_bank_update_tab_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_bank_handler_cx_like_cpp(catalogs)
            .handle_guild_bank_update_tab(pkt)
            .await;
    })
}

fn handle_guild_bank_deposit_money_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_bank_handler_cx_like_cpp(catalogs)
            .handle_guild_bank_deposit_money(pkt)
            .await;
    })
}

fn handle_guild_bank_withdraw_money_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_bank_handler_cx_like_cpp(catalogs)
            .handle_guild_bank_withdraw_money(pkt)
            .await;
    })
}

fn handle_guild_bank_log_query_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_bank_handler_cx_like_cpp(catalogs)
            .handle_guild_bank_log_query(pkt)
            .await;
    })
}

fn handle_guild_bank_text_query_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_bank_handler_cx_like_cpp(catalogs)
            .handle_guild_bank_text_query(pkt)
            .await;
    })
}

fn handle_guild_bank_set_tab_text_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_bank_handler_cx_like_cpp(catalogs)
            .handle_guild_bank_set_tab_text(pkt)
            .await;
    })
}

fn handle_auto_guild_bank_item_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_bank_handler_cx_like_cpp(catalogs)
            .handle_auto_guild_bank_item(pkt)
            .await;
    })
}

fn handle_auto_store_guild_bank_item_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_bank_handler_cx_like_cpp(catalogs)
            .handle_auto_store_guild_bank_item(pkt)
            .await;
    })
}
fn handle_store_guild_bank_item_thunk<'a, S: GuildBankHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_bank_handler_cx_like_cpp(c)
            .handle_store_guild_bank_item(pkt)
            .await
    })
}
fn handle_swap_item_with_guild_bank_item_thunk<
    'a,
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_bank_handler_cx_like_cpp(c)
            .handle_swap_item_with_guild_bank_item(pkt)
            .await
    })
}
fn handle_swap_guild_bank_item_with_guild_bank_item_thunk<
    'a,
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_bank_handler_cx_like_cpp(c)
            .handle_swap_guild_bank_item_with_guild_bank_item(pkt)
            .await
    })
}
fn handle_move_guild_bank_item_thunk<'a, S: GuildBankHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_bank_handler_cx_like_cpp(c)
            .handle_move_guild_bank_item(pkt)
            .await
    })
}
fn handle_merge_item_with_guild_bank_item_thunk<
    'a,
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_bank_handler_cx_like_cpp(c)
            .handle_merge_item_with_guild_bank_item(pkt)
            .await
    })
}
fn handle_split_item_to_guild_bank_thunk<'a, S: GuildBankHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_bank_handler_cx_like_cpp(c)
            .handle_split_item_to_guild_bank(pkt)
            .await
    })
}
fn handle_merge_guild_bank_item_with_item_thunk<
    'a,
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_bank_handler_cx_like_cpp(c)
            .handle_merge_guild_bank_item_with_item(pkt)
            .await
    })
}
fn handle_split_guild_bank_item_to_inventory_thunk<
    'a,
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_bank_handler_cx_like_cpp(c)
            .handle_split_guild_bank_item_to_inventory(pkt)
            .await
    })
}
fn handle_merge_guild_bank_item_with_guild_bank_item_thunk<
    'a,
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_bank_handler_cx_like_cpp(c)
            .handle_merge_guild_bank_item_with_guild_bank_item(pkt)
            .await
    })
}
fn handle_split_guild_bank_item_thunk<'a, S: GuildBankHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_bank_handler_cx_like_cpp(c)
            .handle_split_guild_bank_item(pkt)
            .await
    })
}

/// Registers the guild bank handlers on the packet registry.
pub fn register_guild_bank_handlers_like_cpp<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: GuildBankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildBankActivate,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_bank_activate",
        handler: handle_guild_bank_activate_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildBankQueryTab,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_bank_query_tab",
        handler: handle_guild_bank_query_tab_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildBankBuyTab,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_bank_buy_tab",
        handler: handle_guild_bank_buy_tab_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildBankUpdateTab,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_bank_update_tab",
        handler: handle_guild_bank_update_tab_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildBankDepositMoney,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_bank_deposit_money",
        handler: handle_guild_bank_deposit_money_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildBankWithdrawMoney,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_bank_withdraw_money",
        handler: handle_guild_bank_withdraw_money_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildBankLogQuery,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_bank_log_query",
        handler: handle_guild_bank_log_query_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildBankTextQuery,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_bank_text_query",
        handler: handle_guild_bank_text_query_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildBankSetTabText,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_bank_set_tab_text",
        handler: handle_guild_bank_set_tab_text_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::AutoGuildBankItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_auto_guild_bank_item",
        handler: handle_auto_guild_bank_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::AutoStoreGuildBankItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_auto_store_guild_bank_item",
        handler: handle_auto_store_guild_bank_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::StoreGuildBankItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_store_guild_bank_item",
        handler: handle_store_guild_bank_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SwapItemWithGuildBankItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_swap_item_with_guild_bank_item",
        handler: handle_swap_item_with_guild_bank_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SwapGuildBankItemWithGuildBankItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_swap_guild_bank_item_with_guild_bank_item",
        handler: handle_swap_guild_bank_item_with_guild_bank_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MoveGuildBankItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_move_guild_bank_item",
        handler: handle_move_guild_bank_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MergeItemWithGuildBankItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_merge_item_with_guild_bank_item",
        handler: handle_merge_item_with_guild_bank_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SplitItemToGuildBank,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_split_item_to_guild_bank",
        handler: handle_split_item_to_guild_bank_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MergeGuildBankItemWithItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_merge_guild_bank_item_with_item",
        handler: handle_merge_guild_bank_item_with_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SplitGuildBankItemToInventory,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_split_guild_bank_item_to_inventory",
        handler: handle_split_guild_bank_item_to_inventory_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MergeGuildBankItemWithGuildBankItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_merge_guild_bank_item_with_guild_bank_item",
        handler: handle_merge_guild_bank_item_with_guild_bank_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SplitGuildBankItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_split_guild_bank_item",
        handler: handle_split_guild_bank_item_thunk::<S, C>,
    })?;
    Ok(())
}
