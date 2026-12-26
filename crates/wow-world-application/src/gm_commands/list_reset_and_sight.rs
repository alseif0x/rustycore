// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! GM `.list`, `.reset`, `.pinfo`, `.mutehistory`, `.possess`/`.unpossess`, and
//! `.bindsight`/`.unbindsight` commands (`cs_list.cpp`, `cs_reset.cpp`, `cs_misc.cpp`, P2.235).

use std::collections::HashSet;

use wow_constants::PowerType;
use wow_core::ObjectGuid;
use wow_data::RBAC_PERM_COMMANDS_PINFO_CHECK_PERSONAL_DATA;
use wow_data::progression_rewards::NumTalentsAtLevelStore;
use wow_data::spell::aura_types::SPELL_AURA_MOD_POSSESS;
use wow_entities::{
    BANK_SLOT_BAG_END, BANK_SLOT_BAG_START, BANK_SLOT_ITEM_START, EQUIPMENT_SLOT_END, Player,
    PlayerSpellLoadState, Unit,
};
use wow_map::map::{Map, PlayerSetViewpointStatusLikeCpp};
use wow_packet::ServerPacket;
use wow_packet::packets::combat::PowerUpdate;
use wow_packet::packets::misc::{LevelUpInfo, TalentGroupInfoLikeCpp, UpdateTalentData};
use wow_packet::packets::trainer::UnlearnedSpells;
use wow_packet::packets::update::{
    ActivePlayerDataValuesUpdate, UnitDataValuesDeltaUpdate, UpdateObject,
};
use wow_world_core::account_mute_registry as mute_reg;
use wow_world_core::entity_update_bridge::player_values_update_to_update_object as to_update_obj;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory as dir;
use wow_world_core::session::{
    SessionCore, SessionHubHostLikeCpp, primary_power_type_for_player_class_like_cpp,
};
use wow_world_core::world_ops_runtime::global_world_ops_control_like_cpp as world_ops;
use wow_world_entities::charm_possess_runtime as charm;
use wow_world_inventory::{
    VendorSessionHostLikeCpp, primary_max_power_for_class_like_cpp,
    stats_application_cx_from_hub_like_cpp,
};
use wow_world_social::command_parser::{
    parse_id_or_hyperlink_like_cpp as parse_id, tokenize_gm_args_like_cpp as tokenize,
};
use wow_world_spell::{
    SpellbookHostLikeCpp, TalentHostLikeCpp, remove_known_spell_like_cpp,
    remove_represented_active_talent_side_effects_like_cpp,
};

macro_rules! try_reply {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(err) => return err,
        }
    };
}

struct SelfCtx {
    me: ObjectGuid,
    sel: ObjectGuid,
    mid: u32,
    iid: u32,
    farsight: ObjectGuid,
    charmed: Option<ObjectGuid>,
}

fn self_ctx(core: &SessionCore) -> Option<SelfCtx> {
    core.with_owned_player_like_cpp(|p| {
        let w = p.unit().world();
        SelfCtx {
            me: p.guid(),
            sel: p.unit().data().target,
            mid: w.map_id(),
            iid: w.instance_id(),
            farsight: p.active_data().farsight_object,
            charmed: p.unit().subsystems().control.charmed_guid,
        }
    })
}

fn parse_list_entry_and_limit(
    args: &str,
    kind: &str,
    syntax: &str,
) -> Result<(u32, usize), String> {
    let tokens = tokenize(args);
    let entry = tokens
        .first()
        .and_then(|t| parse_id(t, kind))
        .ok_or_else(|| syntax.to_string())?;
    let limit = match tokens.get(1) {
        None => 10,
        Some(raw) => raw
            .parse()
            .ok()
            .filter(|&n| n > 0)
            .ok_or("Count must be a positive integer.")?,
    };
    Ok((entry, limit))
}

fn resolve_target_player<H: SessionHubHostLikeCpp>(
    host: &H,
    args: &str,
) -> Result<(ObjectGuid, bool), String> {
    let core = host.core();
    let me_guid = core.player_guid();
    if let Some(name) = tokenize(args).into_iter().next() {
        let p = dir::online_who_players_from_core_like_cpp(core)
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(&name))
            .ok_or_else(|| format!("Player '{name}' is not online."))?;
        return Ok((p.guid, Some(p.guid) == me_guid));
    }
    let ctx = self_ctx(core).ok_or("Player state unavailable.")?;
    Ok(if ctx.sel.is_player() {
        (ctx.sel, ctx.sel == ctx.me)
    } else {
        (ctx.me, true)
    })
}

fn mutate_target_player<H: SessionHubHostLikeCpp, R>(
    host: &H,
    guid: ObjectGuid,
    is_self: bool,
    mut f: impl FnMut(&mut Player, u16) -> R,
) -> Option<R> {
    let core = host.core();
    if is_self {
        return core.with_owned_player_mut_like_cpp(|p| f(p, p.unit().world().map_id() as u16));
    }
    let mut guard = core.canonical_map_manager.as_ref()?.lock().ok()?;
    let mut out = None;
    guard.do_for_all_maps_mut(|m| {
        let mid = m.map_id() as u16;
        if out.is_none()
            && let Some(p) = m.map_mut().get_typed_player_mut(guid)
        {
            out = Some(f(p, mid));
        }
    });
    out
}

fn visit_online_players_mut(core: &SessionCore, mut f: impl FnMut(&mut Player, u16)) {
    let mut seen = HashSet::new();
    if let Some(mgr) = core.canonical_map_manager.as_ref()
        && let Ok(mut guard) = mgr.lock()
    {
        guard.do_for_all_maps_mut(|m| {
            let mid = m.map_id() as u16;
            for g in m.map().typed_combat_unit_guids_like_cpp() {
                if g.is_player()
                    && let Some(p) = m.map_mut().get_typed_player_mut(g)
                {
                    seen.insert(g);
                    f(p, mid);
                }
            }
        });
    }
    if core.player_guid().is_none_or(|g| !seen.contains(&g)) {
        let _ = core.with_owned_player_mut_like_cpp(|p| f(p, p.unit().world().map_id() as u16));
    }
}

fn send_to_guid<H: SessionHubHostLikeCpp>(host: &H, guid: ObjectGuid, realm: bool, bytes: Vec<u8>) {
    let core = host.core();
    match (Some(guid) == core.player_guid(), realm) {
        (true, true) => core.send_raw_packet_realm(&bytes),
        (true, false) => core.send_raw_packet(&bytes),
        (false, true) => {
            let _ = dir::send_realm_packet_to_guids_from_core_like_cpp(core, &[guid], &bytes);
        }
        (false, false) => {
            let _ = dir::send_online_packet_from_core_like_cpp(core, guid, bytes);
        }
    }
}

fn slot_loc(s: u8) -> &'static str {
    match s {
        0..EQUIPMENT_SLOT_END => "[equipped]",
        BANK_SLOT_ITEM_START..BANK_SLOT_BAG_END => "[in bank]",
        _ => "[in inventory]",
    }
}

fn apply_fallback_base_stats(
    player: &mut Player,
    store: Option<&wow_data::PlayerStatsStore>,
) -> (u64, PowerType, i32) {
    let (r, c) = (player.race_like_cpp(), player.class_like_cpp());
    let l = player.level_like_cpp().max(1);
    let lvl = u64::from(l);
    let (stats, hp, mana) = match store.and_then(|s| s.get(r, c, l)) {
        Some(row) => {
            let sta = u64::from(row.stamina);
            let hp = (20 + lvl * 15 + sta.saturating_sub(20) * 10 + sta.min(20)).max(1);
            let mana = i64::from(row.base_mana) + i64::from(row.intellect.saturating_sub(20)) * 15;
            (row.primary_stats_like_cpp().map(i32::from), hp, mana)
        }
        None => {
            let base = (18 + i32::from(l) * 2).max(1);
            ([base; 5], 50 + lvl * 20, 100 + lvl as i64 * 30)
        }
    };
    let pt = primary_power_type_for_player_class_like_cpp(c);
    let max_pw = primary_max_power_for_class_like_cpp(c, mana).max(0);
    let is_mana = pt == PowerType::Mana;
    let mut eff = *player.effective_combat_stats_like_cpp();
    eff.stats = stats;
    eff.base_health = hp.min(i32::MAX as u64) as i32;
    eff.max_health = hp as i64;
    eff.base_mana = if is_mana { max_pw } else { 0 };
    eff.max_mana = if is_mana { i64::from(max_pw) } else { 0 };
    player.replace_effective_combat_stats_like_cpp(eff);
    let u = player.unit_mut();
    u.set_max_health(hp);
    if u.is_alive() {
        u.set_health(hp);
    }
    u.set_max_power(pt, max_pw);
    let cur = u.get_power(pt).clamp(0, max_pw);
    let pw = if is_mana { max_pw } else { cur };
    u.set_power(pt, pw);
    (hp, pt, pw)
}

fn recalc_self_or_deliver_stats<H: VendorSessionHostLikeCpp>(
    host: &mut H,
    guid: ObjectGuid,
    is_self: bool,
    map_id: u16,
    level_up: bool,
    remote_vitals: Option<(u64, PowerType, i32)>,
) {
    let store = host.hub_ref().catalogs.player_stats.clone();
    let vitals = if is_self {
        let ok = {
            let (inv, hub) = host.split_inventory_mut();
            let mut cx = stats_application_cx_from_hub_like_cpp(hub, inv);
            if level_up {
                let can = cx.can_calculate_current_stats();
                if can {
                    cx.send_level_up_stat_update_like_cpp();
                }
                can
            } else {
                cx.send_stat_update_like_cpp()
            }
        };
        if ok {
            None
        } else {
            host.core()
                .with_owned_player_mut_like_cpp(|p| apply_fallback_base_stats(p, store.as_deref()))
        }
    } else {
        remote_vitals
    };
    if let Some((hp, pt, pw)) = vitals {
        let mut v = UnitDataValuesDeltaUpdate::default();
        v.unit_data_mask[0] = (1 << 0) | (1 << 17) | (1 << 18);
        (v.health, v.max_health) = (hp as i64, hp as i64);
        let hp_bytes = UpdateObject::unit_values_update(guid, map_id, v).to_bytes();
        send_to_guid(host, guid, false, hp_bytes);
        let pw_pkt = PowerUpdate {
            guid,
            powers: vec![(pw, pt as u8)],
        };
        send_to_guid(host, guid, true, pw_pkt.to_bytes());
    }
}

fn clear_player_spells_in_place(player: &mut Player) -> Vec<u32> {
    let mut rt = player.spell_runtime_like_cpp().clone();
    let complete = rt.rows_complete_like_cpp();
    let mut removed = Vec::new();
    for sid in rt.known_spells_like_cpp().to_vec() {
        let f = rt.forget_known_spell_like_cpp(sid);
        if complete && f.was_dependent {
            rt.remove_row_like_cpp(sid);
        } else if complete && let Some(r) = rt.row_mut_like_cpp(sid) {
            (r.active, r.disabled, r.dependent, r.favorite) = (false, false, false, false);
            r.state = PlayerSpellLoadState::Removed;
        }
        if let Ok(u) = u32::try_from(sid) {
            removed.push(u);
        }
    }
    player.replace_spell_runtime_like_cpp(rt);
    removed
}

fn reset_player_talents_in_place(
    player: &mut Player,
    num_talents: Option<&NumTalentsAtLevelStore>,
) -> (Vec<(u32, u8)>, i32, UpdateTalentData) {
    let mut rt = player.talent_runtime_like_cpp().clone();
    let active_group = rt.active_group_like_cpp();
    let mut tgroups = rt.talent_groups_snapshot_like_cpp();
    let cleared = tgroups
        .get_mut(usize::from(active_group))
        .map(|g| std::mem::take(g).into_iter().collect())
        .unwrap_or_default();
    rt.replace_talent_groups_like_cpp(tgroups);
    let gcount = (1 + usize::from(rt.bonus_groups_like_cpp())).min(2);
    let glyphs = rt.glyph_groups_snapshot_like_cpp();
    player.replace_talent_runtime_like_cpp(rt);
    let (lvl, cls) = (player.level_like_cpp(), player.class_like_cpp());
    let base = num_talents.map_or_else(
        || u32::from(lvl.saturating_sub(9)),
        |s| s.num_talents_at_level_like_cpp(u32::from(lvl), cls),
    );
    let pts = player.refresh_represented_talent_points_like_cpp(base, |_, _| true);
    let groups = glyphs
        .into_iter()
        .take(gcount)
        .map(|glyph_ids| TalentGroupInfoLikeCpp {
            spec_id: 2,
            talents: Vec::new(),
            glyph_ids,
        })
        .collect();
    let pkt = UpdateTalentData {
        unspent_talent_points: pts.max(0) as u32,
        active_group,
        groups,
        is_pet_talents: false,
    };
    (cleared, pts, pkt)
}

fn clear_viewpoint_on_map(map: &mut Map, me: ObjectGuid, prev: ObjectGuid) {
    let rem = map.apply_player_set_viewpoint_unit_like_cpp(me, prev, false, None);
    if rem.status == PlayerSetViewpointStatusLikeCpp::Removed {
        return;
    }
    if prev.is_player()
        && let Some(tp) = map.get_typed_player_mut(prev)
    {
        let _ = tp.unit_mut().remove_player_from_vision_like_cpp(me);
    }
    if let Some(p) = map.get_typed_player_mut(me) {
        p.set_farsight_object_like_cpp(ObjectGuid::EMPTY);
    }
}

fn unit_auras_snapshot(u: &Unit) -> (String, Vec<(u8, i32, u8, i32, ObjectGuid)>) {
    let a = &u.subsystems().auras;
    let mut rows = Vec::new();
    for x in a.runtime_applications_like_cpp().values() {
        rows.push((
            x.slot,
            x.spell_id,
            x.stack_count,
            x.duration_remaining,
            x.caster_guid,
        ));
    }
    if rows.is_empty() {
        for x in &a.applied_auras {
            rows.push((x.slot, x.spell_id as i32, 1, -1, x.caster_guid));
        }
    }
    rows.sort_by_key(|r| (r.0, r.1));
    (u.world().name().to_owned(), rows)
}

/// `.list item <item_id|link> [max_count]` (`438`).
pub(super) fn handle_list_item<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let syntax = "Syntax: .list item <item_id|link> [max_count]";
    let (item_id, max_count) = try_reply!(parse_list_entry_and_limit(args, "item", syntax));
    let mut matches = Vec::new();
    visit_online_players_mut(host.core(), |p, _| {
        let (og, rt) = (p.guid(), p.inventory_runtime_like_cpp());
        let (pg, name) = (og.counter(), p.unit().world().name().to_owned());
        let buyback: HashSet<_> = rt.buyback_items().values().map(|i| i.guid).collect();
        let bank_bags: HashSet<_> = (BANK_SLOT_BAG_START..BANK_SLOT_BAG_END)
            .filter_map(|s| p.inventory().bag_at(s).map(|b| b.bag_guid))
            .collect();
        let mut seen = HashSet::new();
        let mut push = |g: ObjectGuid, qty: u32, loc: &'static str| {
            let ig = g.counter();
            let line = format!("  ItemGUID={ig} Count={qty} Owner={name} (GUID: {pg}) {loc}");
            matches.push((pg, ig, qty, line));
        };
        for (&g, item) in rt.item_objects() {
            if buyback.contains(&g) || item.object().entry() != item_id {
                continue;
            }
            seen.insert(g);
            let c = item.container_guid();
            let loc = if c == og || c.is_empty() {
                slot_loc(item.slot())
            } else if bank_bags.contains(&c) {
                "[in bank]"
            } else {
                "[in bag]"
            };
            push(g, item.count().max(1), loc);
        }
        for (&slot, inv) in rt.inventory_items() {
            if inv.entry_id == item_id && seen.insert(inv.guid) {
                push(inv.guid, 1, slot_loc(slot));
            }
        }
    });
    if matches.is_empty() {
        return format!("No items with entry {item_id} found on online players.");
    }
    matches.sort_by_key(|m| (m.0, m.1));
    let qty: u32 = matches.iter().map(|m| m.2).sum();
    let hdr = format!(
        "Found {qty}x item {item_id} across {} stack(s) on online players:",
        matches.len()
    );
    let mut lines = vec![hdr];
    lines.extend(matches.into_iter().take(max_count).map(|m| m.3));
    lines.join("\n")
}

/// `.list creature <entry> [max_count]` (`437`) and `.list object <entry> [max_count]` (`439`).
pub(super) fn handle_list_world_spawns<H: SessionHubHostLikeCpp>(
    host: &H,
    creatures: bool,
    args: &str,
) -> String {
    let (kind, label, cmd) = if creatures {
        ("creature_entry", "creature", "creature")
    } else {
        ("gameobject_entry", "GameObject", "object")
    };
    let syntax = format!("Syntax: .list {cmd} <entry> [max_count]");
    let (entry, max_count) = try_reply!(parse_list_entry_and_limit(args, kind, &syntax));
    let mut found = Vec::new();
    if let Some(mgr) = host.core().canonical_map_manager.as_ref()
        && let Ok(guard) = mgr.lock()
    {
        guard.do_for_all_maps(|m| {
            let (mid, map) = (m.map_id(), m.map());
            let mut push = |g: ObjectGuid, sid: u64, pos: wow_core::Position, name: &str, tag| {
                let (gc, x, y, z) = (g.counter(), pos.x, pos.y, pos.z);
                let l = format!(
                    "  SpawnId={sid} GUID={gc} '{name}' Map={mid} ({x:.2}, {y:.2}, {z:.2}){tag}"
                );
                found.push((mid, gc, l));
            };
            if creatures {
                for g in map.admitted_creature_guids_like_cpp() {
                    if let Some(c) = map.get_typed_creature(g)
                        && c.entry() == entry
                    {
                        let w = c.unit().world();
                        let tag = [" [dead]", " [alive]"][usize::from(c.unit().is_alive())];
                        push(g, c.spawn_id(), w.position(), w.name(), tag);
                    }
                }
            } else {
                for g in map.typed_game_object_guids_like_cpp() {
                    if let Some(go) = map.get_typed_game_object(g)
                        && go.world().object().entry() == entry
                    {
                        let w = go.world();
                        push(g, go.spawn_id(), w.position(), w.name(), "");
                    }
                }
            }
        });
    }
    if found.is_empty() {
        return format!("No {label}s found with entry {entry}.");
    }
    found.sort_by_key(|(mid, g, _)| (*mid, *g));
    let mut lines = vec![format!(
        "Found {} {label}(s) with entry {entry}:",
        found.len()
    )];
    lines.extend(found.into_iter().take(max_count).map(|(_, _, line)| line));
    lines.join("\n")
}

/// `.list auras [id <spell_id>|name <part>]` (`440`).
pub(super) fn handle_list_auras<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let tokens = tokenize(args);
    let (fid, fname) = match tokens.as_slice() {
        [k, v, ..] if k.eq_ignore_ascii_case("id") => (v.parse::<i32>().ok(), None),
        [k, v, ..] if k.eq_ignore_ascii_case("name") => (None, Some(v.to_ascii_lowercase())),
        _ => (None, None),
    };
    let core = host.core();
    let Some(ctx) = self_ctx(core) else {
        return "Player state unavailable.".into();
    };
    let target = if ctx.sel.is_empty() { ctx.me } else { ctx.sel };
    let snap = if target == ctx.me {
        core.with_owned_player_like_cpp(|p| unit_auras_snapshot(p.unit()))
    } else {
        core.canonical_map_manager.as_ref().and_then(|mgr| {
            let guard = mgr.lock().ok()?;
            let map = guard.find_map(ctx.mid, ctx.iid)?.map();
            let u = if target.is_player() {
                map.get_typed_player(target).map(Player::unit)
            } else if target.is_pet() {
                map.get_typed_pet(target).map(|p| p.creature().unit())
            } else {
                map.get_typed_creature(target)
                    .map(wow_entities::Creature::unit)
            };
            u.map(unit_auras_snapshot)
        })
    };
    let Some((name, auras)) = snap else {
        return "Target unit not found on current map.".into();
    };
    let store = host.hub_ref().catalogs.spell_store();
    let mut lines = Vec::new();
    for (slot, sid, stacks, dur, caster) in auras {
        if fid.is_some_and(|id| id != sid) {
            continue;
        }
        let sname = u32::try_from(sid)
            .ok()
            .and_then(|id| store?.spell_names_like_cpp().get(&id))
            .map_or("<unknown>", String::as_str);
        if fname
            .as_ref()
            .is_some_and(|n| !sname.to_ascii_lowercase().contains(n))
        {
            continue;
        }
        let cg = caster.counter();
        lines.push(format!(
            "  Slot={slot} Spell={sid} ({sname}) Stacks={stacks} Duration={dur}ms Caster={cg}"
        ));
    }
    if lines.is_empty() {
        format!("Target '{name}' has no matching active auras.")
    } else {
        format!(
            "Target '{name}' has {} active aura(s):\n{}",
            lines.len(),
            lines.join("\n")
        )
    }
}

/// `.reset level [player]` (`713`).
pub(super) fn handle_reset_level<H: VendorSessionHostLikeCpp + TalentHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let (guid, is_self) = try_reply!(resolve_target_player(host, args));
    let hub = host.hub_ref();
    let stats_store = hub.catalogs.player_stats.clone();
    let num_talents = hub.catalogs.num_talents_at_level_store.clone();
    let fb_xp = hub.resolved_player_xp_for_level_like_cpp(1).unwrap_or(400);
    let Some((name, old, map_id, vitals)) = mutate_target_player(host, guid, is_self, |p, mid| {
        let old = p.level_like_cpp();
        let next_xp = p.player_xp_for_level_like_cpp(1).unwrap_or(fb_xp);
        p.unit_mut().set_level(1);
        p.set_xp(0);
        p.set_next_level_xp(next_xp as i32);
        let vitals = (!is_self).then(|| {
            let base = num_talents.as_deref().map_or(0, |s| {
                s.num_talents_at_level_like_cpp(1, p.class_like_cpp())
            });
            let _ = p.refresh_represented_talent_points_like_cpp(base, |_, _| true);
            apply_fallback_base_stats(p, stats_store.as_deref())
        });
        (p.unit().world().name().to_owned(), old, mid, vitals)
    }) else {
        return "Target player not found on any active map.".into();
    };
    if is_self {
        host.refresh_represented_talent_points_like_cpp();
    }
    recalc_self_or_deliver_stats(host, guid, is_self, map_id, true, vitals);
    let lvl = LevelUpInfo {
        level: 1,
        health_delta: 0,
        power_delta: [0; 10],
        stat_delta: [0; 5],
        num_new_talents: 0,
    };
    send_to_guid(host, guid, true, lvl.to_bytes());
    let mut delta = UnitDataValuesDeltaUpdate::default();
    delta.unit_data_mask[0] = (1 << 0) | (1 << 24);
    delta.level = 1;
    let lvl_bytes = UpdateObject::unit_values_update(guid, map_id, delta).to_bytes();
    send_to_guid(host, guid, false, lvl_bytes.clone());
    if is_self {
        host.hub_ref()
            .broadcast_to_movement_set_like_cpp(lvl_bytes, false);
    }
    format!("Reset {name}'s level from {old} to 1.")
}

/// `.reset spells [player]` (`714`).
pub(super) fn handle_reset_spells<H: SpellbookHostLikeCpp>(host: &mut H, args: &str) -> String {
    let (guid, is_self) = try_reply!(resolve_target_player(host, args));
    let (name, count) = if is_self {
        let Some((n, spells)) = host.core().with_owned_player_like_cpp(|p| {
            let name = p.unit().world().name().to_owned();
            (
                name,
                p.spell_runtime_like_cpp().known_spells_like_cpp().to_vec(),
            )
        }) else {
            return "Player state unavailable.".into();
        };
        for &sid in &spells {
            remove_known_spell_like_cpp(host, sid);
        }
        (n, spells.len())
    } else {
        let Some((n, rem)) = mutate_target_player(host, guid, false, |p, _| {
            (
                p.unit().world().name().to_owned(),
                clear_player_spells_in_place(p),
            )
        }) else {
            return "Target player not found on any active map.".into();
        };
        let c = rem.len();
        if !rem.is_empty() {
            let pkt = UnlearnedSpells {
                spell_ids: rem,
                suppress_messaging: false,
            };
            send_to_guid(host, guid, false, pkt.to_bytes());
        }
        (n, c)
    };
    format!("Reset spells for {name} (removed {count} spell(s)).")
}

/// `.reset stats [player]` (`715`).
pub(super) fn handle_reset_stats<H: VendorSessionHostLikeCpp>(host: &mut H, args: &str) -> String {
    let (guid, is_self) = try_reply!(resolve_target_player(host, args));
    let store = host.hub_ref().catalogs.player_stats.clone();
    let Some((name, map_id, vitals)) = mutate_target_player(host, guid, is_self, |p, mid| {
        let v = (!is_self).then(|| apply_fallback_base_stats(p, store.as_deref()));
        (p.unit().world().name().to_owned(), mid, v)
    }) else {
        return "Target player not found on any active map.".into();
    };
    recalc_self_or_deliver_stats(host, guid, is_self, map_id, false, vitals);
    format!("Reset stats for {name}.")
}

/// `.reset talents [player]` (`716`).
pub(super) fn handle_reset_talents<H: TalentHostLikeCpp>(host: &mut H, args: &str) -> String {
    let (guid, is_self) = try_reply!(resolve_target_player(host, args));
    let num_talents = host.hub_ref().catalogs.num_talents_at_level_store.clone();
    let Some((name, cleared, pts, fb_pkt, upd)) =
        mutate_target_player(host, guid, is_self, |p, mid| {
            let (c, pts, pkt) = reset_player_talents_in_place(p, num_talents.as_deref());
            let upd = to_update_obj(guid, mid, &p.values_update(true));
            (p.unit().world().name().to_owned(), c, pts, pkt, upd)
        })
    else {
        return "Target player not found on any active map.".into();
    };
    let count = cleared.len();
    let pkt = if is_self {
        for (tid, rank) in cleared {
            remove_represented_active_talent_side_effects_like_cpp(host, tid, rank);
        }
        if num_talents.is_some() {
            host.refresh_represented_talent_points_like_cpp();
        }
        host.hub_ref()
            .resolved_update_talent_data_packet_like_cpp()
            .unwrap_or(fb_pkt)
    } else {
        fb_pkt
    };
    send_to_guid(host, guid, false, pkt.to_bytes());
    if let Some(upd) = upd {
        send_to_guid(host, guid, false, upd.to_bytes());
    }
    format!("Reset talents for {name} (cleared {count} talent(s), {pts} point(s) available).")
}

/// `.reset all <spells|talents>` (`717`).
pub(super) fn handle_reset_all<H: SessionHubHostLikeCpp>(host: &mut H, args: &str) -> String {
    let mode = args.trim().to_ascii_lowercase();
    if mode != "spells" && mode != "talents" {
        return "Syntax: .reset all <spells|talents>".into();
    }
    let num_talents = host.hub_ref().catalogs.num_talents_at_level_store.clone();
    let (mut deliveries, mut count) = (Vec::new(), 0_usize);
    visit_online_players_mut(host.core(), |p, mid| {
        let guid = p.guid();
        count += 1;
        if mode == "spells" {
            let spell_ids = clear_player_spells_in_place(p);
            if !spell_ids.is_empty() {
                let pkt = UnlearnedSpells {
                    spell_ids,
                    suppress_messaging: false,
                };
                deliveries.push((guid, pkt.to_bytes()));
            }
        } else {
            let (_, _, pkt) = reset_player_talents_in_place(p, num_talents.as_deref());
            deliveries.push((guid, pkt.to_bytes()));
            if let Some(u) = to_update_obj(guid, mid, &p.values_update(true)) {
                deliveries.push((guid, u.to_bytes()));
            }
        }
    });
    for (guid, bytes) in deliveries {
        send_to_guid(host, guid, false, bytes);
    }
    format!("Reset {mode} for {count} online player(s).")
}

/// `.pinfo [player]` (`517`).
pub(super) async fn handle_pinfo<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let core = host.core();
    let explicit = tokenize(args).into_iter().next();
    let online = dir::online_who_players_from_core_like_cpp(core);
    let hit = match explicit {
        Some(ref name) => online
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name)),
        None => self_ctx(core)
            .filter(|c| c.sel.is_player())
            .map(|c| c.sel)
            .or_else(|| core.player_guid())
            .and_then(|g| online.into_iter().find(|p| p.guid == g)),
    };
    let (name, guid_c, acc_id, sec, char_line) = if let Some(t) = hit {
        if t.security > core.security {
            return "You cannot inspect a player with higher security level.".into();
        }
        let cl = format!("Level: {} | Map: {} Zone: {}", t.level, t.map_id, t.zone_id);
        (t.name, t.guid.counter(), t.account_id, t.security, Some(cl))
    } else if let Some(ref name) = explicit {
        let Some(port) = mute_reg::global_account_moderation_port_like_cpp() else {
            return format!("Player '{name}' is not online.");
        };
        let Some(id) = port
            .resolve_character_account_id_by_name_like_cpp(name.clone())
            .await
        else {
            return format!("Player '{name}' not found.");
        };
        (name.clone(), 0, id, 0, None)
    } else if let Some((n, g, cl)) = core.with_owned_player_like_cpp(|p| {
        let (w, l) = (p.unit().world(), p.level_like_cpp());
        (
            w.name().to_owned(),
            p.guid().counter(),
            format!("Level: {l} | Map: {} Zone: {}", w.map_id(), w.zone_id()),
        )
    }) {
        (n, g, core.account_id, core.security, Some(cl))
    } else {
        return "Player state unavailable.".into();
    };
    let can_p = host
        .hub_ref()
        .has_rbac_permission_like_cpp(RBAC_PERM_COMMANDS_PINFO_CHECK_PERSONAL_DATA);
    let db = match world_ops().persistence_port_like_cpp() {
        Some(p) => p
            .query_account_pinfo_like_cpp(acc_id, i32::from(core.realm_id()))
            .await
            .ok()
            .flatten(),
        None => None,
    };
    let mut lines = vec![format!(
        "Player {name} (GUID: {guid_c}, Account: {acc_id}, GM Level: {sec})"
    )];
    if let Some(ref r) = db {
        lines.push(format!(
            "Account: {} (ID: {acc_id}), Security: {}, Locked: {}, Failed Logins: {}, OS: {}",
            r.username, r.security_level, r.locked, r.failed_logins, r.os
        ));
        let personal = if can_p && core.security >= r.security_level {
            format!(
                "Email: {} | Last IP: {} | Last Login: {}",
                r.email, r.last_ip, r.last_login
            )
        } else {
            "Email: <unauthorized> | Last IP: <unauthorized> | Last Login: <unauthorized>".into()
        };
        lines.push(personal);
        if let Some(ref ban) = r.active_ban_summary {
            lines.push(format!("Banned: {ban}"));
        }
    }
    let now = unix_now();
    let live = mute_reg::live_account_mute_time_like_cpp(acc_id);
    let self_m = (acc_id == core.account_id)
        .then(|| mute_reg::effective_mute_time_from_core_like_cpp(core))
        .filter(|&t| t != 0);
    let db_m = db.as_ref().map(|d| d.mute_time).filter(|&t| t != 0);
    let eff = live.or(db_m).or(self_m).unwrap_or(0);
    let mute = if eff > now {
        let (re, by) = db
            .as_ref()
            .map_or(("", ""), |d| (d.mute_reason.as_str(), d.mute_by.as_str()));
        format!(
            "Muted: YES ({}s remaining, reason='{re}', by='{by}')",
            eff - now
        )
    } else if eff < 0 {
        format!("Muted: YES ({}s on next login)", eff.unsigned_abs())
    } else {
        "Muted: No".into()
    };
    lines.push(mute);
    if let Some(cl) = char_line {
        lines.push(cl);
    }
    lines.join("\n")
}

/// `.mutehistory <account_or_player>` (`632`).
pub(super) async fn handle_mutehistory<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let Some(target) = tokenize(args).into_iter().next() else {
        return "Syntax: .mutehistory <account_or_player>".into();
    };
    let mut acc_id = target.parse::<u32>().ok().or_else(|| {
        dir::online_who_players_from_core_like_cpp(host.core())
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(&target))
            .map(|p| p.account_id)
    });
    if acc_id.is_none()
        && let Some(p) = mute_reg::global_account_moderation_port_like_cpp()
    {
        acc_id = match p
            .resolve_account_id_by_username_like_cpp(target.clone())
            .await
        {
            Some(id) => Some(id),
            None => {
                p.resolve_character_account_id_by_name_like_cpp(target.clone())
                    .await
            }
        };
    }
    let Some(acc_id) = acc_id else {
        return format!("Account or player '{target}' not found.");
    };
    let Some(port) = world_ops().persistence_port_like_cpp() else {
        return "Mute history persistence is unavailable.".into();
    };
    match port.query_account_mute_history_like_cpp(acc_id).await {
        Err(err) => format!("Failed to query mute history for account {acc_id}: {err}"),
        Ok(rows) if rows.is_empty() => "No mute history found.".into(),
        Ok(rows) => {
            let hdr = format!(
                "Mute history for '{target}' (account {acc_id}, {} entry/entries):",
                rows.len()
            );
            let mut lines = vec![hdr];
            for r in rows {
                let (d, m, re, by) = (r.mute_date_unix, r.mute_time_minutes, r.reason, r.muted_by);
                lines.push(format!("  Date={d} Duration={m}m Reason='{re}' By={by}"));
            }
            lines.join("\n")
        }
    }
}

/// `.possess` (`519`) and `.unpossess` (`533`).
pub(super) fn handle_possess<H: SessionHubHostLikeCpp>(host: &H, apply: bool) -> String {
    let core = host.core();
    let Some(ctx) = self_ctx(core) else {
        return "Player state unavailable.".into();
    };
    if apply {
        if ctx.sel.is_empty() || ctx.sel == ctx.me {
            return "You must select another unit to possess.".into();
        }
        let spells = host
            .hub_ref()
            .catalogs
            .spell_store()
            .map(std::sync::Arc::as_ref);
        let ok = charm::apply_charm_or_possess_aura_from_core_like_cpp(
            core,
            spells,
            SPELL_AURA_MOD_POSSESS,
            ctx.me,
            ctx.sel,
        );
        let verb = ["Failed to possess", "Possessing"][usize::from(ok)];
        return format!("{verb} unit (GUID: {}).", ctx.sel.counter());
    }
    let mut targets = Vec::new();
    if let Some(c) = ctx.charmed {
        if !ctx.sel.is_empty() && ctx.sel != ctx.me && ctx.sel != c {
            targets.push((ctx.sel, None));
        }
        targets.push((c, Some(ctx.me)));
    }
    targets.push((if ctx.sel.is_empty() { ctx.me } else { ctx.sel }, None));
    for (target, expected) in targets {
        if charm::remove_charm_or_possess_aura_from_core_like_cpp(core, target, expected) {
            return format!("Released possession of unit (GUID: {}).", target.counter());
        }
    }
    "No active possession to remove.".into()
}

/// `.bindsight` (`493`) and `.unbindsight` (`530`).
pub(super) fn handle_sight<H: SessionHubHostLikeCpp>(host: &H, bind: bool) -> String {
    let core = host.core();
    let Some(ctx) = self_ctx(core) else {
        return "Player state unavailable.".into();
    };
    let new_farsight = if bind {
        if ctx.sel.is_empty() || ctx.sel == ctx.me {
            return "You must select another unit to bind sight.".into();
        }
        let ok = core.canonical_map_manager.as_ref().is_some_and(|mgr| {
            let Ok(mut g) = mgr.lock() else { return false };
            let Some(m) = g.find_map_mut(ctx.mid, ctx.iid) else {
                return false;
            };
            let map = m.map_mut();
            if !ctx.farsight.is_empty() {
                clear_viewpoint_on_map(map, ctx.me, ctx.farsight);
            }
            let app = map.apply_player_set_viewpoint_unit_like_cpp(ctx.me, ctx.sel, true, None);
            if app.status == PlayerSetViewpointStatusLikeCpp::Applied {
                return true;
            }
            if ctx.sel.is_player()
                && let Some(tp) = map.get_typed_player_mut(ctx.sel)
            {
                let _ = tp.unit_mut().add_player_to_vision_like_cpp(ctx.me);
                if let Some(p) = map.get_typed_player_mut(ctx.me) {
                    p.set_farsight_object_like_cpp(ctx.sel);
                    return true;
                }
            }
            false
        });
        if !ok {
            return "Selected unit not found on current map.".into();
        }
        ctx.sel
    } else {
        if ctx.charmed.is_some() {
            return "Cannot unbind sight while possessing a unit.".into();
        }
        if ctx.farsight.is_empty() {
            return "You do not have an active viewpoint bound.".into();
        }
        if let Some(mgr) = core.canonical_map_manager.as_ref()
            && let Ok(mut g) = mgr.lock()
            && let Some(m) = g.find_map_mut(ctx.mid, ctx.iid)
        {
            clear_viewpoint_on_map(m.map_mut(), ctx.me, ctx.farsight);
        } else {
            let _ = core.with_owned_player_mut_like_cpp(|p| {
                p.set_farsight_object_like_cpp(ObjectGuid::EMPTY)
            });
        }
        ObjectGuid::EMPTY
    };
    let mut data = ActivePlayerDataValuesUpdate::default();
    data.active_player_data_mask[0] = (1 << 0) | (1 << 26);
    data.farsight_object = new_farsight;
    let pkt = UpdateObject::full_active_player_values_update(ctx.me, ctx.mid as u16, data);
    core.send_packet(&pkt);
    if bind {
        format!("Sight bound to unit (GUID: {}).", ctx.sel.counter())
    } else {
        "Sight unbound; viewpoint restored to self.".into()
    }
}
