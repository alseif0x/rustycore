// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Player query handlers that only need the hub and packet publication.
//!
//! C++ source of truth: `WorldSession::HandleQueryTimeOpcode`,
//! `WorldSession::HandleQueryNextMailTime` and `WorldSession::HandleSetSelection`
//! (`src/server/game/Handlers/{Query,Mail,Misc}Handler.cpp`). The family owns
//! these three packet bodies; the World session only builds the borrowed hub
//! context (#1263 F5). The remaining player handlers stay in the shell while
//! they call shell-owned seams (far sight visibility, live-intent stand state,
//! title persistence, item purchase data).

use std::sync::Arc;

use tracing::info;
use wow_constants::{ClientOpcodes, UnitStandStateType};
use wow_core::{GameTime, ObjectGuid};
use wow_handler::{
    DuplicateHandlerRegistrationLikeCpp, HandlerFuture, PacketHandlerEntry, PacketProcessing,
    RegistryBuilder, SessionStatus,
};
use wow_packet::packets::character::SetTitle;
use wow_packet::packets::item::{GetItemPurchaseData, SetItemPurchaseData};
use wow_packet::packets::misc::{FarSight, StandStateChange};
use wow_packet::packets::misc::{MailNextTimeEntry, MailQueryNextTimeResult, QueryTimeResponse};
use wow_packet::packets::spell::SetActionButton;
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::entity_update_bridge::player_values_update_to_update_object;
use wow_world_core::session::{
    HubMut, PacketPublicationAccessLikeCpp, RepresentedLiveIntentApplyOutcomeLikeCpp,
    RepresentedLiveIntentLikeCpp, RepresentedStandStateChangedLikeCpp,
};
use wow_world_instances::InstanceState;
use wow_world_inventory::InventoryState;
use wow_world_lifecycle::SessionLifecycleState;
use wow_world_quest::SessionQuestState;
use wow_world_visibility::VisibilityState;

pub use wow_world_inventory::vendor::item_purchase_contents_from_extended_cost;

/// Borrowed inputs of one player query handler invocation.
pub struct PlayerHandlerCxLikeCpp<'a> {
    pub(crate) hub: HubMut<'a>,
    #[cfg_attr(not(any(test, feature = "test-fixtures")), allow(dead_code))]
    quest_state: &'a mut SessionQuestState,
    pub(crate) inventory: &'a mut InventoryState,
    pub(crate) lifecycle: &'a SessionLifecycleState,
    visibility: &'a mut VisibilityState,
    instances: &'a InstanceState,
    item_guid_generator: Option<&'a wow_core::ObjectGuidGenerator>,
    player_bootstrap: Option<&'a wow_world_core::session::PlayerBootstrapCatalogsLikeCpp>,
}

impl<'a> PlayerHandlerCxLikeCpp<'a> {
    pub fn new(
        hub: HubMut<'a>,
        quest_state: &'a mut SessionQuestState,
        inventory: &'a mut InventoryState,
        lifecycle: &'a SessionLifecycleState,
        visibility: &'a mut VisibilityState,
        instances: &'a InstanceState,
    ) -> Self {
        Self {
            hub,
            quest_state,
            inventory,
            lifecycle,
            visibility,
            instances,
            item_guid_generator: None,
            player_bootstrap: None,
        }
    }

    #[must_use]
    pub fn with_item_guid_generator_like_cpp(
        mut self,
        generator: &'a wow_core::ObjectGuidGenerator,
    ) -> Self {
        self.item_guid_generator = Some(generator);
        self
    }

    #[must_use]
    pub fn with_player_bootstrap_like_cpp(
        mut self,
        bootstrap: &'a wow_world_core::session::PlayerBootstrapCatalogsLikeCpp,
    ) -> Self {
        self.player_bootstrap = Some(bootstrap);
        self
    }

    pub(crate) fn talent_tabs_arc_like_cpp(&self) -> Option<Arc<wow_data::TalentTabStore>> {
        self.player_bootstrap
            .map(|b| Arc::clone(&b.talent_tabs))
    }

    pub(crate) fn glyph_properties_arc_like_cpp(
        &self,
    ) -> Option<Arc<wow_data::GlyphPropertiesStore>> {
        self.player_bootstrap
            .map(|b| Arc::clone(&b.glyph_properties))
    }

    pub(crate) fn item_guid_generator_like_cpp(&self) -> Option<&'a wow_core::ObjectGuidGenerator> {
        self.item_guid_generator
    }

    pub(crate) fn publication_like_cpp(&self) -> PacketPublicationAccessLikeCpp<'_> {
        self.hub.shared().core.packet_publication_access_like_cpp()
    }

    /// CMSG_QUERY_TIME — client requests current server time.
    pub async fn handle_query_time(&mut self) {
        use std::time::{SystemTime, UNIX_EPOCH};

        let current_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0);

        self.publication_like_cpp()
            .send_packet(&QueryTimeResponse { current_time });
    }

    /// CMSG_QUERY_NEXT_MAIL_TIME — client asks for the next unread delivery.
    pub async fn handle_query_next_mail_time(&mut self) {
        const MAIL_CHECK_MASK_READ_LIKE_CPP: u8 = 0x01;
        const MAIL_NORMAL_LIKE_CPP: u8 = 0;

        let Some(rows) = self.hub.shared().owned_player_mails_like_cpp() else {
            self.publication_like_cpp()
                .send_packet_realm(&MailQueryNextTimeResult::no_mail());
            return;
        };
        let now = GameTime::now().as_secs() as i64;

        let mut packet = MailQueryNextTimeResult::no_mail();
        let mut sent_senders = std::collections::BTreeSet::new();

        for row in rows {
            if (row.checked_flags as u8 & MAIL_CHECK_MASK_READ_LIKE_CPP) == 0
                && now >= row.deliver_time as i64
                && sent_senders.insert(row.sender)
            {
                let sender_guid = if row.message_type == MAIL_NORMAL_LIKE_CPP {
                    ObjectGuid::create_player(self.hub.shared().core.realm_id(), row.sender as i64)
                } else {
                    ObjectGuid::EMPTY
                };

                packet.next_mail_time = 0.0;
                packet.next.push(MailNextTimeEntry {
                    sender_guid,
                    time_left: (row.deliver_time as i64 - now) as f32,
                    alt_sender_id: if row.message_type == MAIL_NORMAL_LIKE_CPP {
                        0
                    } else {
                        row.sender as i32
                    },
                    alt_sender_type: row.message_type as i8,
                    stationery_id: row.stationery_id,
                });

                if sent_senders.len() > 2 {
                    break;
                }
            }
        }

        self.publication_like_cpp().send_packet_realm(&packet);
    }

    /// CMSG_STAND_STATE_CHANGE — builds the typed live intent after the C++
    /// validation; the session-owned represented->live bridge that applies it
    /// stays with the World host.
    pub async fn handle_stand_state_change(
        &mut self,
        mut pkt: WorldPacket,
    ) -> Option<RepresentedLiveIntentLikeCpp> {
        let packet = match StandStateChange::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "StandStateChange parse failed: {error}"
                );
                return None;
            }
        };

        let stand_state = match packet.stand_state {
            state if state == UnitStandStateType::Stand as u32 => UnitStandStateType::Stand,
            state if state == UnitStandStateType::Sit as u32 => UnitStandStateType::Sit,
            state if state == UnitStandStateType::Sleep as u32 => UnitStandStateType::Sleep,
            state if state == UnitStandStateType::Kneel as u32 => UnitStandStateType::Kneel,
            _ => return None,
        };

        Some(RepresentedLiveIntentLikeCpp::StandStateChanged(
            RepresentedStandStateChangedLikeCpp { state: stand_state },
        ))
    }

    /// CMSG_FAR_SIGHT — switch the represented seer; the forced visibility
    /// update itself stays with the World session's spawn catalogs and map
    /// providers and runs through the host seam.
    pub async fn handle_far_sight(&mut self, mut pkt: WorldPacket) {
        let far_sight = match FarSight::read(&mut pkt) {
            Ok(far_sight) => far_sight,
            Err(err) => {
                tracing::warn!("Failed to read FarSight: {err}");
                return;
            }
        };

        self.apply_far_sight_like_cpp(far_sight.enable);
    }

    /// C++ `WorldSession::HandleFarSightOpcode`: does not create or remove the
    /// viewpoint; it only switches the represented seer.
    fn apply_far_sight_like_cpp(&mut self, enable: bool) {
        if !enable {
            #[cfg(any(test, feature = "test-fixtures"))]
            if let Some(player_guid) = self.hub.shared().core.player_guid() {
                self.visibility
                    .set_represented_seer_guid_fixture_like_cpp(Some(player_guid));
            }
            return;
        }

        let Some(target) = self
            .visibility
            .current_canonical_farsight_object_like_cpp(self.hub.shared())
        else {
            tracing::debug!("CMSG_FAR_SIGHT enable requested with no current viewpoint");
            return;
        };
        if self
            .instances
            .canonical_map_has_seer_like_object_like_cpp(self.hub.shared(), target)
        {
            #[cfg(any(test, feature = "test-fixtures"))]
            {
                self.visibility
                    .set_represented_seer_guid_fixture_like_cpp(Some(target));
            }
        } else {
            tracing::debug!("CMSG_FAR_SIGHT enable target {:?} is not resoluble", target);
        }
    }

    /// CMSG_GET_ITEM_PURCHASE_DATA — refund window data for one owned item.
    pub async fn handle_get_item_purchase_data(&mut self, mut pkt: WorldPacket) {
        let request = match GetItemPurchaseData::read(&mut pkt) {
            Ok(request) => request,
            Err(e) => {
                tracing::warn!("GetItemPurchaseData parse failed: {e}");
                return;
            }
        };
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let current_total_played_time = self.lifecycle.total_played_time_like_cpp().saturating_add(
            self.lifecycle
                .login_time_like_cpp()
                .map(|login_time| login_time.elapsed().as_secs() as u32)
                .unwrap_or(0),
        );

        let Some(packet) = (|| {
            let item = self
                .inventory
                .resolved_inventory_item_objects_like_cpp(self.hub.shared())
                .and_then(|items| items.get(&request.item_guid).cloned())?;
            if !item.is_refundable() || item.refund_recipient() != player_guid {
                return None;
            }

            let played_time = item.played_time(i64::from(current_total_played_time));
            if played_time > 2 * 60 * 60 {
                return None;
            }

            let extended_cost = self
                .hub
                .catalogs
                .item_extended_cost_store()
                .and_then(|store| store.get(item.paid_extended_cost()))?;
            let contents =
                item_purchase_contents_from_extended_cost(extended_cost, item.paid_money());
            Some(SetItemPurchaseData {
                item_guid: request.item_guid,
                contents,
                flags: 0,
                purchase_time: current_total_played_time.saturating_sub(played_time),
            })
        })() else {
            tracing::debug!(
                "GetItemPurchaseData ignored for non-refundable or unknown item {:?}",
                request.item_guid
            );
            return;
        };

        self.publication_like_cpp().send_packet(&packet);
    }

    /// C++ `Player::HasTitle` + `Player::SetChosenTitle` and the values update.
    pub async fn handle_set_title(&mut self, mut pkt: WorldPacket) {
        let mut packet = match SetTitle::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "SetTitle parse failed: {error}"
                );
                return;
            }
        };

        if packet.title_id > 0 {
            if !self.represented_has_title_like_cpp(packet.title_id as u32) {
                return;
            }
        } else {
            packet.title_id = 0;
        }

        self.represented_set_chosen_title_like_cpp(packet.title_id);
        if let Some(update) = self
            .hub
            .core
            .set_canonical_chosen_title_like_cpp(packet.title_id)
        {
            if let Some(player_guid) = self.hub.shared().core.player_guid() {
                if let Some(packet) = player_values_update_to_update_object(
                    player_guid,
                    self.hub.shared().core.player_map_id_like_cpp(),
                    &update,
                ) {
                    self.publication_like_cpp().send_packet(&packet);
                }
            }
        }
    }

    /// C++ `Player::HasTitle`; the represented fixture fallback stays available.
    fn represented_has_title_like_cpp(&self, title_id: u32) -> bool {
        let canonical = self
            .hub
            .core
            .with_owned_player_like_cpp(|player| player.has_title_like_cpp(title_id));
        #[cfg(any(test, feature = "test-fixtures"))]
        if canonical.is_none() && self.hub.shared().core.player_handle_like_cpp.is_none() {
            return self
                .quest_state
                .fixture_has_represented_known_title_like_cpp(title_id);
        }
        canonical.unwrap_or(false)
    }

    /// C++ `Player::SetChosenTitle`; the represented fixture fallback stays available.
    fn represented_set_chosen_title_like_cpp(&mut self, title_id: i32) {
        #[cfg_attr(not(any(test, feature = "test-fixtures")), allow(unused_variables))]
        let canonical = self
            .hub
            .core
            .with_owned_player_mut_like_cpp(|player| player.set_chosen_title_like_cpp(title_id))
            .is_some();
        #[cfg(any(test, feature = "test-fixtures"))]
        if !canonical && self.hub.shared().core.player_handle_like_cpp.is_none() {
            self.quest_state
                .fixture_set_represented_chosen_title_like_cpp(title_id);
        }
    }

    /// CMSG_SET_ACTION_BUTTON — client binds or clears one action button.
    pub async fn handle_set_action_button(&mut self, mut pkt: WorldPacket) {
        let packet = match SetActionButton::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "SetActionButton parse failed: {error}"
                );
                return;
            }
        };

        self.hub
            .represented_set_action_button_like_cpp(packet.index, packet.action);
    }

    /// CMSG_SET_SELECTION — client clicked/targeted an object.
    pub async fn handle_set_selection(&mut self, mut pkt: WorldPacket) {
        let target_guid = pkt.read_packed_guid().unwrap_or(ObjectGuid::EMPTY);
        self.hub.set_selection_guid_like_cpp(Some(target_guid));
        info!(
            "SetSelection: account {} → {:?}",
            self.hub.shared().core.account_id,
            target_guid
        );
    }
}

/// Builds a player query handler context from a host's hub.
pub trait PlayerHandlerHostLikeCpp<C>: wow_world_spell::TalentHostLikeCpp {
    fn player_handler_cx_like_cpp<'a>(&'a mut self, catalogs: &'a C) -> PlayerHandlerCxLikeCpp<'a>;

    /// Runs the forced visibility refresh after a far-sight switch; the World
    /// session still owns the spawn catalogs and the map providers.
    fn force_update_visibility_after_far_sight_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a C,
    ) -> HandlerFuture<'a, ()>;

    /// Applies one typed represented->live intent through the session-owned
    /// bridge.
    fn apply_represented_live_intent_like_cpp(
        &mut self,
        intent: RepresentedLiveIntentLikeCpp,
    ) -> RepresentedLiveIntentApplyOutcomeLikeCpp;
}

fn handle_query_time_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    _pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_query_time()
            .await;
    })
}

fn handle_query_next_mail_time_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    _pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_query_next_mail_time()
            .await;
    })
}

fn handle_set_selection_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_set_selection(pkt)
            .await;
    })
}

fn handle_stand_state_change_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        if let Some(intent) = session
            .player_handler_cx_like_cpp(catalogs)
            .handle_stand_state_change(pkt)
            .await
        {
            let _ = session.apply_represented_live_intent_like_cpp(intent);
        }
    })
}

fn handle_far_sight_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_far_sight(pkt)
            .await;
        session
            .force_update_visibility_after_far_sight_like_cpp(catalogs)
            .await;
    })
}

fn handle_get_item_purchase_data_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_get_item_purchase_data(pkt)
            .await;
    })
}

fn handle_set_title_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_set_title(pkt)
            .await;
    })
}

fn handle_set_action_button_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_set_action_button(pkt)
            .await;
    })
}

fn handle_send_mail_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_send_mail(pkt)
            .await;
    })
}

fn handle_get_mail_list_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_get_mail_list(pkt)
            .await;
    })
}

fn handle_mail_mark_as_read_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_mail_mark_as_read(pkt)
            .await;
    })
}

fn handle_mail_delete_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_mail_delete(pkt)
            .await;
    })
}

fn handle_mail_return_to_sender_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_mail_return_to_sender(pkt)
            .await;
    })
}

fn handle_mail_take_item_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_mail_take_item(pkt)
            .await;
    })
}

fn handle_mail_take_money_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_mail_take_money(pkt)
            .await;
    })
}

fn handle_mail_create_text_item_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .player_handler_cx_like_cpp(catalogs)
            .handle_mail_create_text_item(pkt)
            .await;
    })
}

fn handle_unlearn_skill_thunk<'a, S, C>(
    session: &'a mut S,
    _catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        crate::skill_talent_ops::handle_unlearn_skill_host_like_cpp(session, pkt).await;
    })
}

fn handle_remove_glyph_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let glyph_properties = session
            .player_handler_cx_like_cpp(catalogs)
            .glyph_properties_arc_like_cpp();
        crate::skill_talent_ops::handle_remove_glyph_host_like_cpp(
            session,
            glyph_properties.as_deref(),
            pkt,
        )
        .await;
    })
}

fn handle_learn_preview_talents_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let talent_tabs = session
            .player_handler_cx_like_cpp(catalogs)
            .talent_tabs_arc_like_cpp();
        crate::skill_talent_ops::handle_learn_preview_talents_host_like_cpp(
            session,
            talent_tabs.as_deref(),
            pkt,
        )
        .await;
    })
}

/// Registers the player handlers on the packet registry.
pub fn register_player_handlers_like_cpp<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: PlayerHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::QueryTime,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_query_time",
        handler: handle_query_time_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::QueryNextMailTime,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_query_next_mail_time",
        handler: handle_query_next_mail_time_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SendMail,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_send_mail",
        handler: handle_send_mail_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MailGetList,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_get_mail_list",
        handler: handle_get_mail_list_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MailMarkAsRead,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_mail_mark_as_read",
        handler: handle_mail_mark_as_read_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MailDelete,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_mail_delete",
        handler: handle_mail_delete_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MailReturnToSender,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_mail_return_to_sender",
        handler: handle_mail_return_to_sender_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MailTakeItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_mail_take_item",
        handler: handle_mail_take_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MailTakeMoney,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_mail_take_money",
        handler: handle_mail_take_money_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MailCreateTextItem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_mail_create_text_item",
        handler: handle_mail_create_text_item_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SetSelection,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_set_selection",
        handler: handle_set_selection_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SetActionButton,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_set_action_button",
        handler: handle_set_action_button_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SetTitle,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_set_title",
        handler: handle_set_title_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GetItemPurchaseData,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_get_item_purchase_data",
        handler: handle_get_item_purchase_data_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::FarSight,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_far_sight",
        handler: handle_far_sight_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::StandStateChange,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_stand_state_change",
        handler: handle_stand_state_change_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::UnlearnSkill,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_unlearn_skill",
        handler: handle_unlearn_skill_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::RemoveGlyph,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_remove_glyph",
        handler: handle_remove_glyph_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::LearnPreviewTalents,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_learn_preview_talents",
        handler: handle_learn_preview_talents_thunk::<S, C>,
    })?;
    Ok(())
}
