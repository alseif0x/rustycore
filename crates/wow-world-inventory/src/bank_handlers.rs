// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Bank flag admission, mutation and complete Player VALUES publication.

use crate::InventoryState;
use wow_constants::ClientOpcodes;
use wow_handler::{
    DuplicateHandlerRegistrationLikeCpp, HandlerFuture, PacketHandlerEntry, PacketProcessing,
    RegistryBuilder, SessionStatus,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::{
    NpcInteractionAccessLikeCpp, OwnedInventoryAccessLikeCpp, PacketPublicationAccessLikeCpp,
};
use wow_world_interaction::InteractionState;

pub fn can_use_current_bank_with_access_like_cpp(
    interaction: &InteractionState,
    npc: &NpcInteractionAccessLikeCpp<'_>,
    inventory: &OwnedInventoryAccessLikeCpp<'_>,
) -> bool {
    let Some(banker_guid) = interaction.player_interaction_source_guid_with_access_like_cpp(npc)
    else {
        return false;
    };
    if Some(banker_guid) == inventory.player_guid_like_cpp() {
        return true;
    }
    npc.represented_npc_can_interact_with_like_cpp(
        banker_guid,
        wow_constants::NPCFlags1::BANKER.bits(),
        0,
    )
    .is_some()
}

pub struct BankSlotFlagApplicationCxLikeCpp<'a> {
    pub(crate) state: &'a mut InventoryState,
    interaction: &'a InteractionState,
    npc: NpcInteractionAccessLikeCpp<'a>,
    pub(crate) inventory: OwnedInventoryAccessLikeCpp<'a>,
    pub(crate) publication: PacketPublicationAccessLikeCpp<'a>,
    pub(crate) item_store: Option<&'a std::sync::Arc<wow_data::ItemStore>>,
    pub(crate) item_stats_store: Option<&'a std::sync::Arc<wow_data::ItemStatsStore>>,
    pub(crate) item_guid_generator: Option<std::sync::Arc<wow_core::ObjectGuidGenerator>>,
}

impl<'a> BankSlotFlagApplicationCxLikeCpp<'a> {
    pub fn new(
        state: &'a mut InventoryState,
        interaction: &'a InteractionState,
        npc: NpcInteractionAccessLikeCpp<'a>,
        inventory: OwnedInventoryAccessLikeCpp<'a>,
        publication: PacketPublicationAccessLikeCpp<'a>,
        item_store: Option<&'a std::sync::Arc<wow_data::ItemStore>>,
        item_stats_store: Option<&'a std::sync::Arc<wow_data::ItemStatsStore>>,
    ) -> Self {
        Self {
            state,
            interaction,
            npc,
            inventory,
            publication,
            item_store,
            item_stats_store,
            item_guid_generator: None,
        }
    }

    pub fn with_item_gen(
        mut self,
        generator: &std::sync::Arc<wow_core::ObjectGuidGenerator>,
    ) -> Self {
        self.item_guid_generator = Some(std::sync::Arc::clone(generator));
        self
    }

    /// Existing Rust behavior only: target Opcodes.cpp:289 registers this
    /// opcode STATUS_UNHANDLED / Handle_NULL. That difference remains F6.
    pub fn change_bank_bag_slot_flag_like_cpp(
        &mut self,
        packet: wow_packet::packets::misc::ChangeBankBagSlotFlag,
    ) {
        if !can_use_current_bank_with_access_like_cpp(self.interaction, &self.npc, &self.inventory)
        {
            tracing::debug!(
                account = self.npc.account_id_like_cpp(),
                "ChangeBankBagSlotFlag rejected: player cannot use current bank"
            );
            return;
        }
        let Ok(slot) = usize::try_from(packet.slot) else {
            return;
        };
        if slot >= 7 {
            tracing::debug!(
                slot = packet.slot,
                account = self.npc.account_id_like_cpp(),
                "ChangeBankBagSlotFlag rejected: invalid bank bag slot"
            );
            return;
        }
        if packet.flag >= u32::BITS {
            tracing::debug!(
                flag = packet.flag,
                account = self.npc.account_id_like_cpp(),
                "ChangeBankBagSlotFlag rejected: invalid flag bit"
            );
            return;
        }
        let Some(current) = self
            .state
            .represented_bank_bag_slot_flag_with_access_like_cpp(&self.inventory, slot)
        else {
            return;
        };
        let mask = 1u32 << packet.flag;
        let updated = if packet.enabled {
            current | mask
        } else {
            current & !mask
        };
        if !self
            .state
            .set_represented_bank_bag_slot_flag_with_access_like_cpp(&self.inventory, slot, updated)
        {
            return;
        }
        self.state
            .send_player_bank_bag_slot_flag_update_with_access_like_cpp(
                &self.inventory,
                &self.publication,
                self.item_store,
                self.item_stats_store,
                slot,
                updated,
            );
    }
}

pub trait BankHandlerHostLikeCpp<C>:
    crate::ItemSessionHostLikeCpp + crate::BattlePetSessionHostLikeCpp
{
    fn bank_slot_flag_handler_cx_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a C,
    ) -> BankSlotFlagApplicationCxLikeCpp<'a>;
}

fn thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: BankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match wow_packet::packets::misc::ChangeBankBagSlotFlag::read(&mut pkt) {
            Ok(change) => session
                .bank_slot_flag_handler_cx_like_cpp(catalogs)
                .change_bank_bag_slot_flag_like_cpp(change),
            Err(e) => tracing::warn!("Failed to read ChangeBankBagSlotFlag: {e}"),
        }
    })
}

fn handle_split_item_thunk<'a, S: BankHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        let item_guid_generator = session
            .bank_slot_flag_handler_cx_like_cpp(catalogs)
            .item_guid_generator;
        if let Some(item_guid_generator) = item_guid_generator {
            crate::item_misc_ops::handle_split_item_like_cpp(
                session,
                item_guid_generator.as_ref(),
                pkt,
            );
        }
    })
}

fn handle_socket_gems_thunk<'a, S: BankHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    _catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        crate::item_misc_ops::handle_socket_gems_like_cpp(session, pkt);
    })
}

fn handle_read_item_thunk<'a, S: BankHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    _catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        crate::item_misc_ops::handle_read_item_like_cpp(session, pkt);
    })
}

fn handle_remove_new_item_thunk<'a, S: BankHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    _catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        crate::item_misc_ops::handle_remove_new_item_like_cpp(session, pkt);
    })
}

fn handle_wrap_item_thunk<'a, S: BankHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    _catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        crate::item_misc_ops::handle_wrap_item_like_cpp(session, pkt);
    })
}

fn handle_use_critter_item_thunk<'a, S: BankHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    _catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        crate::item_misc_ops::handle_use_critter_item_like_cpp(session, pkt).await;
    })
}

pub fn register_bank_handlers_like_cpp<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: BankHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ChangeBankBagSlotFlag,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_change_bank_bag_slot_flag",
        handler: thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SplitItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_split_item",
        handler: handle_split_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SocketGems,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_socket_gems",
        handler: handle_socket_gems_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ReadItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_read_item",
        handler: handle_read_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::RemoveNewItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_remove_new_item",
        handler: handle_remove_new_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::WrapItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_wrap_item",
        handler: handle_wrap_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::UseCritterItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_use_critter_item",
        handler: handle_use_critter_item_thunk::<S, C>,
    })?;
    Ok(())
}
