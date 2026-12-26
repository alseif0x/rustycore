// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Combat packet handlers that only need the canonical combat state.
//!
//! C++ source of truth: `src/server/game/Handlers/CombatHandler.cpp` for
//! `WorldSession::HandleAttackSwingOpcode`, `WorldSession::HandleAttackStopOpcode`
//! and `WorldSession::HandleSetSheathedOpcode`. The family now owns all three
//! registrations (#1263 F5 `#1263 F5 remaining families`): attack-stop and
//! set-sheathed run on the borrowed hub context, while the attack-swing body
//! stays in the World shell — its admission seam
//! `start_player_attack_like_cpp` is shell-owned — and the host lends that
//! operation.

use tracing::debug;
use wow_constants::ClientOpcodes;
use wow_handler::{
    DuplicateHandlerRegistrationLikeCpp, HandlerFuture, PacketHandlerEntry, PacketProcessing,
    RegistryBuilder, SessionStatus,
};
use wow_packet::packets::combat::{SAttackStop, SetSheathed};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::HubMut;

/// Borrowed inputs of one combat handler invocation.
pub struct CombatHandlerCxLikeCpp<'a> {
    pub(crate) hub: HubMut<'a>,
}

impl<'a> CombatHandlerCxLikeCpp<'a> {
    pub fn new(hub: HubMut<'a>) -> Self {
        Self { hub }
    }

    /// CMSG_ATTACK_STOP — client stops attacking.
    pub async fn handle_attack_stop(&mut self, _pkt: WorldPacket) {
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };

        debug!(
            account = self.hub.shared().core.account_id,
            "CMSG_ATTACK_STOP"
        );

        if let Some(target) = self.hub.stop_player_attack_like_cpp() {
            crate::melee_publication::publish_attack_state(
                self.hub.shared(),
                player_guid,
                &SAttackStop {
                    attacker: player_guid,
                    victim: target,
                    now_dead: false,
                },
            );
        }
    }

    /// CMSG_SET_SHEATHED — client changes weapon sheathe state.
    ///
    /// We just ack silently; the client manages the visual state.
    pub fn handle_set_sheathed(&mut self, mut pkt: WorldPacket) {
        if let Ok(sheathed) = SetSheathed::read(&mut pkt) {
            debug!(
                account = self.hub.shared().core.account_id,
                state = sheathed.current_sheath_state,
                "SetSheathed"
            );
        }
    }
}

/// Builds a combat handler context from a host's hub.
pub trait CombatHandlerHostLikeCpp<C>:
    crate::PlayerTeleportHostLikeCpp + crate::PlayerMovementHostLikeCpp
{
    fn combat_handler_cx_like_cpp<'a>(&'a mut self, catalogs: &'a C) -> CombatHandlerCxLikeCpp<'a>;

    /// C++ `CombatHandler.cpp` `WorldSession::HandleAttackSwingOpcode`.
    ///
    /// The legacy registration closure did not read the catalog view, so this
    /// entry point does not carry it. The body and its shell-owned admission
    /// seam (`start_player_attack_like_cpp`) stay in the World session.
    fn handle_attack_swing<'a>(&'a mut self, pkt: WorldPacket) -> HandlerFuture<'a, ()>;
}

fn handle_attack_stop_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: CombatHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_attack_stop(pkt)
            .await;
    })
}

fn handle_set_sheathed_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: CombatHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_set_sheathed(pkt);
    })
}

fn handle_attack_swing_thunk<'a, S, C>(
    session: &'a mut S,
    _catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: CombatHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move { session.handle_attack_swing(pkt).await })
}

fn handle_pet_action_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_pet_action(pkt)
            .await;
    })
}

fn handle_pet_stop_attack_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_pet_stop_attack(pkt)
            .await;
    })
}

fn handle_pet_set_action_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_pet_set_action(pkt)
            .await;
    })
}

fn handle_pet_abandon_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_pet_abandon(pkt)
            .await;
    })
}

fn handle_pet_spell_autocast_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_pet_spell_autocast(pkt)
            .await;
    })
}

fn handle_pet_rename_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_pet_rename(pkt)
            .await;
    })
}

fn handle_pet_cast_spell_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_pet_cast_spell(pkt)
            .await;
    })
}

fn handle_request_pet_info_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_request_pet_info(pkt)
            .await;
    })
}

fn handle_keybound_override_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_keybound_override(pkt)
            .await;
    })
}

fn handle_summon_response_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    _catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        crate::world_combat_ops::handle_summon_response_host_like_cpp(session, pkt).await;
    })
}

fn handle_get_mirror_image_data_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_get_mirror_image_data(pkt)
            .await;
    })
}

fn handle_missile_trajectory_collision_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_missile_trajectory_collision(pkt)
            .await;
    })
}

fn handle_update_missile_trajectory_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    _catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        crate::world_combat_ops::handle_update_missile_trajectory_host_like_cpp(session, pkt).await;
    })
}

fn handle_stable_pet_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_stable_pet(pkt)
            .await;
    })
}

fn handle_unstable_pet_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_unstable_pet(pkt)
            .await;
    })
}

fn handle_stable_swap_pet_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_stable_swap_pet(pkt)
            .await;
    })
}

fn handle_pet_learn_talent_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_pet_learn_talent(pkt)
            .await;
    })
}

fn handle_learn_preview_talents_pet_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_learn_preview_talents_pet(pkt)
            .await;
    })
}

fn handle_warden3_data_thunk<'a, S: CombatHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .combat_handler_cx_like_cpp(catalogs)
            .handle_warden3_data(pkt)
            .await;
    })
}

/// Registers the combat and pet-control handlers on the packet registry.
pub fn register_combat_handlers_like_cpp<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: CombatHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::AttackStop,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_attack_stop",
        handler: handle_attack_stop_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SetSheathed,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_set_sheathed",
        handler: handle_set_sheathed_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::AttackSwing,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_attack_swing",
        handler: handle_attack_swing_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetCastSpell,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_pet_cast_spell",
        handler: handle_pet_cast_spell_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetSetAction,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_pet_set_action",
        handler: handle_pet_set_action_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetAction,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_pet_action",
        handler: handle_pet_action_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetStopAttack,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_pet_stop_attack",
        handler: handle_pet_stop_attack_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetAbandon,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_pet_abandon",
        handler: handle_pet_abandon_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetSpellAutocast,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_pet_spell_autocast",
        handler: handle_pet_spell_autocast_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::RequestPetInfo,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_request_pet_info",
        handler: handle_request_pet_info_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetRename,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_pet_rename",
        handler: handle_pet_rename_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::KeyboundOverride,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadSafe,
        handler_name: "handle_keybound_override",
        handler: handle_keybound_override_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SummonResponse,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_summon_response",
        handler: handle_summon_response_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GetMirrorImageData,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_get_mirror_image_data",
        handler: handle_get_mirror_image_data_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::MissileTrajectoryCollision,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_missile_trajectory_collision",
        handler: handle_missile_trajectory_collision_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::UpdateMissileTrajectory,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_update_missile_trajectory",
        handler: handle_update_missile_trajectory_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::StablePet,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_stable_pet",
        handler: handle_stable_pet_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::UnstablePet,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_unstable_pet",
        handler: handle_unstable_pet_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::StableSwapPet,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_stable_swap_pet",
        handler: handle_stable_swap_pet_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetLearnTalent,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_pet_learn_talent",
        handler: handle_pet_learn_talent_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::LearnPreviewTalentsPet,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_learn_preview_talents_pet",
        handler: handle_learn_preview_talents_pet_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::Warden3Data,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_warden3_data",
        handler: handle_warden3_data_thunk::<S, C>,
    })?;
    Ok(())
}
