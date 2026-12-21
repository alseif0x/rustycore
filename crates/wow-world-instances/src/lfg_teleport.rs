// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Full C++ 3.4.3 `LFGMgr::TeleportPlayer` (`LFGMgr.cpp:1357-1440`) worldport
//! transfer and `SetBattlegroundEntryPoint` / `TeleportToBGEntryPoint` return
//! execution (`L27` / `L15` / `#48`).

use std::future::Future;
use std::pin::Pin;

use tracing::warn;
use wow_data::{AreaTriggerStore, LfgDungeonStoreLikeCpp};
use wow_packet::packets::lfg::LfgTeleportDenied;
use wow_packet::packets::misc::DfTeleport;
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::SessionState;
use wow_world_core::session::mailbox::{
    ApplyGroupJoinLikeCppCommand, ApplyGroupRemovalLikeCppCommand,
};
use wow_world_entities::{
    PlayerTeleportHostLikeCpp, TELE_TO_NONE_LIKE_CPP, teleport_to_with_options_checked,
};

use crate::group_session::{
    GroupSessionHostLikeCpp, handle_apply_group_join_command_like_cpp,
    handle_apply_group_removal_command_like_cpp,
};

use crate::lfg_manager::{
    LFG_TELEPORTERROR_DEAD_LIKE_CPP, LFG_TELEPORTERROR_FALLING_LIKE_CPP,
    LFG_TELEPORTERROR_IMMUNE_TO_SUMMONS_LIKE_CPP, LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP,
    LFG_TELEPORTERROR_ON_TRANSPORT_LIKE_CPP,
};

/// Borrowed LFG dungeon and AreaTrigger entrance catalogs supplied by the
/// session handler catalog container (`CMSG_DF_TELEPORT` / `MakeNewGroup`).
pub trait LfgTeleportCatalogsLikeCpp {
    fn lfg_dungeons_like_cpp(&self) -> Option<&LfgDungeonStoreLikeCpp>;
    fn area_trigger_teleports_like_cpp(&self) -> Option<&AreaTriggerStore>;
}

/// Apply [`ApplyGroupJoinLikeCppCommand`] and, when requested by `LFGMgr::MakeNewGroup`,
/// immediately execute `LFGMgr::TeleportPlayer(player, false, false)` if logged in.
/// Returns a boxed trait-object future to keep `WorldSession::process_session_command`
/// future layout depth constant.
pub fn handle_apply_group_join_with_lfg_teleport_like_cpp<'a, H, C>(
    host: &'a mut H,
    command: ApplyGroupJoinLikeCppCommand,
    catalogs: &'a C,
) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>
where
    H: GroupSessionHostLikeCpp + PlayerTeleportHostLikeCpp + Send,
    C: LfgTeleportCatalogsLikeCpp + Sync,
{
    Box::pin(async move {
        let teleport_on_join = command.lfg_teleport_on_join;
        handle_apply_group_join_command_like_cpp(host, command);
        if teleport_on_join && host.core().state == SessionState::LoggedIn {
            let _ = execute_lfg_teleport_on_host_like_cpp(
                host,
                catalogs.lfg_dungeons_like_cpp(),
                catalogs.area_trigger_teleports_like_cpp(),
                false,
                false,
            )
            .await;
        }
    })
}

/// Teleport the local player back to `bg_entry_point` if they are currently on `dungeon_map_id`
/// (`LFGScripts.cpp:198-199`, `LFGMgr.cpp:1373-1381`). Shared by LFG vote-kick and voluntary leave.
pub(crate) async fn teleport_player_out_of_lfg_dungeon_like_cpp<H: PlayerTeleportHostLikeCpp>(
    host: &mut H,
    dungeon_map_id: u32,
) {
    if dungeon_map_id == u32::MAX || host.core().state != SessionState::LoggedIn {
        return;
    }
    let Some(player_guid) = host.player_guid() else {
        return;
    };
    let map_store = host.hub_ref().catalogs.maps.store.as_deref();
    if let Some(prep) = host
        .core()
        .player_group_owner_access_like_cpp()
        .prepare_lfg_teleport_like_cpp(
            player_guid,
            dungeon_map_id,
            &[],
            true,
            false,
            map_store,
        )
        && prep.gates.current_map_id == dungeon_map_id
        && let Some(ret) = prep.return_location
    {
        let ok = teleport_to_with_options_checked(
            host,
            ret.map_id,
            ret.position,
            TELE_TO_NONE_LIKE_CPP,
        )
        .await;
        if !ok {
            host.core()
                .player_group_owner_access_like_cpp()
                .clear_delayed_bg_restore_operations_like_cpp();
        } else if let Some(port) = host.core().directory.bg_data_persistence.clone() {
            let _ = port
                .delete_player_bg_data_like_cpp(player_guid.counter() as u64)
                .await;
        }
    }
}

/// Apply [`ApplyGroupRemovalLikeCppCommand`] and, when requested by
/// `GROUP_REMOVEMETHOD_KICK_LFG` (`LFGScripts.cpp:198-199`), teleport the kicked player
/// out of `dungeon_map_id` via `TeleportToBGEntryPoint` before detaching group state.
/// Returns a boxed trait-object future to keep `WorldSession::process_session_command`
/// future layout depth constant.
pub fn handle_apply_group_removal_with_lfg_teleport_like_cpp<'a, H>(
    host: &'a mut H,
    command: ApplyGroupRemovalLikeCppCommand,
) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>
where
    H: GroupSessionHostLikeCpp + PlayerTeleportHostLikeCpp + Send,
{
    Box::pin(async move {
        let teleport_out_map = command.lfg_teleport_out_dungeon_map_id;
        // C++ `LFGScripts.cpp:192-193`: on `GROUP_REMOVEMETHOD_KICK_LFG` clear
        // `LFG_SPELL_DUNGEON_COOLDOWN` (`71328`) on the kicked player's own session
        // without applying Deserter (`71041`), before detaching group and teleporting out.
        if teleport_out_map.is_some() && host.core().state == SessionState::LoggedIn {
            let _ = host
                .core()
                .player_group_owner_access_like_cpp()
                .clear_lfg_cooldown_aura_on_owned_player_like_cpp(
                    crate::lfg_rewards::LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP,
                );
        }
        // Apply group detachment, `SMSG_GROUP_UNINVITE`, and destroyed `SMSG_PARTY_UPDATE`
        // while `SessionState::LoggedIn` before starting the far worldport transfer (which
        // transitions `SessionState` away from `LoggedIn`). `prepare_lfg_teleport_like_cpp`
        // with `teleport_out = true` reads only `current_map_id` and `bg_entry_point`.
        handle_apply_group_removal_command_like_cpp(host, command);
        if let Some(dungeon_map_id) = teleport_out_map {
            teleport_player_out_of_lfg_dungeon_like_cpp(host, dungeon_map_id).await;
        }
    })
}

/// Handle `CMSG_DF_TELEPORT` (`0x3619`, `LFGHandler.cpp:100-105`) directly on
/// a full [`PlayerTeleportHostLikeCpp`].
pub async fn handle_df_teleport_on_host_like_cpp<H: PlayerTeleportHostLikeCpp>(
    host: &mut H,
    lfg_dungeons: Option<&LfgDungeonStoreLikeCpp>,
    area_triggers: Option<&AreaTriggerStore>,
    mut pkt: WorldPacket,
) {
    let req = match DfTeleport::read(&mut pkt) {
        Ok(req) => req,
        Err(error) => {
            warn!(
                account = host.core().account_id,
                "DfTeleport parse failed: {error}"
            );
            return;
        }
    };
    let _ = execute_lfg_teleport_on_host_like_cpp(
        host,
        lfg_dungeons,
        area_triggers,
        req.teleport_out,
        true,
    )
    .await;
}

/// Execute C++ `LFGMgr::TeleportPlayer(player, teleport_out, from_opcode)`
/// (`LFGMgr.cpp:1357-1440`):
/// 1. Resolve `dungeon` from the player's canonical LFG group (`GroupRegistry`).
///    Missing LFG group or dungeon emits `SMSG_LFG_TELEPORT_DENIED(NO_RETURN_LOCATION = 6)`.
/// 2. **Exit (`teleport_out == true`, `LFGMgr.cpp:1373-1381`):** if currently on
///    `dungeon.map`, teleports to the captured `PlayerGameplayState::bg_entry_point`
///    (falling back to `homebind`); otherwise returns silently without denial.
/// 3. **Entry (`teleport_out == false`, `LFGMgr.cpp:1383-1436`):** checks gates
///    in exact C++ order (`DEAD=1`, `FALLING=2`, `ON_TRANSPORT=3`,
///    `IMMUNE_TO_SUMMONS=8`, GM Freeze `9454` -> `6`, already on `dungeon.map` -> `6`).
///    When `!from_opcode`, prefers an online fellow LFG member already inside
///    `dungeon.map`; otherwise uses `dungeon.resolve_start_location_like_cpp(area_triggers)`.
///    Captures `SetBattlegroundEntryPoint` if `!IsDungeon()`, clears active taxi
///    flight (`FinishTaxiFlight`), drops all locks, and invokes
///    [`teleport_to_with_options_checked`], emitting `NO_RETURN_LOCATION (6)` if
///    `TeleportTo` fails.
///
/// Bounded notes: fatigue mirror timer (`EXHAUSTION = 4`) is not yet modeled on
/// `Player`; return-point mount/taxi delayed restore flags (`DELAYED_BG_MOUNT_RESTORE`,
/// `DELAYED_BG_TAXI_RESTORE`) are scheduled on exit and executed on worldport/near-teleport completion.
pub async fn execute_lfg_teleport_on_host_like_cpp<H: PlayerTeleportHostLikeCpp>(
    host: &mut H,
    lfg_dungeons: Option<&LfgDungeonStoreLikeCpp>,
    area_triggers: Option<&AreaTriggerStore>,
    teleport_out: bool,
    from_opcode: bool,
) -> bool {
    let Some(player_guid) = host.player_guid() else {
        return false;
    };
    let Some(snap) = host
        .core()
        .player_group_owner_access_like_cpp()
        .lfg_group_dungeon_entry_for_player_like_cpp(player_guid)
    else {
        host.core()
            .packet_publication_access_like_cpp()
            .send_packet_realm(&LfgTeleportDenied {
                reason: LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP,
            });
        return false;
    };
    let (dungeon_entry, members) = (snap.dungeon_entry, snap.members);
    let dungeon_id = dungeon_entry & 0x00FF_FFFF;
    let Some(dungeon) = lfg_dungeons.and_then(|s| s.get(dungeon_id)) else {
        host.core()
            .packet_publication_access_like_cpp()
            .send_packet_realm(&LfgTeleportDenied {
                reason: LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP,
            });
        return false;
    };

    let map_store = host.hub_ref().catalogs.maps.store.as_deref();
    let Some(prep) = host
        .core()
        .player_group_owner_access_like_cpp()
        .prepare_lfg_teleport_like_cpp(
            player_guid,
            dungeon.map,
            &members,
            teleport_out,
            from_opcode,
            map_store,
        )
    else {
        return false;
    };

    if teleport_out {
        // C++ `LFGMgr.cpp:1373-1381`: silent return if not currently on `dungeon->map`.
        if prep.gates.current_map_id == dungeon.map
            && let Some(ret) = prep.return_location
        {
            let ok = teleport_to_with_options_checked(
                host,
                ret.map_id,
                ret.position,
                TELE_TO_NONE_LIKE_CPP,
            )
            .await;
            if !ok {
                host.core()
                    .player_group_owner_access_like_cpp()
                    .clear_delayed_bg_restore_operations_like_cpp();
            } else if let Some(port) = host.core().directory.bg_data_persistence.clone() {
                let _ = port
                    .delete_player_bg_data_like_cpp(player_guid.counter() as u64)
                    .await;
            }
            return ok;
        }
        return false;
    }

    let deny_reason = if !prep.gates.is_alive {
        Some(LFG_TELEPORTERROR_DEAD_LIKE_CPP)
    } else if prep.gates.is_falling_or_jumping {
        Some(LFG_TELEPORTERROR_FALLING_LIKE_CPP)
    } else if prep.gates.in_vehicle {
        Some(LFG_TELEPORTERROR_ON_TRANSPORT_LIKE_CPP)
    } else if prep.gates.is_charmed {
        Some(LFG_TELEPORTERROR_IMMUNE_TO_SUMMONS_LIKE_CPP)
    } else if prep.gates.has_gm_freeze_aura || prep.gates.current_map_id == dungeon.map {
        Some(LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP)
    } else {
        None
    };
    if let Some(reason) = deny_reason {
        host.core()
            .packet_publication_access_like_cpp()
            .send_packet_realm(&LfgTeleportDenied { reason });
        return false;
    }

    let destination = if let Some(member_pos) = prep.member_pos_in_dungeon {
        Some((dungeon.map, member_pos))
    } else {
        dungeon.resolve_start_location_like_cpp(area_triggers)
    };
    let Some((dest_map, dest_pos)) = destination else {
        host.core()
            .packet_publication_access_like_cpp()
            .send_packet_realm(&LfgTeleportDenied {
                reason: LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP,
            });
        return false;
    };

    if !teleport_to_with_options_checked(host, dest_map, dest_pos, TELE_TO_NONE_LIKE_CPP).await {
        host.core()
            .packet_publication_access_like_cpp()
            .send_packet_realm(&LfgTeleportDenied {
                reason: LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP,
            });
        return false;
    }
    // Persist LFG dungeon return entry point in `character_battleground_data`
    // (`Player::SetBattlegroundEntryPoint` + `SaveToDB`, `Player.cpp:16979-17000, 22863-22904`)
    // strictly outside `MapManager` and `GLOBAL_LFG_MANAGER` locks.
    if let (Some(port), Some(ep)) = (
        host.core().directory.bg_data_persistence.clone(),
        prep.captured_entry_point,
    ) {
        let _ = port
            .save_player_bg_data_like_cpp(wow_persistence::CharacterBgDataPersistRowLikeCpp {
                guid_low: player_guid.counter() as u64,
                instance_id: 0,
                team: 0,
                join_x: ep.position.x,
                join_y: ep.position.y,
                join_z: ep.position.z,
                join_o: ep.position.orientation,
                join_map_id: ep.map_id.min(u32::from(u16::MAX)) as u16,
                taxi_start: ep.taxi_path[0],
                taxi_end: ep.taxi_path[1],
                mount_spell: ep.mount_spell,
                queue_id: 0,
            })
            .await;
    }
    true
}
