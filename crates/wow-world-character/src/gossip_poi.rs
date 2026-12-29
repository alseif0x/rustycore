// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Gossip Point of Interest delivery, multi-level `ActionMenuID` sub-menu traversal,
//! `BoxMoney` affordability gating, and extended `GossipOptionNpc` actions (`P2.222`).
//!
//! C++ 3.4.3 anchors:
//! - `PlayerMenu::SendPointOfInterest` (`Entities/Creature/GossipDef.cpp:315-340`)
//! - `Player::OnGossipSelect` (`Entities/Player/Player.cpp:13690-13845`)
//! - `WorldPackets::NPC::GossipPOI::Write` (`Server/Packets/NPCPackets.cpp:219-232`)

use std::time::{SystemTime, UNIX_EPOCH};

use tracing::{debug, info, warn};
use wow_constants::BuyResult;
use wow_core::ObjectGuid;
use wow_packet::packets::gossip::{GossipComplete, GossipPoi};
use wow_packet::packets::guild::ServerPetitionShowList;
use wow_packet::packets::misc::NpcInteractionOpenResult;
use wow_packet::packets::talent::{
    RespecWipeConfirm, SPEC_RESET_PET_TALENTS_LIKE_CPP, SPEC_RESET_TALENTS_LIKE_CPP,
};
use wow_world_core::entity_update_bridge::player_values_update_to_update_object;
use wow_world_core::session::PLAYER_FLAGS_NO_XP_GAIN_LIKE_CPP;

use crate::CharacterLoginHostLikeCpp;

/// C++ `SPELL_EXPERIENCE_ELIMINATED` (`Player.cpp:144`).
pub const SPELL_EXPERIENCE_ELIMINATED_LIKE_CPP: i32 = 206_662;

/// C++ `CONFIG_CHARTER_COST_GUILD` default (`World.cpp:1022`): 10 silver.
pub const DEFAULT_GUILD_CHARTER_COST_COPPER_LIKE_CPP: u32 = 1_000;

/// C++ `PlayerInteractionType::GuildBanker` (`DBCEnums.h:1738`).
pub const PLAYER_INTERACTION_TYPE_GUILD_BANKER_LIKE_CPP: i32 = 10;

/// C++ `PlayerInteractionType::MailInfo` (`DBCEnums.h:1745`).
pub const PLAYER_INTERACTION_TYPE_MAIL_INFO_LIKE_CPP: i32 = 17;

/// C++ `PlayerInteractionType::SpiritHealer` (`DBCEnums.h:1746`).
pub const PLAYER_INTERACTION_TYPE_SPIRIT_HEALER_LIKE_CPP: i32 = 18;

/// C++ `PlayerMenu::SendPointOfInterest(uint32 id)` (`GossipDef.cpp:315-340`).
///
/// Looks up `points_of_interest` and `points_of_interest_locale` from the startup
/// catalog and emits `SMSG_GOSSIP_POI` (`0x2798`) on `CONNECTION_TYPE_REALM`.
pub fn send_gossip_point_of_interest_like_cpp<H: CharacterLoginHostLikeCpp>(
    host: &mut H,
    poi_id: u32,
) -> bool {
    let Some(catalog) = wow_data::global_poi_catalog_like_cpp() else {
        debug!(
            account = host.core().account_id,
            poi_id, "SendPointOfInterest skipped: global POI catalog not initialized"
        );
        return false;
    };
    let locale = host.core().locale.clone();
    let Some((poi, name)) = catalog.resolve_localized_poi_like_cpp(poi_id, &locale) else {
        warn!(
            account = host.core().account_id,
            poi_id, "Request to send non-existing PointOfInterest, ignored."
        );
        return false;
    };

    host.core().send_packet_realm(&GossipPoi {
        id: poi.id as i32,
        flags: poi.flags,
        pos_x: poi.position.x,
        pos_y: poi.position.y,
        pos_z: poi.position.z,
        icon: poi.icon as i32,
        importance: poi.importance as i32,
        wmo_group_id: poi.wmo_group_id,
        name,
    });
    true
}

/// C++ `Player::OnGossipSelect` `BoxMoney` affordability gate (`Player.cpp:13690-13696`).
///
/// Returns `true` if `box_money == 0` or the player has enough copper; otherwise sends
/// `SMSG_BUY_FAILED(BUY_ERR_NOT_ENOUGHT_MONEY)` + `SMSG_GOSSIP_COMPLETE`, clears the
/// active gossip menu, and returns `false`.
pub(crate) fn check_gossip_box_money_affordability_like_cpp<H: CharacterLoginHostLikeCpp>(
    host: &mut H,
    box_money: u32,
) -> bool {
    if box_money == 0 {
        return true;
    }
    let money = host
        .core()
        .with_owned_player_like_cpp(|player| player.money())
        .unwrap_or(0);
    if money >= u64::from(box_money) {
        return true;
    }

    host.core()
        .send_buy_error(BuyResult::NotEnoughtMoney, None, 0);
    crate::clear_player_gossip_options_like_cpp(host);
    host.send_packet(&GossipComplete {
        suppress_sound: false,
    });
    false
}

/// C++ `Player::OnGossipSelect` `item->ActionMenuID` sub-menu traversal
/// (`Player.cpp:13701-13705`): `PrepareGossipMenu(source, item->ActionMenuID); SendPreparedGossip(source);`.
pub(crate) async fn traverse_gossip_action_menu_like_cpp<H: CharacterLoginHostLikeCpp>(
    host: &mut H,
    npc_guid: ObjectGuid,
    entry: u32,
    npc_flags: u32,
    action_menu_id: u32,
) -> bool {
    let Some(catalog) = host.lifecycle().gossip_catalog_persistence_port_like_cpp() else {
        return false;
    };
    let Some(msg) = crate::gossip_smart_ai::build_gossip_menu_for_menu_id_like_cpp(
        host,
        &catalog,
        entry,
        npc_flags,
        npc_guid,
        action_menu_id,
        None,
        true,
    )
    .await
    else {
        return false;
    };
    host.send_packet(&msg);
    true
}

fn current_unix_secs_like_cpp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn update_player_no_xp_gain_flag_like_cpp<H: CharacterLoginHostLikeCpp>(
    host: &mut H,
    disable_xp_gain: bool,
) {
    let map_id = host.core().player_map_id_like_cpp();
    let update = host.core().with_owned_player_mut_like_cpp(|player| {
        if disable_xp_gain {
            player.set_player_flag(PLAYER_FLAGS_NO_XP_GAIN_LIKE_CPP);
        } else {
            player.remove_player_flag(PLAYER_FLAGS_NO_XP_GAIN_LIKE_CPP);
        }
        let values = player.values_update(true);
        player.clear_data_changes();
        (player.unit().world().guid(), values)
    });
    if let Some((player_guid, values)) = update
        && let Some(pkt) = player_values_update_to_update_object(player_guid, map_id, &values)
    {
        host.send_packet(&pkt);
    }
}

/// Extended `GossipOptionNpc` actions from C++ `Player::OnGossipSelect`
/// (`Player.cpp:13731-13865`):
/// - `4`  (`SpiritHealer`): `SMSG_NPC_INTERACTION_OPEN_RESULT(SpiritHealer = 18)` (dead/ghost only)
/// - `7`  (`PetitionVendor`): close gossip + `SMSG_PETITION_SHOW_LIST` (realm)
/// - `11` (`TalentMaster`): close gossip + `SMSG_RESPEC_WIPE_CONFIRM` (`SPEC_RESET_TALENTS`)
/// - `13` (`PetSpecializationMaster`): close gossip + `SMSG_RESPEC_WIPE_CONFIRM` (`SPEC_RESET_PET_TALENTS`)
/// - `14` (`GuildBanker`): `SMSG_NPC_INTERACTION_OPEN_RESULT(GuildBanker = 10)`
/// - `16` (`DisableXPGain`): close gossip + set `PLAYER_FLAGS_NO_XP_GAIN` + VALUES update
/// - `17` (`EnableXPGain`): close gossip + clear `PLAYER_FLAGS_NO_XP_GAIN` + VALUES update
/// - `18` (`Mailbox`): `SMSG_NPC_INTERACTION_OPEN_RESULT(MailInfo = 17)`
pub(crate) fn handle_extended_gossip_option_npc_like_cpp<H: CharacterLoginHostLikeCpp>(
    host: &mut H,
    npc_guid: ObjectGuid,
    option_npc: u8,
) -> bool {
    match option_npc {
        4 => {
            // SpiritHealer (`Player.cpp:13731-13734, 13836-13865` -> `PlayerInteractionType::SpiritHealer = 18`).
            // Guard matches `Player::PrepareGossipMenu` (`Player.cpp:13545-13548`): only dead/ghost players
            // open the Spirit Healer confirmation dialog (`CMSG_SPIRIT_HEALER_ACTIVATE` follows).
            let is_dead = host
                .core()
                .with_owned_player_like_cpp(|player| !player.unit().is_alive())
                .unwrap_or(false);
            if is_dead {
                host.send_packet(&NpcInteractionOpenResult::new(
                    npc_guid,
                    PLAYER_INTERACTION_TYPE_SPIRIT_HEALER_LIKE_CPP,
                ));
            }
            true
        }
        7 => {
            // PetitionVendor (`Player.cpp:13735-13738`).
            crate::clear_player_gossip_options_like_cpp(host);
            host.send_packet(&GossipComplete {
                suppress_sound: false,
            });
            host.core().send_packet_realm(&ServerPetitionShowList {
                unit: npc_guid,
                price: DEFAULT_GUILD_CHARTER_COST_COPPER_LIKE_CPP,
            });
            true
        }
        11 | 13 => {
            // TalentMaster (11) & PetSpecializationMaster (13) (`Player.cpp:13756-13767`).
            crate::clear_player_gossip_options_like_cpp(host);
            host.send_packet(&GossipComplete {
                suppress_sound: false,
            });
            let no_cost = wow_config::get_value_default("NoResetTalentsCost", false);
            let cost = if no_cost {
                0
            } else {
                host.hub_ref()
                    .represented_next_reset_talents_cost_like_cpp(current_unix_secs_like_cpp())
                    .unwrap_or(0)
            };
            let respec_type = if option_npc == 11 {
                SPEC_RESET_TALENTS_LIKE_CPP as i8
            } else {
                SPEC_RESET_PET_TALENTS_LIKE_CPP as i8
            };
            host.send_packet(&RespecWipeConfirm {
                respec_type,
                cost,
                respec_master: npc_guid,
            });
            true
        }
        14 => {
            // GuildBanker (`Player.cpp:13768-13773` / `PlayerInteractionType::GuildBanker`).
            host.send_packet(&NpcInteractionOpenResult::new(
                npc_guid,
                PLAYER_INTERACTION_TYPE_GUILD_BANKER_LIKE_CPP,
            ));
            true
        }
        16 => {
            // DisableXPGain (`Player.cpp:13778-13782`).
            crate::clear_player_gossip_options_like_cpp(host);
            host.send_packet(&GossipComplete {
                suppress_sound: false,
            });
            update_player_no_xp_gain_flag_like_cpp(host, true);
            info!(
                account = host.core().account_id,
                spell_id = SPELL_EXPERIENCE_ELIMINATED_LIKE_CPP,
                "GossipSelectOption: DisableXPGain applied PLAYER_FLAGS_NO_XP_GAIN"
            );
            true
        }
        17 => {
            // EnableXPGain (`Player.cpp:13783-13787`).
            crate::clear_player_gossip_options_like_cpp(host);
            host.send_packet(&GossipComplete {
                suppress_sound: false,
            });
            update_player_no_xp_gain_flag_like_cpp(host, false);
            info!(
                account = host.core().account_id,
                spell_id = SPELL_EXPERIENCE_ELIMINATED_LIKE_CPP,
                "GossipSelectOption: EnableXPGain cleared PLAYER_FLAGS_NO_XP_GAIN"
            );
            true
        }
        18 => {
            // Mailbox (`Player.cpp:13841` -> `PlayerInteractionType::MailInfo = 17`).
            host.send_packet(&NpcInteractionOpenResult::new(
                npc_guid,
                PLAYER_INTERACTION_TYPE_MAIL_INFO_LIKE_CPP,
            ));
            true
        }
        _ => false,
    }
}
