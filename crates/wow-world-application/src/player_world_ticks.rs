// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live `Player::Update` online ticks (Wave P2.239 / `#48`): cinematic camera (`Player.cpp:925-930`),
//! BG AFK report decay (`:951, 20756-20763`), `SPELL_PVP_RULES_ENABLED` (`134735`) refresh
//! (`:953-956`), online `RestMgr::Update` (`:1005-1006`, `RestMgr.cpp:139-152`), `m_weaponChangeTimer`
//! (`:1008-1014`), `m_zoneUpdateTimer` (`:1016-1045`), `m_Played_time` (`:1072-1078`), and
//! `_instanceResetTimes` pruning (`:1116-1125`). Mutations run inside one brief `MapManager` lock.

use std::time::Instant;

use wow_core::Position;
use wow_data::AreaTriggerDb2Store;
use wow_entities::{
    CinematicFlyByFrameLikeCpp, CinematicLocationStepOutcomeLikeCpp as Step, PhaseShift, Player,
    PlayerCinematicLocationStateLikeCpp as CinLoc,
};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::AuraUpdate;
use wow_world_instances::{
    InstanceSessionHostLikeCpp, revalidate_represented_tavern_resting_with_catalog_like_cpp,
    update_zone_represented_like_cpp,
};
use wow_world_spell::player_aura_info_like_cpp;

/// C++ `SPELL_PVP_RULES_ENABLED` (`Player.h:1053`, 3.4.3).
pub const SPELL_PVP_RULES_ENABLED_LIKE_CPP: i32 = 134_735;
/// C++ `ZONE_UPDATE_INTERVAL` (`Player.cpp:136`).
pub const ZONE_UPDATE_INTERVAL_MS_LIKE_CPP: u32 = 1_000;
/// C++ `Player::EquipItem` weapon-swap cooldown (`Player.cpp:11384`).
pub const WEAPON_CHANGE_TIMER_MS_LIKE_CPP: u32 = 1_500;
/// C++ `Player::UpdateAfkReport` 5-minute window (`Player.cpp:20761`).
pub const BG_AFK_REPORT_WINDOW_SECS_LIKE_CPP: i64 = 300;
/// C++ `RestMgr::Update` base in-game bubble (`RestMgr.cpp:148`).
pub const REST_INGAME_BUBBLE_BASE_LIKE_CPP: f32 = 0.125;

const PLAYER_FLAGS_RESTING_LIKE_CPP: u32 = 0x0000_0020;

/// Transitions executed during one
/// [`tick_player_online_rest_zone_pvp_and_cinematic_like_cpp`] pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct PlayerWorldTickOutcomeLikeCpp {
    pub rest_bonus_updated: bool,
    pub zone_tick_fired: bool,
    pub afk_report_reset: bool,
    pub pvp_rules_aura_refreshed: bool,
    pub played_time_advanced_secs: u32,
    pub instance_resets_pruned: usize,
    pub weapon_timer_expired: bool,
    pub cinematic_moved: bool,
    pub cinematic_ended: bool,
}

#[derive(Default)]
struct DeferredTickEffects {
    cinematic_pos: Option<Position>,
    pvp_aura_bytes: Option<Vec<u8>>,
    rest_info_mask: u8,
    zone_snapshot: Option<(Position, PhaseShift, f32)>,
}

/// Execute online `Player::Update` rest, zone, PvP-rules aura, cinematic,
/// weapon-change, AFK-report, played-time, and instance-reset ticks.
pub fn tick_player_online_rest_zone_pvp_and_cinematic_like_cpp<H>(
    host: &mut H,
    diff_ms: u32,
    now_secs: u64,
    rate_rest_ingame: f32,
    area_trigger_db2: Option<&AreaTriggerDb2Store>,
    cinematic_frames: &[CinematicFlyByFrameLikeCpp],
    force_rest_roll: bool,
) -> PlayerWorldTickOutcomeLikeCpp
where
    H: InstanceSessionHostLikeCpp,
{
    if !host.core().player_is_strictly_in_world_like_cpp() {
        return PlayerWorldTickOutcomeLikeCpp::default();
    }
    let map_id = host.core().player_map_id_like_cpp();
    let max_lvl = host.hub_ref().config.max_player_level_config_like_cpp;
    let cfg = (map_id, max_lvl, rate_rest_ingame, force_rest_roll);
    let Some((mut out, fx)) = host.core().with_owned_player_mut_like_cpp(|p| {
        tick_player_state(p, diff_ms, now_secs, cfg, cinematic_frames)
    }) else {
        return PlayerWorldTickOutcomeLikeCpp::default();
    };

    // Strictly outside `MapManager` lock: packet delivery & zone/tavern refresh.
    if let Some(pos) = fx.cinematic_pos {
        tracing::trace!(account = host.core().account_id, ?pos, "cinematic moved");
    }
    if let Some(bytes) = fx.pvp_aura_bytes {
        host.core().send_raw_packet(&bytes);
    }
    if fx.rest_info_mask != 0 {
        host.hub_ref()
            .send_represented_rest_info_update_like_cpp(fx.rest_info_mask);
    }
    if let Some(snap) = fx.zone_snapshot {
        out.zone_tick_fired = true;
        if let Some(store) = area_trigger_db2 {
            revalidate_represented_tavern_resting_with_catalog_like_cpp(host, store);
        }
        refresh_zone_from_terrain(host, map_id, snap);
    }
    out
}

fn refresh_zone_from_terrain<H: InstanceSessionHostLikeCpp>(
    host: &mut H,
    map_id: u16,
    (pos, phase, height): (Position, PhaseShift, f32),
) {
    let Some(terrain) = host.core().live_terrain.clone() else {
        return;
    };
    let inst = host
        .core()
        .current_canonical_player_map_key_like_cpp()
        .map_or(0, |k| k.instance_id);
    let st = {
        let c = host.hub_ref().catalogs;
        let fb = |m| {
            c.map_store()
                .as_deref()
                .map_or(0, |s| u32::from(s.area_table_id_like_cpp(m)))
        };
        terrain.full_terrain_status_for_phase_like_cpp(
            u32::from(map_id),
            inst,
            &phase,
            pos.x,
            pos.y,
            pos.z,
            0,
            height,
            c.area_table_store().map(AsRef::as_ref),
            c.liquid_type_store.as_deref(),
            fb,
        )
    };
    if st.has_terrain_area_authority
        && st.area_id != 0
        && host.hub_ref().player_zone_area_like_cpp() != Some((st.zone_id, st.area_id))
    {
        let _ = update_zone_represented_like_cpp(host, st.zone_id, st.area_id);
    }
}

fn tick_player_state(
    player: &mut Player,
    diff_ms: u32,
    now_secs: u64,
    (map_id, max_lvl, rate_rest_ingame, force_rest_roll): (u16, u32, f32, bool),
    frames: &[CinematicFlyByFrameLikeCpp],
) -> (PlayerWorldTickOutcomeLikeCpp, DeferredTickEffects) {
    let mut out = PlayerWorldTickOutcomeLikeCpp::default();
    let mut fx = DeferredTickEffects::default();

    // 1-2. Cinematic location (`Player.cpp:925-930`) & AFK report decay (`:951, 20756-20763`).
    let now_i64 = i64::try_from(now_secs).unwrap_or(i64::MAX);
    let gs = player.gameplay_state_mut();
    if gs.cinematic.cinematic_id_like_cpp().is_some() {
        let step = gs
            .cinematic_location_like_cpp
            .advance_cinematic_location_like_cpp(diff_ms, true, frames);
        if let Step::MoveTo(pos) = step {
            (fx.cinematic_pos, out.cinematic_moved) = (Some(pos), true);
        } else if step == Step::ForceEnd {
            let _ = gs.cinematic.end_cinematic_like_cpp();
            out.cinematic_ended = true;
        }
    } else if gs.cinematic_location_like_cpp != CinLoc::default() {
        gs.cinematic_location_like_cpp.reset_like_cpp();
    }
    if (gs.bg_afk_reported_count_like_cpp > 0 || gs.bg_afk_reported_timer_secs_like_cpp > 0)
        && gs.bg_afk_reported_timer_secs_like_cpp <= now_i64
    {
        gs.bg_afk_reported_count_like_cpp = 0;
        gs.bg_afk_reported_timer_secs_like_cpp =
            now_i64.saturating_add(BG_AFK_REPORT_WINDOW_SECS_LIKE_CPP);
        out.afk_report_reset = true;
    }

    // 3. `SPELL_PVP_RULES_ENABLED` (`134735`) refresh (`Player.cpp:953-956`).
    if let Some(bytes) = refresh_pvp_rules_aura(player, map_id) {
        (fx.pvp_aura_bytes, out.pvp_rules_aura_refreshed) = (Some(bytes), true);
    }

    // 4. Online `RestMgr::Update` (`Player.cpp:1005-1006`, `RestMgr.cpp:139-152`).
    let rest_time = player.rest_state_like_cpp().rest_time_secs_like_cpp();
    if player.has_player_flag(PLAYER_FLAGS_RESTING_LIKE_CPP)
        && rest_time > 0
        && now_secs.saturating_sub(rest_time) >= 10
        && (force_rest_roll || rand::random::<u32>() % 100 < 3)
    {
        let at_max = max_lvl != 0 && u32::from(player.level_like_cpp()) >= max_lvl;
        let bubble = REST_INGAME_BUBBLE_BASE_LIKE_CPP * rate_rest_ingame.max(0.0);
        let (_, mask) =
            player.update_online_xp_rest_bonus_like_cpp(now_secs, bubble, at_max, false);
        if mask != 0 {
            (fx.rest_info_mask, out.rest_bonus_updated) = (mask, true);
        }
    }

    // 5-7. `m_weaponChangeTimer`, `m_zoneUpdateTimer`, `m_Played_time` (`Player.cpp:1008-1078`).
    let gs = player.gameplay_state_mut();
    if gs.weapon_change_timer_ms_like_cpp > 0 {
        gs.weapon_change_timer_ms_like_cpp =
            gs.weapon_change_timer_ms_like_cpp.saturating_sub(diff_ms);
        out.weapon_timer_expired = gs.weapon_change_timer_ms_like_cpp == 0;
    }
    let accum = gs.played_time_accum_ms_like_cpp.saturating_add(diff_ms);
    out.played_time_advanced_secs = accum / 1_000;
    gs.played_time_accum_ms_like_cpp = accum % 1_000;
    gs.zone_update_timer_ms_like_cpp = gs.zone_update_timer_ms_like_cpp.saturating_add(diff_ms);
    if gs.zone_update_timer_ms_like_cpp >= ZONE_UPDATE_INTERVAL_MS_LIKE_CPP {
        gs.zone_update_timer_ms_like_cpp = 0;
        let u = player.unit();
        let (pos, phase) = (u.world().position(), u.world().phase_shift().clone());
        fx.zone_snapshot = Some((pos, phase, u.collision_height_like_cpp()));
    }

    // 8. `_instanceResetTimes` prune (`Player.cpp:1116-1125`).
    let before = player.instance_reset_times_like_cpp().len();
    if before > 0 {
        player.prune_instance_reset_times_like_cpp(now_secs);
        let after = player.instance_reset_times_like_cpp().len();
        out.instance_resets_pruned = before.saturating_sub(after);
    }
    (out, fx)
}

fn refresh_pvp_rules_aura(player: &mut Player, map_id: u16) -> Option<Vec<u8>> {
    let subs = player.unit().subsystems();
    if subs.combat.pvp_refs.is_empty() {
        return None;
    }
    let mut slots: Vec<u8> = subs
        .auras
        .runtime_applications_like_cpp()
        .values()
        .filter(|a| {
            a.spell_id == SPELL_PVP_RULES_ENABLED_LIKE_CPP
                && a.duration_total > 0
                && a.duration_remaining < a.duration_total
        })
        .map(|a| a.slot)
        .collect();
    if slots.is_empty() {
        return None;
    }
    slots.sort_unstable();
    let (guid, level) = (player.guid(), player.level_like_cpp());
    let auras = &mut player.unit_mut().subsystems_mut().auras;
    let mut infos = Vec::with_capacity(slots.len());
    for slot in slots {
        let prov = auras.aura_cast_provenance_like_cpp(slot);
        let Some(app) = auras.runtime_application_mut_like_cpp(slot) else {
            continue;
        };
        app.duration_remaining = app.duration_total;
        app.applied_at = Instant::now();
        let mut info = player_aura_info_like_cpp(app, level, map_id);
        if let Some(d) = info.aura_data.as_mut()
            && !prov.cast_id.is_empty()
        {
            (d.cast_id, d.spell_visual_id) = (prov.cast_id, prov.spell_visual_id);
        }
        infos.push(info);
    }
    if infos.is_empty() {
        return None;
    }
    Some(
        AuraUpdate {
            unit_guid: guid,
            update_all: false,
            auras: infos,
        }
        .to_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_core::ObjectGuid;
    use wow_entities::{AuraApplicationLikeCpp, CombatReferenceState};

    fn pvp_aura(slot: u8, total: i32, remaining: i32) -> AuraApplicationLikeCpp {
        AuraApplicationLikeCpp {
            spell_id: SPELL_PVP_RULES_ENABLED_LIKE_CPP,
            difficulty_id: 0,
            caster_guid: ObjectGuid::EMPTY,
            slot,
            duration_total: total,
            duration_remaining: remaining,
            stack_count: 1,
            aura_flags: 0x10,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        }
    }

    #[test]
    fn afk_report_weapon_timer_and_pvp_rules_aura_follow_cpp_rules() {
        let mut p = Player::new(Some(1), false);
        p.insert_player_visible_aura_like_cpp(pvp_aura(0, 300_000, 120_000));
        p.insert_player_visible_aura_like_cpp(pvp_aura(1, -1, -1));
        let (out, fx) = tick_player_state(&mut p, 200, 1_000, (0, 80, 1.0, false), &[]);
        assert!(!out.afk_report_reset && !out.weapon_timer_expired);
        assert!(!out.pvp_rules_aura_refreshed && fx.pvp_aura_bytes.is_none());

        let gs = p.gameplay_state_mut();
        gs.bg_afk_reported_count_like_cpp = 4;
        gs.bg_afk_reported_timer_secs_like_cpp = 1_000;
        gs.weapon_change_timer_ms_like_cpp = WEAPON_CHANGE_TIMER_MS_LIKE_CPP;
        let pvp = &mut p.unit_mut().subsystems_mut().combat.pvp_refs;
        pvp.insert(ObjectGuid::EMPTY, CombatReferenceState::pvp());

        let (out, fx) = tick_player_state(&mut p, 600, 999, (0, 80, 1.0, false), &[]);
        assert!(!out.afk_report_reset && !out.weapon_timer_expired && out.pvp_rules_aura_refreshed);
        assert!(fx.pvp_aura_bytes.is_some());
        assert_eq!(p.gameplay_state().bg_afk_reported_count_like_cpp, 4);
        assert_eq!(p.gameplay_state().weapon_change_timer_ms_like_cpp, 900);
        let apps = p.unit().subsystems().auras.runtime_applications_like_cpp();
        assert_eq!(apps[&0].duration_remaining, 300_000);
        assert_eq!(apps[&1].duration_remaining, -1);

        let (out, fx) = tick_player_state(&mut p, 900, 1_000, (0, 80, 1.0, false), &[]);
        assert!(out.afk_report_reset && out.weapon_timer_expired && !out.pvp_rules_aura_refreshed);
        assert!(fx.pvp_aura_bytes.is_none());
        let gs = p.gameplay_state();
        let exp_t = 1_000 + BG_AFK_REPORT_WINDOW_SECS_LIKE_CPP;
        assert_eq!(gs.bg_afk_reported_count_like_cpp, 0);
        assert_eq!(gs.bg_afk_reported_timer_secs_like_cpp, exp_t);
        assert_eq!(gs.weapon_change_timer_ms_like_cpp, 0);
    }

    #[test]
    fn played_time_instance_prune_rest_zone_and_cinematic_work() {
        let mut p = Player::new(Some(3), false);
        p.unit_mut().set_level(20);
        p.set_next_level_xp(10_000);
        p.set_player_flag(PLAYER_FLAGS_RESTING_LIKE_CPP);
        p.set_rest_time_secs_like_cpp(1_000);
        p.add_instance_enter_time_like_cpp(10, 100);
        p.add_instance_enter_time_like_cpp(11, 5_000);
        let cin = &mut p.gameplay_state_mut().cinematic;
        cin.begin_cinematic_like_cpp(7, [1, 0, 0, 0, 0, 0, 0, 0]);
        let f = |ts, x| CinematicFlyByFrameLikeCpp {
            timestamp_ms: ts,
            position: Position::xyz(x, 0.0, 0.0),
        };
        let frames = [f(0, 0.0), f(4_000, 40.0)];

        let (out, fx) = tick_player_state(&mut p, 600, 4_000, (0, 80, 1.0, true), &frames);
        assert_eq!(out.played_time_advanced_secs, 0);
        assert_eq!(out.instance_resets_pruned, 1);
        assert!(out.rest_bonus_updated && fx.rest_info_mask != 0 && fx.zone_snapshot.is_none());
        assert!(out.cinematic_moved && fx.cinematic_pos.is_some() && !out.cinematic_ended);

        let (out2, fx2) = tick_player_state(&mut p, 14_000, 4_001, (0, 80, 1.0, false), &frames);
        let gs = p.gameplay_state();
        assert_eq!(out2.played_time_advanced_secs, 14);
        assert_eq!(gs.played_time_accum_ms_like_cpp, 600);
        assert!(fx2.zone_snapshot.is_some() && gs.zone_update_timer_ms_like_cpp == 0);
        assert!(out2.cinematic_ended && gs.cinematic.cinematic_id_like_cpp().is_none());
    }
}
