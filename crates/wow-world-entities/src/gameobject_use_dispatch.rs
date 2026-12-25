// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `CMSG_GAME_OBJ_USE` and the gameobject gossip interaction check (#1363
//! slice 4a; moved from the World `handlers/entities/gameobject.rs`).
//!
//! C++ ref: `WorldSession::HandleGameObjectUseOpcode` and `GameObject::Use`,
//! which dispatches by `GameObjectTemplate::type`. The registration stays in the
//! application `ApplicationGameObject` area registrar.

use tracing::{debug, warn};
use wow_core::ObjectGuid;
use wow_entities::{
    GAMEOBJECT_TYPE_BARBER_CHAIR, GAMEOBJECT_TYPE_BUTTON, GAMEOBJECT_TYPE_CAMERA,
    GAMEOBJECT_TYPE_CAPTURE_POINT, GAMEOBJECT_TYPE_CHAIR, GAMEOBJECT_TYPE_DOOR,
    GAMEOBJECT_TYPE_FISHING_HOLE, GAMEOBJECT_TYPE_FISHING_NODE, GAMEOBJECT_TYPE_FLAGDROP,
    GAMEOBJECT_TYPE_FLAGSTAND, GAMEOBJECT_TYPE_GATHERING_NODE, GAMEOBJECT_TYPE_GOOBER,
    GAMEOBJECT_TYPE_ITEM_FORGE, GAMEOBJECT_TYPE_MEETINGSTONE, GAMEOBJECT_TYPE_NEW_FLAG,
    GAMEOBJECT_TYPE_NEW_FLAG_DROP, GAMEOBJECT_TYPE_QUESTGIVER, GAMEOBJECT_TYPE_RITUAL,
    GAMEOBJECT_TYPE_SPELL_FOCUS, GAMEOBJECT_TYPE_SPELLCASTER, GAMEOBJECT_TYPE_TRAP,
    GAMEOBJECT_TYPE_UI_LINK, GameObjectTemplateData,
};
use wow_packet::packets::loot::{LOOT_TYPE_FISHING_JUNK_LIKE_CPP, LOOT_TYPE_FISHING_LIKE_CPP};
use wow_world_core::session::{
    ItemValuationCatalogsLikeCpp, ObjectMgrCatalogsLikeCpp, RepresentedGameObjectAccessLikeCpp,
};

use crate::world_entities_host::WorldEntitiesHostLikeCpp;
use crate::{
    RepresentedGameObjectSpellCaster, RepresentedGameObjectUseEffect,
    apply_represented_gameobject_player_use_preamble_like_cpp,
    apply_represented_gameobject_post_use_spell_like_cpp,
    represented_gameobject_can_interact_with_like_cpp,
    represented_gameobject_interaction_distance_like_cpp,
    represented_gameobject_use_allowed_by_mover_like_cpp,
    use_represented_gameobject_barber_chair_like_cpp, use_represented_gameobject_camera_like_cpp,
    use_represented_gameobject_capture_point_like_cpp, use_represented_gameobject_chair_like_cpp,
    use_represented_gameobject_fishing_node_like_cpp, use_represented_gameobject_flagdrop_like_cpp,
    use_represented_gameobject_flagstand_like_cpp,
    use_represented_gameobject_goober_preamble_with_generator_like_cpp,
    use_represented_gameobject_goober_state_like_cpp,
    use_represented_gameobject_item_forge_like_cpp,
    use_represented_gameobject_meeting_stone_like_cpp,
    use_represented_gameobject_new_flag_drop_like_cpp,
    use_represented_gameobject_new_flag_like_cpp, use_represented_gameobject_ritual_like_cpp,
    use_represented_gameobject_spellcaster_like_cpp, use_represented_gameobject_ui_link_like_cpp,
};

/// CMSG_GAME_OBJ_USE — player interacts with a world game object.
/// C++ ref: `GameObject::Use` dispatches by `GameObjectTemplate::type`.
pub async fn handle_game_obj_use_with_catalogs_like_cpp<H: WorldEntitiesHostLikeCpp>(
    host: &mut H,
    catalogs: &ObjectMgrCatalogsLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    item_valuation: &ItemValuationCatalogsLikeCpp,
    mut pkt: wow_packet::WorldPacket,
) {
    let gameobject_guid = match pkt.read_packed_guid() {
        Ok(guid) => guid,
        Err(e) => {
            warn!("GameObjUse: failed to read gameobject guid: {e}");
            return;
        }
    };

    if !gameobject_guid.is_game_object() {
        return;
    }

    let gameobject_access = if host.core().canonical_map_manager.is_some() {
        match host
            .core()
            .canonical_gameobject_access_like_cpp(gameobject_guid)
        {
            Some(access) => access,
            None => return,
        }
    } else {
        if !host
            .core()
            .client_visible_guids_like_cpp
            .contains(&gameobject_guid)
        {
            return;
        }
        RepresentedGameObjectAccessLikeCpp {
            entry: gameobject_guid.entry(),
            position: host
                .world_entities()
                .represented_gameobject_use_state_like_cpp(gameobject_guid)
                .and_then(|state| state.position)
                .unwrap_or_default(),
        }
    };

    let Some(row) = catalogs.gameobject.get(gameobject_access.entry).cloned() else {
        return;
    };

    let Ok(go_type) = u32::try_from(row.go_type) else {
        return;
    };
    let data = row.raw_data_like_cpp();
    let template = GameObjectTemplateData::new(go_type, data);
    host.record_represented_gameobject_template_quest_source_like_cpp(gameobject_guid, &template);
    let icon_allows_interaction =
        represented_gameobject_icon_allows_interaction_like_cpp(&row.icon_name);
    {
        let entities = host.world_entities_mut();
        entities
            .ensure_represented_gameobject_use_state_like_cpp(gameobject_guid)
            .go_type = u8::try_from(go_type).ok();
        entities.record_represented_gameobject_interact_radius_override_like_cpp(
            gameobject_guid,
            template.get_interact_radius_override_like_cpp(),
        );
        entities.record_represented_gameobject_icon_interaction_like_cpp(
            gameobject_guid,
            icon_allows_interaction,
        );
    }
    if !icon_allows_interaction {
        return;
    }
    let interact_distance = represented_gameobject_interaction_distance_like_cpp(
        Some(go_type as u8),
        Some(template.get_interact_radius_override_like_cpp()),
    );
    let Some(player_position) = host.hub_ref().player_position_like_cpp() else {
        return;
    };
    if host.core().canonical_map_manager.is_some() {
        let Some(verified_access) = represented_gameobject_can_interact_with_like_cpp(
            host,
            gameobject_guid,
            interact_distance,
        ) else {
            return;
        };
        if verified_access.entry != gameobject_access.entry {
            return;
        }
    } else if !gameobject_access
        .position
        .is_within_dist(&player_position, interact_distance)
    {
        return;
    }
    if !host.represented_meets_player_condition_id_like_cpp(template.get_condition_id1_like_cpp()) {
        debug!(
            account = host.core().account_id,
            guid = ?gameobject_guid,
            go_type,
            condition_id = template.get_condition_id1_like_cpp(),
            "GameObjUse: represented gameobject interact condition not met"
        );
        return;
    }
    if !represented_gameobject_use_allowed_by_mover_like_cpp(
        host,
        template.is_usable_mounted_like_cpp(),
    ) {
        return;
    }
    let Some(player_guid) = host.player_guid() else {
        return;
    };
    if !apply_represented_gameobject_player_use_preamble_like_cpp(
        host,
        gameobject_guid,
        player_guid,
        template.is_usable_mounted_like_cpp(),
        template.get_no_damage_immune_like_cpp() != 0,
    ) {
        return;
    }
    if try_run_represented_gameobject_script_on_gossip_hello_like_cpp(
        host,
        gameobject_guid,
        player_guid,
        gameobject_access.entry,
        go_type,
        &data,
        &row.script_name,
    ) {
        return;
    }
    if go_type != GAMEOBJECT_TYPE_TRAP
        && !host
            .world_entities_mut()
            .apply_represented_gameobject_cooldown_like_cpp(
                gameobject_guid,
                template.get_cooldown_like_cpp(),
            )
    {
        return;
    }

    match go_type {
        GAMEOBJECT_TYPE_DOOR | GAMEOBJECT_TYPE_BUTTON => {
            let auto_close_ms = template.get_auto_close_time_like_cpp();
            if host
                .world_entities_mut()
                .use_represented_gameobject_door_or_button_like_cpp(
                    gameobject_guid,
                    player_guid,
                    auto_close_ms,
                )
            {
                let now_ms = i64::from(wow_world_core::session::game_time_ms_like_cpp());
                sync_canonical_gameobject_on_map_like_cpp(host, gameobject_guid, |go| {
                    let _ = go.use_door_or_button_like_cpp(
                        auto_close_ms,
                        false,
                        Some(player_guid),
                        now_ms,
                    );
                });
            }
            return;
        }
        GAMEOBJECT_TYPE_QUESTGIVER => {
            if let Some(source) = template.questgiver_use_source_like_cpp() {
                host.use_represented_gameobject_questgiver_like_cpp(
                    gameobject_guid,
                    player_guid,
                    gameobject_access.entry,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_TRAP => {
            if let Some(source) = template.trap_use_source_like_cpp() {
                host.world_entities_mut()
                    .use_represented_gameobject_trap_like_cpp(gameobject_guid, player_guid, source);
            }
            return;
        }
        GAMEOBJECT_TYPE_FISHING_NODE => {
            let effect_start = host
                .world_entities()
                .represented_gameobject_use_effects_len_like_cpp();
            use_represented_gameobject_fishing_node_like_cpp(host, gameobject_guid, player_guid);
            let Some(area_id) = ({
                let (s, h) = host.split_world_entities_ref();
                s.represented_gameobject_area_id_like_cpp(h, gameobject_guid)
            }) else {
                return;
            };
            let loot_request = host
                .world_entities()
                .represented_gameobject_use_effects_since_like_cpp(effect_start)
                .iter()
                .rev()
                .find_map(|effect| match effect {
                    RepresentedGameObjectUseEffect::FishingLootRequested {
                        gameobject_guid: effect_guid,
                        loot_type,
                        ..
                    } if *effect_guid == gameobject_guid => Some(*loot_type),
                    _ => None,
                });
            match loot_request {
                Some(LOOT_TYPE_FISHING_LIKE_CPP) => {
                    host.open_represented_fishing_node_loot_with_catalogs_like_cpp(
                        item_valuation,
                        gameobject_guid,
                        area_id,
                        false,
                    )
                    .await;
                }
                Some(LOOT_TYPE_FISHING_JUNK_LIKE_CPP) => {
                    host.open_represented_fishing_node_loot_with_catalogs_like_cpp(
                        item_valuation,
                        gameobject_guid,
                        area_id,
                        true,
                    )
                    .await;
                }
                _ => {}
            }
            return;
        }
        GAMEOBJECT_TYPE_RITUAL => {
            if let Some(source) = template.ritual_use_source_like_cpp() {
                use_represented_gameobject_ritual_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_CHAIR => {
            if let Some(source) = template.chair_use_source_like_cpp() {
                let gameobject_size = row.size.max(0.0);
                use_represented_gameobject_chair_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    player_position,
                    gameobject_access.position,
                    gameobject_size,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_BARBER_CHAIR => {
            if let Some(source) = template.barber_chair_use_source_like_cpp() {
                use_represented_gameobject_barber_chair_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    gameobject_access.position,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_UI_LINK => {
            if let Some(source) = template.ui_link_use_source_like_cpp() {
                use_represented_gameobject_ui_link_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_ITEM_FORGE => {
            if let Some(source) = template.item_forge_use_source_like_cpp() {
                use_represented_gameobject_item_forge_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_CAPTURE_POINT => {
            if let Some(source) = template.capture_point_use_source_like_cpp() {
                use_represented_gameobject_capture_point_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_FLAGSTAND => {
            if let Some(source) = template.flag_stand_use_source_like_cpp() {
                use_represented_gameobject_flagstand_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_FLAGDROP => {
            if let Some(source) = template.flag_drop_use_source_like_cpp() {
                use_represented_gameobject_flagdrop_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    gameobject_guid.entry(),
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_NEW_FLAG => {
            if let Some(source) = template.new_flag_use_source_like_cpp() {
                use_represented_gameobject_new_flag_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    gameobject_access.entry,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_NEW_FLAG_DROP => {
            if let Some(source) = template.new_flag_drop_use_source_like_cpp() {
                use_represented_gameobject_new_flag_drop_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_MEETINGSTONE => {
            if let Some(mut source) = template.meeting_stone_use_source_like_cpp() {
                source.content_tuning_id = u32::try_from(row.content_tuning_id).unwrap_or(0);
                use_represented_gameobject_meeting_stone_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    gameobject_access.entry,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_SPELL_FOCUS => {
            host.world_entities_mut()
                .use_represented_gameobject_spell_focus_like_cpp(
                    gameobject_guid,
                    player_guid,
                    template.spell_focus_linked_trap_like_cpp(),
                );
            return;
        }
        GAMEOBJECT_TYPE_SPELLCASTER => {
            if let Some(source) = template.spellcaster_use_source_like_cpp() {
                use_represented_gameobject_spellcaster_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    gameobject_access.entry,
                    source,
                );
                if source.charges > 0 {
                    sync_canonical_gameobject_on_map_like_cpp(host, gameobject_guid, |go| {
                        go.set_max_charges_like_cpp(source.charges);
                        go.add_use_like_cpp();
                    });
                }
            }
            return;
        }
        GAMEOBJECT_TYPE_CAMERA => {
            if let Some(source) = template.camera_use_source_like_cpp() {
                use_represented_gameobject_camera_like_cpp(
                    host,
                    gameobject_guid,
                    player_guid,
                    source,
                );
            }
            return;
        }
        GAMEOBJECT_TYPE_GOOBER => {
            if let Some(source) = template.goober_use_source_like_cpp() {
                if use_represented_gameobject_goober_preamble_with_generator_like_cpp(
                    host,
                    item_guid_generator,
                    gameobject_guid,
                    gameobject_access.entry,
                    gameobject_access.position,
                    player_guid,
                    source,
                )
                .await
                {
                    use_represented_gameobject_goober_state_like_cpp(
                        host,
                        gameobject_guid,
                        player_guid,
                        gameobject_access.entry,
                        source,
                    );
                    if !source.allow_multi_interact {
                        let now_ms = i64::from(wow_world_core::session::game_time_ms_like_cpp());
                        sync_canonical_gameobject_on_map_like_cpp(host, gameobject_guid, |go| {
                            let _ = go.use_goober_like_cpp(player_guid, source, now_ms);
                        });
                    }
                }
            }
            return;
        }
        _ => {}
    }

    if let Some(source) = template.chest_loot_source_like_cpp() {
        if source.is_empty() {
            return;
        }

        sync_canonical_gameobject_on_map_like_cpp(host, gameobject_guid, |go| {
            if go.represented_chest_loot_source_like_cpp().is_none() {
                go.set_represented_chest_loot_source_like_cpp(Some(source));
            }
        });
        host.open_represented_gameobject_chest_with_template_money_like_cpp(
            item_guid_generator,
            item_valuation,
            gameobject_guid,
            source,
            (row.min_money, row.max_money),
        )
        .await;
        return;
    }

    let loot_id = template.get_loot_id_like_cpp();
    match go_type {
        GAMEOBJECT_TYPE_FISHING_HOLE if loot_id != 0 => {
            if let Some(hole_src) = template.fishing_hole_use_source_like_cpp() {
                sync_canonical_gameobject_on_map_like_cpp(host, gameobject_guid, |go| {
                    if go.fishing_hole_use_source_like_cpp().is_none() {
                        go.set_fishing_hole_use_source_like_cpp(Some(hole_src));
                    }
                    if go.fishing_hole_max_opens_like_cpp() == 0 {
                        let _ = go.roll_fishing_hole_max_opens_like_cpp(
                            gameobject_guid.counter() as u64,
                        );
                    }
                });
            }
            host.open_represented_fishing_hole_with_catalogs_like_cpp(
                item_valuation,
                gameobject_guid,
                gameobject_access.entry,
                loot_id,
            )
            .await;
        }
        GAMEOBJECT_TYPE_GATHERING_NODE => {
            if let Some(source) = template.gathering_node_use_source_like_cpp() {
                host.open_represented_gathering_node_with_catalogs_like_cpp(
                    item_valuation,
                    gameobject_guid,
                    gameobject_access.entry,
                    source,
                )
                .await;
            }
        }
        // C++ `GameObject::Use` intentionally performs no `switch` action for
        // passive/client-handled types (`GENERIC = 5`, `MAILBOX = 19`,
        // `TEXT = 9`, `TRANSPORT = 11`, `MAP_OBJ_TRANSPORT = 15`, `AREA_DAMAGE = 12`,
        // `DUEL_ARBITER = 16`, `GUILD_BANK = 34`, `AURA_GENERATOR = 30`).
        5 | 9 | 11 | 12 | 15 | 16 | 19 | 30 | 34 => {}
        _ => {
            debug!(
                account = host.core().account_id,
                guid = ?gameobject_guid,
                go_type,
                "GameObjUse: represented gameobject use type is not ported yet"
            );
        }
    }
}

/// Quest IDs from C++ `src/server/scripts/World/go_scripts.cpp:299-358`.
const QUEST_LEARN_LEAVE_RETURN_LIKE_CPP: u32 = 12_790;
const QUEST_TELE_CRYSTAL_FLAG_LIKE_CPP: u32 = 12_845;
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;

/// Runs bounded C++ `GameObjectAI::OnGossipHello` scripts that gate or drive
/// live portal GameObjects (`GameObject.cpp:2517`, `go_scripts.cpp:307-358`,
/// and TDB 343.24081 `go_generic_portal` templates).
///
/// Returns `true` when the script handled (or blocked) the interaction so
/// `GameObject::Use` stops before the type switch, matching C++ `OnGossipHello`.
fn try_run_represented_gameobject_script_on_gossip_hello_like_cpp<H: WorldEntitiesHostLikeCpp>(
    host: &mut H,
    gameobject_guid: ObjectGuid,
    player_guid: ObjectGuid,
    gameobject_entry: u32,
    go_type: u32,
    data: &[u32; wow_data::WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP],
    script_name: &str,
) -> bool {
    match script_name {
        // Explicit TDB 343.24081 contract (#13): 64 capital/Dalaran/raid
        // `GAMEOBJECT_TYPE_GOOBER` portals (including 191009 Dalaran Portal to
        // Orgrimmar, 190960 Dalaran Portal to Stormwind, 191164 Portal to
        // Dalaran) ship with `ScriptName = 'go_generic_portal'`, `Data10 = 0`,
        // `Data19 = 1`, and the teleport spell ID in `Data20` (while 8
        // Shattrath `SPELLCASTER` portals carry their spell in `Data0`).
        // Handling `go_generic_portal` here casts the resolved teleport spell
        // on the player without opening an empty gossip menu for `Data19 = 1`.
        "go_generic_portal" => {
            let spell_id = match go_type {
                GAMEOBJECT_TYPE_SPELLCASTER => {
                    if data[0] != 0 {
                        data[0]
                    } else {
                        data[20]
                    }
                }
                GAMEOBJECT_TYPE_GOOBER => {
                    if data[10] != 0 {
                        data[10]
                    } else {
                        data[20]
                    }
                }
                _ => data[20],
            };
            if spell_id == 0 {
                return false;
            }
            if !host.remove_represented_mounted_auras_by_type_like_cpp() {
                return true;
            }
            apply_represented_gameobject_post_use_spell_like_cpp(
                host,
                gameobject_guid,
                player_guid,
                gameobject_entry,
                go_type,
                spell_id,
                true,
                RepresentedGameObjectSpellCaster::User,
                player_guid,
            );
            true
        }
        // C++ `go_scripts.cpp:307-330` (`go_tele_to_dalaran_crystal`):
        // allow normal GOOBER teleport (spell 54620) only once quest 12845
        // (`QUEST_TELE_CRYSTAL_FLAG`) has been rewarded.
        "go_tele_to_dalaran_crystal" => {
            let rewarded = host
                .hub_ref()
                .core
                .with_owned_player_like_cpp(|player| {
                    player
                        .gameplay_state()
                        .quests
                        .rewarded_quest_ids_like_cpp()
                        .contains(&QUEST_TELE_CRYSTAL_FLAG_LIKE_CPP)
                })
                .unwrap_or(false);
            !rewarded
        }
        // C++ `go_scripts.cpp:336-358` (`go_tele_to_violet_stand`):
        // allow normal GOOBER teleport (spell 42953) when quest 12790
        // (`QUEST_LEARN_LEAVE_RETURN`) is rewarded or currently incomplete.
        "go_tele_to_violet_stand" => {
            let rewarded = host
                .hub_ref()
                .core
                .with_owned_player_like_cpp(|player| {
                    player
                        .gameplay_state()
                        .quests
                        .rewarded_quest_ids_like_cpp()
                        .contains(&QUEST_LEARN_LEAVE_RETURN_LIKE_CPP)
                })
                .unwrap_or(false);
            let incomplete = host
                .represented_player_quest_status_like_cpp(QUEST_LEARN_LEAVE_RETURN_LIKE_CPP)
                == Some(Some(QUEST_STATUS_INCOMPLETE_LIKE_CPP));
            !(rewarded || incomplete)
        }
        _ => false,
    }
}

/// CMSG_GAME_OBJ_REPORT_USE — client reports a game object use event.
/// C++ ref: `WorldSession::HandleGameobjectReportUse`.

pub fn represented_gameobject_gossip_can_interact_with_like_cpp<H: WorldEntitiesHostLikeCpp>(
    host: &H,
    gameobject_guid: ObjectGuid,
) -> Option<RepresentedGameObjectAccessLikeCpp> {
    // The caller separately requires the current server-owned
    // InteractionData source and menu item. This helper revalidates the
    // represented GameObject half; constructing full scripted GO gossip
    // menus remains an explicit runtime boundary.
    if !gameobject_guid.is_game_object()
        || host.hub_ref().resolved_is_in_taxi_flight_like_cpp() != Some(false)
        || !host.core().player_is_strictly_in_world_like_cpp()
    {
        return None;
    }

    let state = host
        .world_entities()
        .represented_gameobject_use_state_like_cpp(gameobject_guid)?;
    let go_type = state.go_type?;

    // C++ checks the immutable template icon on every lookup. Rust records
    // that fact while reading the same template in HandleGameObjectUse;
    // missing evidence fails closed rather than trusting historical
    // effects or canonical existence alone.
    if state.icon_name_allows_interaction_like_cpp != Some(true) {
        return None;
    }

    let map_key = host.core().current_canonical_player_map_key_like_cpp()?;
    let gameobject_phase_shift = {
        let manager = host.core().canonical_map_manager.as_ref()?.lock().ok()?;
        let map = manager.find_map(map_key.map_id, map_key.instance_id)?;
        let gameobject = map.map().get_typed_game_object(gameobject_guid)?;
        if !gameobject.world().object().is_in_world() {
            return None;
        }
        host.world_entities()
            .represented_gameobject_phase_shift_like_cpp(gameobject_guid)
            .unwrap_or_else(|| gameobject.world().phase_shift())
            .clone()
    };
    if !host.can_see_phase_shift_like_cpp(&gameobject_phase_shift) {
        return None;
    }

    let interaction_distance = represented_gameobject_interaction_distance_like_cpp(
        Some(go_type),
        state.interact_radius_override,
    );
    represented_gameobject_can_interact_with_like_cpp(host, gameobject_guid, interaction_distance)
}

pub fn represented_gameobject_icon_allows_interaction_like_cpp(icon_name: &str) -> bool {
    // C++ `Player::GetGameObjectIfCanInteractWith` rejects exactly this
    // template sentinel before applying the distance check.
    icon_name != "Point"
}

fn sync_canonical_gameobject_on_map_like_cpp<H: WorldEntitiesHostLikeCpp>(
    host: &H,
    gameobject_guid: ObjectGuid,
    f: impl FnOnce(&mut wow_entities::GameObject),
) {
    let Some(map_key) = host.core().current_canonical_player_map_key_like_cpp() else {
        return;
    };
    let Some(manager) = host.core().canonical_map_manager.as_ref() else {
        return;
    };
    if let Ok(mut guard) = manager.lock()
        && let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id)
        && let Some(go) = managed.map_mut().get_typed_game_object_mut(gameobject_guid)
    {
        f(go);
    }
}
