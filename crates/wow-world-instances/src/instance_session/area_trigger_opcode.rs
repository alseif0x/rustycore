// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! CMSG_AREA_TRIGGER — player entered an area trigger.
//! C++ ref: `WorldSession::HandleAreaTriggerOpcode` (`MiscHandler.cpp:478`).
//!
//! Moved verbatim from the World `handlers/travel/travel.rs` with its client
//! condition check (#1363 slice 4d). The `ScriptMgr::OnAreaTrigger` dispatcher
//! stays a World type (it receives the mutable World session): the catalogs
//! cross as the movement host's existing `AreaTriggerCatalogsLikeCpp`
//! associated type, and the one host method below invokes the dispatcher
//! exactly as the session did.

use tracing::{debug, info, warn};
use wow_constants::ConditionSourceType;
use wow_packet::packets::misc::{AreaTriggerNoCorpse, RAID_GROUP_ERR_ONLY_LIKE_CPP, RaidGroupOnly};
use wow_world_entities::TELE_TO_NOT_LEAVE_TRANSPORT_LIKE_CPP;

use super::{AreaTriggerCatalogAccessLikeCpp, InstanceSessionHostLikeCpp};

/// The World operations the area-trigger opcode adds to the instance host.
pub trait AreaTriggerHostLikeCpp:
    InstanceSessionHostLikeCpp<AreaTriggerCatalogsLikeCpp: AreaTriggerCatalogAccessLikeCpp>
{
    /// `WorldSession::dispatch_area_trigger_script_like_cpp` over `script_dispatcher`.
    fn dispatch_area_trigger_script_like_cpp(
        &mut self,
        catalogs: &Self::AreaTriggerCatalogsLikeCpp,
        script_id: wow_data::ScriptIdLikeCpp,
        trigger_id: u32,
        entered: bool,
    ) -> Option<bool>;

    /// C++ `HandleAreaTriggerOpcode` quest explore / `QUEST_OBJECTIVE_AREATRIGGER`
    /// hook (`MiscHandler.cpp:512-555`).
    fn handle_area_trigger_quest_explore_like_cpp<'a>(
        &'a mut self,
        _item_guid_generator: &'a wow_core::ObjectGuidGenerator,
        _trigger_id: u32,
    ) -> wow_handler::HandlerFuture<'a, ()> {
        Box::pin(async {})
    }

    /// C++ `HandleAreaTriggerOpcode` (`MiscHandler.cpp:657-664`): when a dead
    /// player with a corpse on `target_map` is denied entry by
    /// `Map::PlayerCannotEnter`, resurrect at 50% HP and turn the corpse into bones.
    fn resurrect_corpse_for_denied_area_trigger_entry_like_cpp<'a>(
        &'a mut self,
        _item_guid_generator: &'a wow_core::ObjectGuidGenerator,
    ) -> wow_handler::HandlerFuture<'a, ()> {
        Box::pin(async {})
    }
}

pub async fn handle_area_trigger_with_catalogs_like_cpp<H: AreaTriggerHostLikeCpp>(
    host: &mut H,
    catalogs: &H::AreaTriggerCatalogsLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    mut pkt: wow_packet::WorldPacket,
) {
    let Ok(trigger_id) = pkt.read_uint32() else {
        warn!(
            account = host.core().account_id,
            "AreaTrigger packet missing trigger ID"
        );
        return;
    };
    let Ok(entered) = pkt.read_bit() else {
        warn!(
            account = host.core().account_id,
            trigger_id, "AreaTrigger packet missing Entered bit"
        );
        return;
    };
    let Ok(_from_client) = pkt.read_bit() else {
        warn!(
            account = host.core().account_id,
            trigger_id, "AreaTrigger packet missing FromClient bit"
        );
        return;
    };

    info!(
        "AreaTrigger: account {} trigger_id={} entered={}",
        host.core().account_id,
        trigger_id,
        entered
    );

    if host.hub_ref().resolved_is_in_taxi_flight_like_cpp() != Some(false) {
        debug!(
            "Area trigger {} ignored because player is in taxi flight",
            trigger_id
        );
        return;
    }

    let Some(at_entry) = catalogs.db2().get(trigger_id).cloned() else {
        debug!("Unknown area trigger ID {}", trigger_id);
        return;
    };

    let player_in_area_trigger = crate::player_is_in_area_trigger_radius_like_cpp(host, &at_entry);
    // Legacy1 validates radius only for an enter notification and is the
    // selected parity behavior. Legacy2 instead requires `entered` to
    // equal the current inside/outside result, so it rejects a leave that
    // arrives while the player is still inside. Keep the disagreement
    // explicit; a 3.4.3 client capture is still needed to adjudicate it.
    if entered && !player_in_area_trigger {
        debug!(
            "Area trigger {} ignored because player is too far",
            trigger_id
        );
        return;
    }

    if !area_trigger_client_conditions_meet_like_cpp(host, trigger_id) {
        debug!("Area trigger {} rejected by C++ conditions", trigger_id);
        return;
    }

    // C++ continues unless `ScriptMgr::OnAreaTrigger` returns true. A DB
    // binding alone therefore cannot consume the event.
    let bound_script_id = catalogs
        .scripts()
        .get_script_id_like_cpp(trigger_id)
        .filter(|script_id| *script_id != wow_data::ScriptIdLikeCpp::NONE);
    if let Some(script_id) = bound_script_id {
        match host.dispatch_area_trigger_script_like_cpp(catalogs, script_id, trigger_id, entered) {
            Some(true) => return,
            Some(false) => {}
            None if catalogs.scripts().is_smart_trigger_like_cpp(trigger_id) => {
                // C++ `SmartTrigger::OnTrigger` (`SmartAI.cpp:1108-1125`):
                // triggers only when entering and player is alive, returning `true` to consume.
                if entered
                    && host.hub_ref().resolved_player_is_alive_like_cpp() == Some(true)
                    && let Some(player_guid) = host.player_guid()
                {
                    wow_world_core::session::dispatch_combat_smart_ai_hook_like_cpp(
                        host.core(),
                        wow_world_core::session::SmartCombatHookEventLikeCpp::AreaTrigger {
                            trigger_id,
                            player_guid,
                        },
                    );
                    return;
                }
            }
            None => warn!(
                trigger_id,
                entered,
                ?script_id,
                "Area trigger script dispatch is unrepresented; preserving prior continuation"
            ),
        }
    }

    // C++ `HandleAreaTriggerOpcode` (`MiscHandler.cpp:512-555`): advance
    // `areatrigger_involvedrelation` explore/areatrigger objectives when alive
    // and entering the trigger.
    if entered && host.hub_ref().resolved_player_is_alive_like_cpp() == Some(true) {
        host.handle_area_trigger_quest_explore_like_cpp(item_guid_generator, trigger_id)
            .await;
    }

    let (cur_map, cur_inst) = host.core().current_runtime_map_key_like_cpp();
    if crate::is_battleground_or_arena_map_like_cpp(cur_map) {
        let team = crate::bg_prep_and_triggers::bg_team_from_core(host.core(), cur_map, cur_inst);
        match crate::handle_bg_area_trigger_like_cpp(cur_map, cur_inst, team, trigger_id, entered) {
            crate::BgAreaTriggerActionLikeCpp::ExploitTeleport(pos) => {
                let _ = wow_world_entities::initiate_bg_under_map_near_teleport_like_cpp(host, pos);
                return;
            }
            crate::BgAreaTriggerActionLikeCpp::RemoveAuraSpell(spell_id) => {
                let core = host.core();
                let rem = |p: &mut wow_entities::Player| {
                    crate::remove_simple_player_aura_like_cpp(p, spell_id)
                };
                if let Some(bytes) = core.with_owned_player_mut_like_cpp(rem).flatten() {
                    core.send_raw_packet(&bytes);
                }
                return;
            }
            crate::BgAreaTriggerActionLikeCpp::CastSelfSpell(_) => return,
            crate::BgAreaTriggerActionLikeCpp::None => {}
        }
    }

    if crate::handle_represented_tavern_area_trigger_with_catalog_like_cpp(
        host,
        catalogs.taverns().as_ref(),
        trigger_id,
        entered,
    ) {
        return;
    }

    let Some(trigger) = catalogs.destinations().get_trigger(trigger_id).cloned() else {
        return;
    };

    // Lookup in represented teleport store
    info!(
        "AreaTrigger {} detected at map {} pos ({}, {}, {})",
        trigger_id, trigger.map_id, trigger.pos.x, trigger.pos.y, trigger.pos.z
    );

    if !entered {
        return;
    }

    if let Some(ref teleport) = trigger.teleport {
        let target_map = teleport.target_map;
        let target_pos = teleport.target_position;
        let current_map = u32::from(host.core().player_map_id_like_cpp());

        // C++ `HandleAreaTriggerOpcode` (`MiscHandler.cpp:591-667`):
        // cross-map dead/corpse ancestry check and `Map::PlayerCannotEnter`
        // gate before `TeleportTo(..., TELE_TO_NOT_LEAVE_TRANSPORT)`.
        if current_map != target_map {
            let is_dead = host.hub_ref().resolved_player_is_alive_like_cpp() == Some(false);
            let corpse_map_id = host
                .core()
                .with_owned_player_like_cpp(|player| {
                    player
                        .resurrection_state_like_cpp()
                        .corpse_location
                        .map(|(map_id, _)| map_id)
                })
                .flatten();

            if is_dead {
                if let Some(corpse_map) = corpse_map_id {
                    if !corpse_map_reaches_target_map_like_cpp(host, corpse_map, target_map) {
                        host.core().send_packet_realm(&AreaTriggerNoCorpse);
                        return;
                    }
                    debug!(
                        target_map,
                        corpse_map,
                        "AreaTrigger: dead player has corpse in target instance chain and may enter"
                    );
                } else {
                    debug!(
                        target_map,
                        "AreaTrigger: dead player has no corpse on cross-map trigger"
                    );
                }
            }

            if let Some((reason, arg, map_difficulty_x_condition_id)) =
                crate::player_cannot_enter_target_map_like_cpp(host, target_map)
            {
                if reason == crate::TRANSFER_ABORT_NEED_GROUP_LIKE_CPP {
                    host.core().send_packet_realm(&RaidGroupOnly {
                        delay: 0,
                        reason: RAID_GROUP_ERR_ONLY_LIKE_CPP,
                    });
                } else {
                    host.hub_ref().send_transfer_aborted_with_params_like_cpp(
                        target_map,
                        reason,
                        arg,
                        map_difficulty_x_condition_id,
                    );
                }

                if is_dead && corpse_map_id == Some(target_map) {
                    host.resurrect_corpse_for_denied_area_trigger_entry_like_cpp(
                        item_guid_generator,
                    )
                    .await;
                }
                return;
            }
        }

        info!(
            "AreaTrigger {} → teleport to map {} ({:.2}, {:.2}, {:.2})",
            trigger_id, target_map, target_pos.x, target_pos.y, target_pos.z
        );
        wow_world_entities::teleport_to_with_options(
            host,
            target_map,
            target_pos,
            TELE_TO_NOT_LEAVE_TRANSPORT_LIKE_CPP,
        )
        .await;
    }
}

/// Walks C++ `corpseMap -> parent` (`MiscHandler.cpp:598-606`) using `Map.db2`
/// `parent_map_id` with a cycle guard to check whether a ghost's corpse resides
/// inside `target_map` or an inner child map whose parent chain reaches it.
fn corpse_map_reaches_target_map_like_cpp<H: AreaTriggerHostLikeCpp>(
    host: &H,
    initial_corpse_map: u32,
    target_map: u32,
) -> bool {
    let map_store = host.hub_ref().catalogs.maps.store.as_ref();
    let mut current = initial_corpse_map;
    for _ in 0..16 {
        if current == target_map {
            return true;
        }
        let next = map_store
            .and_then(|store| store.get(current))
            .and_then(|entry| u32::try_from(entry.parent_map_id).ok())
            .filter(|&parent| parent != 0 && parent != current);
        match next {
            Some(parent) => current = parent,
            None => return false,
        }
    }
    false
}

fn area_trigger_client_conditions_meet_like_cpp<H: AreaTriggerHostLikeCpp>(
    host: &mut H,
    trigger_id: u32,
) -> bool {
    let Some(condition_store) = host
        .hub_ref()
        .catalogs
        .condition_store()
        .cloned()
        .or_else(wow_conditions::condition_mgr_store_like_cpp)
    else {
        return true;
    };

    // Fast-path: full canonical Player condition evaluation (`MiscHandler.cpp:506`) covering
    // quests, auras, items, skills, reputation (w/ Faction.db2 base fallback), achievements,
    // active events, AreaId hierarchy, and PlayerCondition.db2.
    let area_table_store = host.hub_ref().catalogs.area_table_store().cloned();
    let quest_store = host.hub_ref().catalogs.quests.store.clone();
    let faction_store = host.hub_ref().catalogs.faction_store().cloned();
    let player_condition_store = host.hub_ref().catalogs.player_condition_store.clone();
    let active_expansion = host.core().expansion;
    let server_expansion = host.core().realm_policy.server_expansion_like_cpp;
    let can_be_gm = host.core().security > 0;
    if let Some(met) = host.core().with_owned_player_like_cpp(|player| {
        let ctx = wow_world_core::session::FullPlayerConditionContextLikeCpp {
            area_table_store: area_table_store.as_deref(),
            quest_store: quest_store.as_deref(),
            faction_store: faction_store.as_deref(),
            player_condition_store: player_condition_store.as_deref(),
            active_event_ids: &[],
            can_be_game_master: can_be_gm,
            pet_type: None,
            active_expansion,
            server_expansion,
            battle_pet_counts: &[],
        };
        wow_world_core::session::is_area_trigger_client_conditions_met_for_player_like_cpp(
            condition_store.as_ref(),
            trigger_id,
            player,
            &ctx,
        )
    }) {
        return met;
    }

    // Fallback for fixture-only session tests without a canonical Map player.
    let Some(player_object) = host.hub_ref().build_condition_player_object_like_cpp() else {
        return false;
    };
    let Some(player_unit_snapshot) = host.hub_ref().condition_player_unit_snapshot_like_cpp()
    else {
        return false;
    };
    let player_snapshot = host.hub_ref().condition_player_snapshot_like_cpp();

    let mut source_info =
        wow_conditions::ConditionSourceInfo::from_targets(Some(&player_object), None, None);
    source_info.set_unit_target_snapshot(0, player_unit_snapshot);
    source_info.set_player_target_snapshot(0, player_snapshot);

    wow_conditions::is_object_meeting_not_grouped_conditions_like_cpp(
        condition_store.as_ref(),
        ConditionSourceType::AreaTriggerClientTriggered,
        trigger_id,
        &mut source_info,
        |condition, source_info| {
            if condition.script_id != 0 {
                return false;
            }
            match wow_conditions::condition_meets_basic_like_cpp(
                condition,
                source_info,
                |current_area, required_area| {
                    area_table_store
                        .as_ref()
                        .is_some_and(|store| store.is_in_area_like_cpp(current_area, required_area))
                },
            ) {
                wow_conditions::ConditionMeetResult::Evaluated(value) => value,
                wow_conditions::ConditionMeetResult::Unsupported => false,
            }
        },
    )
}
