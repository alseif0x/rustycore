// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shared DB-backed gossip menu construction by explicit `menu_id` and
//! `SMART_ACTION_SEND_GOSSIP_MENU` / `SMART_ACTION_CLOSE_GOSSIP` session
//! handling (`SmartScript.cpp:1516-1522, 1926-1957`).

use std::sync::Arc;

use tracing::{debug, info};
use wow_constants::ConditionSourceType;
use wow_constants::unit::NPCFlags1;
use wow_core::ObjectGuid;
use wow_entities::PlayerGossipOptionLikeCpp as GossipOptionInfo;
use wow_packet::packets::gossip::{ClientGossipOption, GossipComplete, GossipMessage};
use wow_persistence::{
    GossipBroadcastTextLocaleRequestLikeCpp, GossipCatalogPersistencePortLikeCpp,
    GossipCatalogReadOutcomeLikeCpp, GossipMenuCatalogRequestLikeCpp,
    GossipNpcTextCatalogRequestLikeCpp,
};
use wow_world_core::session::SmartGossipHookOutcomeLikeCpp;
use wow_world_interaction::GossipOptionAuxLikeCpp;

use crate::CharacterLoginHostLikeCpp;
use crate::gossip_session::{
    add_represented_trainer_gossip_option_if_missing_like_cpp, gossip_conditions_meet_like_cpp,
    gossip_menu_text_conditions_meet_like_cpp,
};

/// Build a `GossipMessage` for an explicit `menu_id`, optionally overriding
/// `npc_text_id` (used by `SMART_ACTION_SEND_GOSSIP_MENU` when `action_param2 != 0`).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn build_gossip_menu_for_menu_id_like_cpp<H: CharacterLoginHostLikeCpp>(
    host: &mut H,
    catalog: &Arc<dyn GossipCatalogPersistencePortLikeCpp>,
    entry: u32,
    npc_flags: u32,
    npc_guid: ObjectGuid,
    menu_id: u32,
    override_npc_text_id: Option<u32>,
    allow_empty: bool,
) -> Option<GossipMessage> {
    let condition_store = host.hub_ref().catalogs.condition_store().cloned();

    // Get TextID from gossip_menu (unless explicitly overridden by SmartAI),
    // then resolve BroadcastTextID from npc_text.
    let npc_text_id: u32 = if let Some(explicit_text_id) = override_npc_text_id {
        explicit_text_id
    } else {
        let text_ids = match tokio::time::timeout(
            std::time::Duration::from_secs(2),
            catalog.load_gossip_menu_text_ids_like_cpp(GossipMenuCatalogRequestLikeCpp { menu_id }),
        )
        .await
        {
            Ok(GossipCatalogReadOutcomeLikeCpp::Found(text_ids)) => text_ids,
            Ok(GossipCatalogReadOutcomeLikeCpp::Missing) => Vec::new(),
            _ => return None,
        };
        if text_ids.is_empty() {
            1
        } else {
            let mut selected = 1;
            for text_id in text_ids {
                let meets = condition_store.as_ref().is_none_or(|store| {
                    gossip_menu_text_conditions_meet_like_cpp(
                        host,
                        store.as_ref(),
                        menu_id,
                        text_id,
                        npc_guid,
                    )
                });
                if meets {
                    selected = text_id;
                }
            }
            selected
        }
    };

    let broadcast_text_id = match tokio::time::timeout(
        std::time::Duration::from_secs(2),
        catalog.load_npc_text_broadcast_id_like_cpp(GossipNpcTextCatalogRequestLikeCpp {
            npc_text_id,
        }),
    )
    .await
    {
        Ok(GossipCatalogReadOutcomeLikeCpp::Found(broadcast_text_id)) => Some(broadcast_text_id),
        _ => None,
    };
    info!(
        "Gossip menu_id={} npc_text_id={} broadcast_text_id={:?}",
        menu_id, npc_text_id, broadcast_text_id
    );

    let raw_options = match tokio::time::timeout(
        std::time::Duration::from_secs(2),
        catalog.load_gossip_menu_options_like_cpp(GossipMenuCatalogRequestLikeCpp { menu_id }),
    )
    .await
    {
        Ok(GossipCatalogReadOutcomeLikeCpp::Found(options)) => options,
        Ok(GossipCatalogReadOutcomeLikeCpp::Missing) => Vec::new(),
        _ => return None,
    };

    let locale = host.core().locale.clone();
    info!(
        "Gossip locale='{}' for {} options",
        locale,
        raw_options.len()
    );
    let mut gossip_options = Vec::new();
    let mut stored_options = Vec::new();
    let mut stored_aux = Vec::new();
    for opt in &raw_options {
        if let Some(store) = condition_store.as_ref()
            && !gossip_conditions_meet_like_cpp(
                host,
                store.as_ref(),
                ConditionSourceType::GossipMenuOption,
                menu_id,
                opt.option_id as i32,
                npc_guid,
            )
        {
            continue;
        }

        let mut text = opt.option_text.clone();

        if opt.option_broadcast_text_id != 0 && locale != "enUS" {
            if let Ok(GossipCatalogReadOutcomeLikeCpp::Found(localized)) = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                catalog.load_broadcast_text_locale_like_cpp(
                    GossipBroadcastTextLocaleRequestLikeCpp {
                        broadcast_text_id: opt.option_broadcast_text_id,
                        locale: locale.clone(),
                    },
                ),
            )
            .await
            {
                if !localized.is_empty() {
                    text = localized;
                }
            }
        }

        gossip_options.push(ClientGossipOption {
            gossip_option_id: opt.gossip_option_id,
            option_npc: opt.option_npc,
            option_flags: i8::from(opt.box_coded),
            option_cost: opt.box_money as i32,
            option_language: i32::try_from(opt.language).unwrap_or(i32::MAX),
            flags: opt.flags,
            order_index: opt.option_id as i32,
            status: 0,
            text,
            confirm: opt.box_text.clone(),
            spell_id: opt.spell_id,
            override_icon_id: opt.override_icon_id,
        });

        stored_options.push(GossipOptionInfo {
            gossip_option_id: opt.gossip_option_id,
            menu_id: opt.menu_id,
            order_index: opt.option_id,
            option_npc: opt.option_npc,
            action_menu_id: opt.action_menu_id,
        });
        if opt.action_poi_id != 0 || opt.box_money != 0 || opt.gossip_npc_option_id.is_some() {
            stored_aux.push((
                opt.gossip_option_id,
                GossipOptionAuxLikeCpp {
                    action_poi_id: opt.action_poi_id,
                    box_money: opt.box_money,
                    gossip_npc_option_id: opt.gossip_npc_option_id,
                },
            ));
        }

        if opt.action_poi_id != 0
            || opt.gossip_npc_option_id.is_some()
            || opt.box_broadcast_text_id != 0
        {
            debug!(
                account = host.core().account_id,
                menu_id = opt.menu_id,
                option_id = opt.option_id,
                action_poi_id = opt.action_poi_id,
                gossip_npc_option_id = ?opt.gossip_npc_option_id,
                box_broadcast_text_id = opt.box_broadcast_text_id,
                "Gossip option loaded C++ auxiliary fields for represented runtime"
            );
        }
    }

    add_represented_trainer_gossip_option_if_missing_like_cpp(
        &mut gossip_options,
        &mut stored_options,
        npc_flags,
    );

    let gossip_text = if npc_flags & NPCFlags1::QUEST_GIVER.bits() != 0 {
        host.represented_creature_gossip_text_like_cpp(entry)
    } else {
        Vec::new()
    };

    if !allow_empty && gossip_options.is_empty() && gossip_text.is_empty() {
        return None;
    }

    if !crate::replace_player_gossip_options_like_cpp(host, stored_options) {
        return None;
    }
    crate::gossip_options::replace_player_gossip_option_aux_like_cpp(host, stored_aux);
    {
        let (state, hub) = host.split_interaction();
        state.set_player_interaction_source_like_cpp(hub, npc_guid)
    };

    Some(GossipMessage {
        gossip_guid: npc_guid,
        gossip_id: menu_id as i32,
        friendship_faction_id: 0,
        text_id: None,
        broadcast_text_id,
        gossip_options,
        gossip_text,
    })
}

/// Apply the gossip-control outcome of a live SmartAI `OnGossipHello` /
/// `OnGossipSelect` dispatch. Returns `outcome.gossip_return` (`true` iff the
/// caller must skip the default menu / `Player::OnGossipSelect` path).
pub(crate) async fn apply_smart_gossip_hook_outcome_like_cpp<H: CharacterLoginHostLikeCpp>(
    host: &mut H,
    source_guid: ObjectGuid,
    entry: u32,
    npc_flags: u32,
    outcome: SmartGossipHookOutcomeLikeCpp,
) -> bool {
    if outcome.close_gossip {
        crate::clear_player_gossip_options_like_cpp(host);
        host.send_packet(&GossipComplete {
            suppress_sound: false,
        });
    }
    if outcome.gossip_return {
        if let Some((menu_id, npc_text_id)) = outcome.send_gossip_menu {
            let built = if menu_id != 0
                && let Some(catalog) = host
                    .lifecycle()
                    .gossip_catalog_persistence_port_like_cpp()
            {
                build_gossip_menu_for_menu_id_like_cpp(
                    host,
                    &catalog,
                    entry,
                    npc_flags,
                    source_guid,
                    menu_id,
                    (npc_text_id != 0).then_some(npc_text_id),
                    true,
                )
                .await
            } else {
                None
            };
            if let Some(msg) = built {
                host.send_packet(&msg);
            } else {
                crate::clear_player_gossip_options_like_cpp(host);
                {
                    let (state, hub) = host.split_interaction();
                    state.set_player_interaction_source_like_cpp(hub, source_guid)
                };
                let resolved_text_id = if npc_text_id != 0 {
                    npc_text_id as i32
                } else {
                    1
                };
                host.send_packet(&GossipMessage::empty(
                    source_guid,
                    menu_id as i32,
                    resolved_text_id,
                ));
            }
        }
        return true;
    }
    false
}
