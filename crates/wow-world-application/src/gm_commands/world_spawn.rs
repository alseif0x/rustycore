// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! GM world spawning & GameObject management commands:
//! `.npc {add,add temp,delete,near}` and `.gobject {add,add temp,delete,near,target,activate}`
//! (`cs_npc.cpp`, `cs_gobject.cpp`, Wave P2.224 / `#48`).

use std::sync::atomic::{AtomicU64, Ordering};

use wow_constants::DeathState;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_entities::{
    Creature, GameObject, GameObjectCreateLifecycleRecord, GameObjectTemplateLifecycleRecord,
    GoState, LootState, MAX_GAMEOBJECT_DATA, MapObjectRecord, UNIT_MASK_VEHICLE,
};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::connection_identity::unix_now_ms_like_cpp;
use wow_world_social::command_parser::tokenize_gm_args_like_cpp;

use super::GmCommandCatalogsLikeCpp;

static NEXT_GM_SPAWN_COUNTER: AtomicU64 = AtomicU64::new(900_000_000);

fn next_gm_spawn_counter() -> u64 {
    NEXT_GM_SPAWN_COUNTER.fetch_add(1, Ordering::Relaxed)
}

fn dist_3d(a: Position, b: Position) -> f32 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    let dz = a.z - b.z;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn gm_location<H: SessionHubHostLikeCpp>(
    host: &H,
) -> Option<(u32, u32, Position, ObjectGuid, ObjectGuid)> {
    host.core().with_owned_player_like_cpp(|player| {
        (
            player.unit().world().map_id(),
            player.unit().world().instance_id(),
            player.unit().world().position(),
            player.unit().data().target,
            player.unit().world().guid(),
        )
    })
}

/// `.npc add <entry>` (`571`) and `.npc add temp <entry> [duration_secs]` (`575`).
pub(super) fn handle_npc_add<H: SessionHubHostLikeCpp>(
    host: &H,
    catalogs: GmCommandCatalogsLikeCpp<'_>,
    temporary: bool,
    args: &str,
) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(entry_str) = tokens.first() else {
        return if temporary {
            "Syntax: .npc add temp <entry> [duration_secs]".to_string()
        } else {
            "Syntax: .npc add <entry>".to_string()
        };
    };
    let Ok(entry) = entry_str.parse::<u32>() else {
        return "Invalid creature entry ID.".to_string();
    };
    let Some((map_id, instance_id, pos, _, _)) = gm_location(host) else {
        return "Player location unavailable.".to_string();
    };
    let locale = host.core().session_locale_name_like_cpp();
    let query_row = catalogs.object_mgr.creature.resolve_like_cpp(entry, locale);
    let lifecycle_row = host
        .hub_ref()
        .catalogs
        .creatures
        .template_lifecycle_store_like_cpp
        .as_ref()
        .and_then(|s| s.get(entry));
    let template_name = query_row
        .as_ref()
        .map(|t| t.name.clone())
        .or_else(|| {
            lifecycle_row
                .filter(|r| !r.name.is_empty())
                .map(|r| r.name.clone())
        })
        .unwrap_or_else(|| format!("Creature #{entry}"));
    let default_display = query_row
        .as_ref()
        .and_then(|t| t.displays.first().map(|d| d.display_id))
        .or_else(|| lifecycle_row.and_then(|r| r.models.first().map(|m| m.creature_display_id)))
        .unwrap_or(15435);

    let counter = next_gm_spawn_counter();
    let realm_id = host.core().realm_id();
    let vehicle_id = lifecycle_row.map_or(0, |r| r.vehicle_id);
    // C++ `Creature::Create` (`Creature.cpp:1182`): vehicle templates use `HighGuid::Vehicle`.
    let guid = ObjectGuid::create_world_object(
        if vehicle_id != 0 {
            HighGuid::Vehicle
        } else {
            HighGuid::Creature
        },
        0,
        realm_id,
        map_id as u16,
        0,
        entry,
        counter as i64,
    );
    let faction = lifecycle_row.map_or(35, |r| r.faction);
    let npc_flags = lifecycle_row.map_or(0, |r| r.npc_flags);
    let unit_flags = lifecycle_row.map_or(0, |r| r.unit_flags);
    let unit_flags2 = lifecycle_row.map_or(0, |r| r.unit_flags2);
    let unit_flags3 = lifecycle_row.map_or(0, |r| r.unit_flags3);
    let scale = lifecycle_row
        .map(|r| r.scale)
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(1.0);
    let mut creature = Creature::new(false);
    creature.set_spawn_id(if temporary { 0 } else { counter });
    {
        let unit = creature.unit_mut();
        unit.world_mut().object_mut().create(guid);
        unit.world_mut().object_mut().set_entry(entry);
        unit.world_mut().object_mut().set_scale(scale);
        unit.world_mut().set_name(&template_name);
        let _ = unit.world_mut().set_map(map_id, instance_id);
        unit.world_mut().relocate(pos);
        unit.set_level(1);
        unit.set_max_health(100);
        unit.set_health(100);
        unit.set_death_state(DeathState::Alive);
    }
    creature.set_ai_identity_runtime(default_display, faction, npc_flags as u32, unit_flags);
    creature.set_npc_flags2_runtime_like_cpp((npc_flags >> 32) as u32);
    creature.set_unit_flags2_runtime_like_cpp(unit_flags2);
    creature.set_unit_flags3_runtime_like_cpp(unit_flags3);
    if let Some(row) = lifecycle_row {
        for (slot, &spell_id) in row.spells.iter().enumerate() {
            if spell_id != 0 {
                creature.set_spell(slot, spell_id);
            }
        }
    }
    if vehicle_id != 0 {
        creature.set_vehicle_id_runtime_like_cpp(vehicle_id);
        creature.add_unit_type_mask_like_cpp(UNIT_MASK_VEHICLE);
    }

    let Some(mgr) = host.core().canonical_map_manager.as_ref() else {
        return "Map manager unavailable.".to_string();
    };
    let Ok(mut guard) = mgr.lock() else {
        return "Map manager lock unavailable.".to_string();
    };
    let Some(managed) = guard.find_map_mut(map_id, instance_id) else {
        return "Current map unavailable.".to_string();
    };
    let Ok(record) = MapObjectRecord::new_creature(creature) else {
        return format!("Failed to construct creature record for {entry}.");
    };
    if let Err(err) = managed
        .map_mut()
        .add_map_object_record_to_map_like_cpp(record)
    {
        return format!("Failed to spawn creature {entry}: {err:?}");
    }
    if vehicle_id != 0 {
        let _ = wow_world_entities::ensure_creature_vehicle_kit_on_map_like_cpp(
            managed.map_mut(),
            guid,
            vehicle_id,
            host.hub_ref().catalogs.vehicle_store.as_deref(),
            host.hub_ref().catalogs.vehicle_seat_store.as_deref(),
        );
    }
    let kind_label = if temporary { "temporary " } else { "" };
    format!(
        "Spawned {kind_label}creature '{}' (Entry: {}, GUID: {}) at ({:.2}, {:.2}, {:.2}).",
        template_name,
        entry,
        guid.counter(),
        pos.x,
        pos.y,
        pos.z
    )
}

/// `.npc delete [guid]` (`576`).
pub(super) fn handle_npc_delete<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let Some((map_id, instance_id, _, selected_target, _)) = gm_location(host) else {
        return "Player location unavailable.".to_string();
    };
    let explicit_counter = tokenize_gm_args_like_cpp(args)
        .first()
        .and_then(|s| s.parse::<i64>().ok());

    let Some(mgr) = host.core().canonical_map_manager.as_ref() else {
        return "Map manager unavailable.".to_string();
    };
    let Ok(mut guard) = mgr.lock() else {
        return "Map manager lock unavailable.".to_string();
    };
    let Some(managed) = guard.find_map_mut(map_id, instance_id) else {
        return "Current map unavailable.".to_string();
    };
    let target_guid = if let Some(counter) = explicit_counter {
        managed
            .map()
            .admitted_creature_guids_like_cpp()
            .into_iter()
            .find(|g| g.counter() == counter)
    } else if !selected_target.is_empty() && selected_target.is_any_type_creature() {
        Some(selected_target)
    } else {
        None
    };
    let Some(target_guid) = target_guid else {
        return "You must select a creature or specify its GUID counter.".to_string();
    };
    if managed
        .map_mut()
        .remove_from_map_like_cpp(target_guid, true)
        .is_ok()
    {
        format!(
            "Creature (GUID: {}) deleted from map.",
            target_guid.counter()
        )
    } else {
        format!(
            "Creature (GUID: {}) not found on current map.",
            target_guid.counter()
        )
    }
}

/// `.npc near [distance]` (`594`).
pub(super) fn handle_npc_near<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let max_dist = tokenize_gm_args_like_cpp(args)
        .first()
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|d| *d > 0.0 && *d <= 500.0)
        .unwrap_or(10.0);
    let Some((map_id, instance_id, pos, _, _)) = gm_location(host) else {
        return "Player location unavailable.".to_string();
    };
    let Some(mgr) = host.core().canonical_map_manager.as_ref() else {
        return "Map manager unavailable.".to_string();
    };
    let Ok(guard) = mgr.lock() else {
        return "Map manager lock unavailable.".to_string();
    };
    let Some(managed) = guard.find_map(map_id, instance_id) else {
        return "Current map unavailable.".to_string();
    };
    let map = managed.map();
    let mut nearby: Vec<(f32, u32, i64, String)> = map
        .admitted_creature_guids_like_cpp()
        .into_iter()
        .filter_map(|guid| {
            let c = map.get_typed_creature(guid)?;
            let d = dist_3d(pos, c.unit().world().position());
            (d <= max_dist).then(|| {
                (
                    d,
                    c.entry(),
                    guid.counter(),
                    c.unit().world().name().to_owned(),
                )
            })
        })
        .collect();
    nearby.sort_by(|a, b| a.0.total_cmp(&b.0));
    if nearby.is_empty() {
        return format!("No creatures found within {max_dist:.1} yards.");
    }
    let mut lines = vec![format!(
        "Found {} creature(s) within {max_dist:.1} yards:",
        nearby.len()
    )];
    for (d, entry, guid, name) in nearby.into_iter().take(25) {
        lines.push(format!("  GUID={guid} Entry={entry} '{name}' ({d:.2}y)"));
    }
    lines.join("\n")
}

/// `.gobject add <entry>` (`389`) and `.gobject add temp <entry> [duration_secs]` (`390`).
pub(super) fn handle_gobject_add<H: SessionHubHostLikeCpp>(
    host: &H,
    catalogs: GmCommandCatalogsLikeCpp<'_>,
    temporary: bool,
    args: &str,
) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(entry_str) = tokens.first() else {
        return if temporary {
            "Syntax: .gobject add temp <entry> [duration_secs]".to_string()
        } else {
            "Syntax: .gobject add <entry>".to_string()
        };
    };
    let Ok(entry) = entry_str.parse::<u32>() else {
        return "Invalid GameObject entry ID.".to_string();
    };
    let Some((map_id, instance_id, pos, _, _)) = gm_location(host) else {
        return "Player location unavailable.".to_string();
    };
    let locale = host.core().session_locale_name_like_cpp();
    let query_tpl = catalogs
        .object_mgr
        .gameobject
        .resolve_like_cpp(entry, locale);
    let name = query_tpl
        .as_ref()
        .map(|t| t.name.clone())
        .unwrap_or_else(|| format!("GameObject #{entry}"));
    let go_type = query_tpl.as_ref().map_or(5, |t| t.go_type.max(0) as u32);
    let display_id = query_tpl.as_ref().map_or(0, |t| t.display_id.max(0) as u32);
    let scale = query_tpl
        .as_ref()
        .map_or(1.0, |t| if t.size > 0.0 { t.size } else { 1.0 });
    let data = query_tpl
        .as_ref()
        .map_or([0u32; MAX_GAMEOBJECT_DATA], |t| t.raw_data_like_cpp());

    let counter = next_gm_spawn_counter();
    let realm_id = host.core().realm_id();
    let guid = ObjectGuid::create_world_object(
        HighGuid::GameObject,
        0,
        realm_id,
        map_id as u16,
        0,
        entry,
        counter as i64,
    );
    let record_spec = GameObjectCreateLifecycleRecord {
        guid,
        map_id,
        instance_id,
        position: pos,
        rotation: [
            0.0,
            0.0,
            (pos.orientation * 0.5).sin(),
            (pos.orientation * 0.5).cos(),
        ],
        anim_progress: 255,
        go_state: GoState::Ready,
        art_kit: 0,
        dynamic: false,
        spawn_id: if temporary { 0 } else { counter },
        template: GameObjectTemplateLifecycleRecord {
            entry,
            name: name.clone(),
            go_type,
            display_id,
            scale,
            faction: 0,
            flags: 0,
            data,
            world_effect_id: 0,
            anim_kit_id: 0,
            level: 0,
            percent_health: 100,
            custom_param: 0,
        },
    };
    let mut go = match GameObject::try_create_from_lifecycle(record_spec) {
        Ok(go) => go,
        Err(err) => return format!("Failed to construct GameObject {entry}: {err:?}"),
    };
    go.set_loot_state(LootState::Ready, None);
    let Some(mgr) = host.core().canonical_map_manager.as_ref() else {
        return "Map manager unavailable.".to_string();
    };
    let Ok(mut guard) = mgr.lock() else {
        return "Map manager lock unavailable.".to_string();
    };
    let Some(managed) = guard.find_map_mut(map_id, instance_id) else {
        return "Current map unavailable.".to_string();
    };
    let Ok(record) = MapObjectRecord::new_game_object(go) else {
        return format!("Failed to construct GameObject record for {entry}.");
    };
    if let Err(err) = managed
        .map_mut()
        .add_map_object_record_to_map_like_cpp(record)
    {
        return format!("Failed to spawn GameObject {entry}: {err:?}");
    }
    let kind_label = if temporary { "temporary " } else { "" };
    format!(
        "Spawned {kind_label}GameObject '{}' (Entry: {}, GUID: {}) at ({:.2}, {:.2}, {:.2}).",
        name,
        entry,
        guid.counter(),
        pos.x,
        pos.y,
        pos.z
    )
}

fn find_target_gameobject(
    map: &wow_map::Map,
    pos: Position,
    filter: Option<&str>,
) -> Option<(ObjectGuid, f32)> {
    let explicit_counter = filter.and_then(|s| s.parse::<i64>().ok());
    let filter_lower = filter.map(|s| s.to_ascii_lowercase());
    let mut best: Option<(ObjectGuid, f32)> = None;
    for guid in map.typed_game_object_guids_like_cpp() {
        let Some(go) = map.get_typed_game_object(guid) else {
            continue;
        };
        if let Some(counter) = explicit_counter
            && guid.counter() != counter
            && i64::from(go.world().object().entry()) != counter
        {
            continue;
        } else if explicit_counter.is_none()
            && let Some(ref needle) = filter_lower
            && !go.world().name().to_ascii_lowercase().contains(needle)
        {
            continue;
        }
        let d = dist_3d(pos, go.world().position());
        if best.is_none_or(|(_, best_d)| d < best_d) {
            best = Some((guid, d));
        }
    }
    best
}

/// `.gobject delete [guid]` (`391`).
pub(super) fn handle_gobject_delete<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let Some((map_id, instance_id, pos, _, _)) = gm_location(host) else {
        return "Player location unavailable.".to_string();
    };
    let tokens = tokenize_gm_args_like_cpp(args);
    let filter = tokens.first().map(String::as_str);
    let Some(mgr) = host.core().canonical_map_manager.as_ref() else {
        return "Map manager unavailable.".to_string();
    };
    let Ok(mut guard) = mgr.lock() else {
        return "Map manager lock unavailable.".to_string();
    };
    let Some(managed) = guard.find_map_mut(map_id, instance_id) else {
        return "Current map unavailable.".to_string();
    };
    let Some((guid, _)) = find_target_gameobject(managed.map(), pos, filter) else {
        return "No matching GameObject found on current map.".to_string();
    };
    if managed
        .map_mut()
        .remove_from_map_like_cpp(guid, true)
        .is_ok()
    {
        format!("GameObject (GUID: {}) deleted from map.", guid.counter())
    } else {
        format!(
            "GameObject (GUID: {}) could not be removed.",
            guid.counter()
        )
    }
}

/// `.gobject near [distance]` (`394`).
pub(super) fn handle_gobject_near<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let max_dist = tokenize_gm_args_like_cpp(args)
        .first()
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|d| *d > 0.0 && *d <= 500.0)
        .unwrap_or(10.0);
    let Some((map_id, instance_id, pos, _, _)) = gm_location(host) else {
        return "Player location unavailable.".to_string();
    };
    let Some(mgr) = host.core().canonical_map_manager.as_ref() else {
        return "Map manager unavailable.".to_string();
    };
    let Ok(guard) = mgr.lock() else {
        return "Map manager lock unavailable.".to_string();
    };
    let Some(managed) = guard.find_map(map_id, instance_id) else {
        return "Current map unavailable.".to_string();
    };
    let map = managed.map();
    let mut nearby: Vec<(f32, u32, i64, String)> = map
        .typed_game_object_guids_like_cpp()
        .into_iter()
        .filter_map(|guid| {
            let go = map.get_typed_game_object(guid)?;
            let d = dist_3d(pos, go.world().position());
            (d <= max_dist).then(|| {
                (
                    d,
                    go.world().object().entry(),
                    guid.counter(),
                    go.world().name().to_owned(),
                )
            })
        })
        .collect();
    nearby.sort_by(|a, b| a.0.total_cmp(&b.0));
    if nearby.is_empty() {
        return format!("No GameObjects found within {max_dist:.1} yards.");
    }
    let mut lines = vec![format!(
        "Found {} GameObject(s) within {max_dist:.1} yards:",
        nearby.len()
    )];
    for (d, entry, guid, name) in nearby.into_iter().take(25) {
        lines.push(format!("  GUID={guid} Entry={entry} '{name}' ({d:.2}y)"));
    }
    lines.join("\n")
}

/// `.gobject target [entry|name]` (`398`).
pub(super) fn handle_gobject_target<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let Some((map_id, instance_id, pos, _, _)) = gm_location(host) else {
        return "Player location unavailable.".to_string();
    };
    let tokens = tokenize_gm_args_like_cpp(args);
    let filter = tokens.first().map(String::as_str);
    let Some(mgr) = host.core().canonical_map_manager.as_ref() else {
        return "Map manager unavailable.".to_string();
    };
    let Ok(guard) = mgr.lock() else {
        return "Map manager lock unavailable.".to_string();
    };
    let Some(managed) = guard.find_map(map_id, instance_id) else {
        return "Current map unavailable.".to_string();
    };
    let Some((guid, d)) = find_target_gameobject(managed.map(), pos, filter) else {
        return "No matching GameObject found on current map.".to_string();
    };
    let Some(go) = managed.map().get_typed_game_object(guid) else {
        return "GameObject unavailable.".to_string();
    };
    let gpos = go.world().position();
    format!(
        "GameObject '{}' (GUID: {}, Entry: {}, Type: {}, State: {}) at ({:.2}, {:.2}, {:.2}, dist {:.2}y).",
        go.world().name(),
        guid.counter(),
        go.world().object().entry(),
        go.data().type_id,
        go.data().state,
        gpos.x,
        gpos.y,
        gpos.z,
        d
    )
}

/// `.gobject activate [guid]` (`388`).
pub(super) fn handle_gobject_activate<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let Some((map_id, instance_id, pos, _, actor_guid)) = gm_location(host) else {
        return "Player location unavailable.".to_string();
    };
    let tokens = tokenize_gm_args_like_cpp(args);
    let filter = tokens.first().map(String::as_str);
    let Some(mgr) = host.core().canonical_map_manager.as_ref() else {
        return "Map manager unavailable.".to_string();
    };
    let Ok(mut guard) = mgr.lock() else {
        return "Map manager lock unavailable.".to_string();
    };
    let Some(managed) = guard.find_map_mut(map_id, instance_id) else {
        return "Current map unavailable.".to_string();
    };
    let Some((guid, _)) = find_target_gameobject(managed.map(), pos, filter) else {
        return "No matching GameObject found on current map.".to_string();
    };
    let now_ms = unix_now_ms_like_cpp() as i64;
    let activated = managed
        .map_mut()
        .get_typed_game_object_mut(guid)
        .is_some_and(|go| go.use_door_or_button_like_cpp(0, false, Some(actor_guid), now_ms));
    if activated {
        format!("Activated GameObject (GUID: {}).", guid.counter())
    } else {
        format!(
            "GameObject (GUID: {}) could not be activated.",
            guid.counter()
        )
    }
}
