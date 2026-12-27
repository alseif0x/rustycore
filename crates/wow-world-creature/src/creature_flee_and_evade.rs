// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical creature flee-for-assistance (`Creature::DoFleeToGetAssistance`,
//! `Creature.cpp:993-1017`), `m_cannotReachTimer` `NoPath` evade (`Creature.cpp:891-897`,
//! `ChaseMovementGenerator.cpp:196-210`), and open-world home-leash evade driver.
//! Lock discipline: `FLEE_ASSIST_REGISTRY`/`NOPATH_TIMERS` are leaf-only (never nested with
//! `MapManager`), and `MapManager` is never held across packet delivery.

use crate::{
    creature_text_lifecycle::deliver_creature_text_packets_like_cpp,
    creature_text_runtime::CreatureTextDeliveryLikeCpp, pet_ai_tick::step_position_toward_like_cpp,
};
use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;
use std::sync::{
    LazyLock, Mutex,
    atomic::{AtomicU32, Ordering},
};
use wow_constants::{UnitMoveType, UnitState, unit::UnitFlags};
use wow_core::{ObjectGuid, Position};
use wow_data::spell::aura_types::SPELL_AURA_PREVENTS_FLEEING;
use wow_entities::{Creature, CreatureAiState};
use wow_map::{Map, MapManager};
use wow_packet::{
    ServerPacket,
    packets::{combat::ThreatClearPkt, movement::MonsterMove},
};
use wow_world_core::session::{
    SharedCanonicalMapManager,
    directory::{PlayerCreatureTextRecipientLikeCpp, PlayerRegistry},
};

pub const DEFAULT_CREATURE_FLEE_ASSISTANCE_RADIUS_LIKE_CPP: f32 = 30.0;
pub const DEFAULT_CREATURE_FLEE_DELAY_MS_LIKE_CPP: u32 = 7_000;
pub const CREATURE_NOPATH_EVADE_TIME_MS_LIKE_CPP: u32 = 5_000;
pub const DEFAULT_OPEN_WORLD_LEASH_DISTANCE_LIKE_CPP: f32 = 60.0;

const FLEE_FALLBACK_DIST: f32 = 25.0;
const SEEK_ARRIVAL_DIST: f32 = 2.5;
const CALL_ASSIST_RADIUS: f32 = 10.0;
const DEFAULT_RUN_SPEED: f32 = 7.0;
static NEXT_SPLINE_ID: AtomicU32 = AtomicU32::new(940_000);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CreatureFleeModeLikeCpp {
    SeekAssistance {
        ally_guid: ObjectGuid,
        dest: Position,
    },
    TimedFlee {
        dest: Position,
        remaining_ms: u32,
    },
}
#[derive(Debug, Clone, Default)]
pub struct CreatureFleeAssistOutcomeLikeCpp {
    pub started: bool,
    pub mode: Option<CreatureFleeModeLikeCpp>,
    pub packets: Vec<CreatureTextDeliveryLikeCpp>,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CreatureFleeAndEvadeTickSummaryLikeCpp {
    pub assistance_calls: usize,
    pub timed_flees_ended: usize,
    pub nopath_evades: usize,
    pub leash_evades: usize,
    pub packets_delivered: usize,
}

#[derive(Debug, Clone)]
enum FleeKind {
    Pending {
        radius: f32,
    },
    Active {
        key: (u32, u32),
        mode: CreatureFleeModeLikeCpp,
    },
}
#[derive(Debug, Clone)]
struct CreatureFleeAssistStateLikeCpp {
    victim_guid: Option<ObjectGuid>,
    kind: FleeKind,
}
struct QueuedPkt {
    key: (u32, u32),
    origin: Position,
    range: f32,
    bytes: Vec<u8>,
    realm: bool,
}
type ActiveFlee = (
    ObjectGuid,
    Option<ObjectGuid>,
    (u32, u32),
    CreatureFleeModeLikeCpp,
);

static FLEE_ASSIST_REGISTRY: LazyLock<Mutex<HashMap<ObjectGuid, CreatureFleeAssistStateLikeCpp>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static NOPATH_TIMERS: LazyLock<Mutex<HashMap<ObjectGuid, u32>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn reset_flee_assist_runtime_for_tests_like_cpp() {
    if let Ok(mut reg) = FLEE_ASSIST_REGISTRY.lock() {
        reg.clear();
    }
    if let Ok(mut timers) = NOPATH_TIMERS.lock() {
        timers.clear();
    }
}

fn victim_guid_of(c: &Creature) -> Option<ObjectGuid> {
    c.unit()
        .subsystems()
        .combat
        .current_victim_guid
        .or_else(|| c.unit().attacking())
        .or(c.ai_ownership().combat_target)
        .filter(|g| !g.is_empty())
}
fn in_combat(c: &Creature) -> bool {
    c.is_in_combat()
        || c.unit().subsystems().combat.has_combat()
        || c.unit().subsystems().combat.current_victim_guid.is_some()
        || c.ai_ownership().combat_target.is_some()
}
fn prevents_fleeing(c: &Creature) -> bool {
    let a = &c.unit().subsystems().auras;
    a.prevents_fleeing_like_cpp() || a.has_aura_type_like_cpp(SPELL_AURA_PREVENTS_FLEEING)
}
fn run_speed(c: &Creature) -> f32 {
    (c.unit()
        .speed_rate_at_like_cpp(UnitMoveType::Run as usize)
        .filter(|&r| r > 0.0)
        .unwrap_or(1.0)
        * DEFAULT_RUN_SPEED)
        .max(0.5)
}
fn set_fleeing_flag(c: &mut Creature, on: bool) {
    let mut fl = c.unit().unit_flags_like_cpp();
    fl.set(UnitFlags::FLEEING, on);
    c.unit_mut().set_unit_flags_like_cpp(fl);
}
fn can_assist(c: &Creature, fac: u32) -> bool {
    c.is_alive()
        && !in_combat(c)
        && !c.is_in_evade_mode_like_cpp()
        && c.ai_state() != CreatureAiState::Returning
        && c.faction() == fac
}
fn sorted_creatures(map: &Map, exclude: Option<ObjectGuid>) -> Vec<ObjectGuid> {
    let mut g: Vec<_> = map
        .typed_combat_unit_guids_like_cpp()
        .into_iter()
        .filter(|x| x.is_creature() && exclude != Some(*x))
        .collect();
    g.sort_unstable();
    g
}
fn relocate_creature(map: &mut Map, guid: ObjectGuid, dest: Position) {
    let moved = map
        .relocate_map_object_like_cpp(guid, dest)
        .is_ok_and(|o| o.relocated);
    if !moved && let Some(c) = map.get_typed_creature_mut(guid) {
        c.unit_mut().world_mut().relocate(dest);
    }
}
fn make_move_pkt(
    key: (u32, u32),
    guid: ObjectGuid,
    seg: (Position, Position),
    cfg: (f32, f32),
) -> QueuedPkt {
    let ms = ((seg.0.distance(&seg.1) / cfg.1.max(0.5)) * 1000.0).clamp(50.0, 10_000.0) as u32;
    let bytes = MonsterMove::single_destination(
        guid,
        seg.0,
        NEXT_SPLINE_ID.fetch_add(1, Ordering::Relaxed),
        ms,
        0,
        seg.1,
    )
    .to_bytes();
    QueuedPkt {
        key,
        origin: seg.0,
        range: cfg.0,
        bytes,
        realm: false,
    }
}
fn build_deliveries(
    pkts: &[QueuedPkt],
    recips: &[PlayerCreatureTextRecipientLikeCpp],
) -> Vec<CreatureTextDeliveryLikeCpp> {
    let mut out = Vec::new();
    for p in pkts {
        let Ok(m16) = u16::try_from(p.key.0) else {
            continue;
        };
        let r_sq = p.range.max(90.0).powi(2);
        for r in recips {
            if r.is_in_world
                && r.map_id == m16
                && r.instance_id == p.key.1
                && r.position.distance_2d_sq(&p.origin) <= r_sq
            {
                out.push(CreatureTextDeliveryLikeCpp {
                    registration: r.registration,
                    recipient_guid: r.guid,
                    packet_bytes: p.bytes.clone(),
                    realm: p.realm,
                });
            }
        }
    }
    out
}

fn start_flee_locked(
    map: &mut Map,
    key: (u32, u32),
    guid: ObjectGuid,
    fallback_victim: Option<ObjectGuid>,
    radius: f32,
    allow_flag: bool,
) -> Option<(CreatureFleeModeLikeCpp, ObjectGuid, QueuedPkt)> {
    let (origin, fac, range, speed, victim) = {
        let c = map.get_typed_creature(guid)?;
        let busy = c.unit().has_unit_state(UnitState::FLEEING.bits())
            || (!allow_flag && c.unit().unit_flags_like_cpp().contains(UnitFlags::FLEEING));
        if !c.is_alive()
            || prevents_fleeing(c)
            || busy
            || c.is_in_evade_mode_like_cpp()
            || c.ai_state() == CreatureAiState::Returning
        {
            return None;
        }
        (
            c.position(),
            c.faction(),
            c.visibility_range_like_cpp(),
            run_speed(c),
            victim_guid_of(c).or(fallback_victim)?,
        )
    };
    let r_sq = (if radius > 0.0 {
        radius
    } else {
        DEFAULT_CREATURE_FLEE_ASSISTANCE_RADIUS_LIKE_CPP
    })
    .powi(2);
    let mut best: Option<(ObjectGuid, Position, f32)> = None;
    for cg in sorted_creatures(map, Some(guid)) {
        if let Some(cand) = map.get_typed_creature(cg)
            && can_assist(cand, fac)
        {
            let d_sq = origin.distance_sq(&cand.position());
            if d_sq <= r_sq && best.is_none_or(|(_, _, b)| d_sq < b) {
                best = Some((cg, cand.position(), d_sq));
            }
        }
    }
    let (mode, dest) = if let Some((ally_guid, dest, _)) = best {
        (
            CreatureFleeModeLikeCpp::SeekAssistance { ally_guid, dest },
            dest,
        )
    } else {
        let vp = map
            .get_typed_player(victim)
            .map(|p| p.unit().world().position())
            .or_else(|| map.get_typed_creature(victim).map(Creature::position));
        let ang = vp.map_or(origin.orientation + PI, |v| {
            let (dx, dy) = (origin.x - v.x, origin.y - v.y);
            if dx * dx + dy * dy > 1e-4 {
                dy.atan2(dx)
            } else {
                origin.orientation + PI
            }
        });
        let dest = Position::new(
            origin.x + FLEE_FALLBACK_DIST * ang.cos(),
            origin.y + FLEE_FALLBACK_DIST * ang.sin(),
            origin.z,
            ang,
        );
        (
            CreatureFleeModeLikeCpp::TimedFlee {
                dest,
                remaining_ms: DEFAULT_CREATURE_FLEE_DELAY_MS_LIKE_CPP,
            },
            dest,
        )
    };
    if let Some(c) = map.get_typed_creature_mut(guid) {
        set_fleeing_flag(c, true);
    }
    Some((
        mode,
        victim,
        make_move_pkt(key, guid, (origin, dest), (range, speed)),
    ))
}

fn call_assist_locked(
    map: &mut Map,
    caller: ObjectGuid,
    ally: ObjectGuid,
    pos: Position,
    fac: u32,
    victim: ObjectGuid,
) {
    let r_sq = CALL_ASSIST_RADIUS * CALL_ASSIST_RADIUS;
    for g in sorted_creatures(map, Some(caller)) {
        let ok = map.get_typed_creature(g).is_some_and(|c| {
            can_assist(c, fac) && (g == ally || c.position().distance_sq(&pos) <= r_sq)
        });
        if ok && let Some(h) = map.get_typed_creature_mut(g) {
            h.enter_combat(victim);
            let cb = &mut h.unit_mut().subsystems_mut().combat;
            let _ = cb.set_in_combat_with(victim, false, false);
            cb.add_threat(victim, 1.0);
            let fl = h.unit().unit_flags_like_cpp() | UnitFlags::IN_COMBAT;
            h.unit_mut().set_unit_flags_like_cpp(fl);
        }
    }
}

fn apply_evade_locked(
    map: &mut Map,
    key: (u32, u32),
    guid: ObjectGuid,
    pkts: &mut Vec<QueuedPkt>,
) -> bool {
    let Some((origin, home, range, speed)) = map.get_typed_creature_mut(guid).map(|c| {
        let snap = (
            c.position(),
            c.ai_home_position(),
            c.visibility_range_like_cpp(),
            run_speed(c),
        );
        c.combat_stop();
        let cb = &mut c.unit_mut().subsystems_mut().combat;
        cb.end_all_combat();
        cb.clear_attackers();
        let _ = cb.take_pending_threat_broadcasts_like_cpp(0, false);
        let mut fl = c.unit().unit_flags_like_cpp();
        fl.remove(UnitFlags::IN_COMBAT | UnitFlags::FLEEING);
        c.unit_mut().set_unit_flags_like_cpp(fl);
        c.set_cannot_reach_target_like_cpp(false);
        c.runtime_state_mut().evade_requested = None;
        c.ai_ownership_mut().combat_target = None;
        c.ai_ownership_mut().move_target = None;
        c.set_ai_state(CreatureAiState::Idle);
        let max_hp = c.max_health();
        c.unit_mut().set_health(max_hp);
        snap
    }) else {
        return false;
    };
    let home_ok =
        home.x.abs() > f32::EPSILON || home.y.abs() > f32::EPSILON || home.z.abs() > f32::EPSILON;
    if home_ok && origin.distance(&home) > 0.01 {
        relocate_creature(map, guid, home);
        pkts.push(make_move_pkt(key, guid, (origin, home), (range, speed)));
    }
    pkts.push(QueuedPkt {
        key,
        origin: if home_ok { home } else { origin },
        range,
        bytes: ThreatClearPkt { unit_guid: guid }.to_bytes(),
        realm: true,
    });
    true
}

/// Queue a pending flee-for-assistance request into `FLEE_ASSIST_REGISTRY` without locking `MapManager`.
pub fn request_creature_flee_for_assist_like_cpp(
    creature_guid: ObjectGuid,
    victim_guid: Option<ObjectGuid>,
    radius: f32,
) {
    if !creature_guid.is_empty()
        && let Ok(mut reg) = FLEE_ASSIST_REGISTRY.lock()
    {
        let r = if radius > 0.0 {
            radius
        } else {
            DEFAULT_CREATURE_FLEE_ASSISTANCE_RADIUS_LIKE_CPP
        };
        reg.entry(creature_guid)
            .or_insert(CreatureFleeAssistStateLikeCpp {
                victim_guid,
                kind: FleeKind::Pending { radius: r },
            });
    }
}

/// Execute `Creature::DoFleeToGetAssistance` (`Creature.cpp:993-1017`) on `(map_id, instance_id)`
/// and deliver `MonsterMove` packets strictly outside `MapManager`.
pub fn execute_do_flee_to_get_assistance_on_map_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    map_id: u32,
    instance_id: u32,
    creature_guid: ObjectGuid,
    radius: f32,
) -> CreatureFleeAssistOutcomeLikeCpp {
    if FLEE_ASSIST_REGISTRY.lock().is_ok_and(|reg| {
        matches!(
            reg.get(&creature_guid).map(|s| &s.kind),
            Some(FleeKind::Active { .. })
        )
    }) {
        return CreatureFleeAssistOutcomeLikeCpp::default();
    }
    let recips = registry.creature_text_recipients(|_| None);
    let started = manager.lock().ok().and_then(|mut g| {
        start_flee_locked(
            g.find_map_mut(map_id, instance_id)?.map_mut(),
            (map_id, instance_id),
            creature_guid,
            None,
            radius,
            false,
        )
    });
    let Some((mode, victim_guid, pkt)) = started else {
        return CreatureFleeAssistOutcomeLikeCpp::default();
    };
    if let Ok(mut reg) = FLEE_ASSIST_REGISTRY.lock() {
        reg.insert(
            creature_guid,
            CreatureFleeAssistStateLikeCpp {
                victim_guid: Some(victim_guid),
                kind: FleeKind::Active {
                    key: (map_id, instance_id),
                    mode,
                },
            },
        );
    }
    let packets = build_deliveries(&[pkt], &recips);
    let _ = deliver_creature_text_packets_like_cpp(&packets, registry);
    CreatureFleeAssistOutcomeLikeCpp {
        started: true,
        mode: Some(mode),
        packets,
    }
}

fn step_flee_move(
    map: &mut Map,
    key: (u32, u32),
    guid: ObjectGuid,
    seg: (Position, Position),
    cfg: (f32, f32, f32),
    pkts: &mut Vec<QueuedPkt>,
) -> Position {
    let next = step_position_toward_like_cpp(seg.0, seg.1, cfg.0 * cfg.1);
    if seg.0.distance(&next) > 0.01 {
        relocate_creature(map, guid, next);
        pkts.push(make_move_pkt(key, guid, (seg.0, next), (cfg.2, cfg.0)));
    }
    next
}

fn tick_active_locked(
    guard: &mut MapManager,
    active: Vec<ActiveFlee>,
    diff_ms: u32,
    summary: &mut CreatureFleeAndEvadeTickSummaryLikeCpp,
    pkts: &mut Vec<QueuedPkt>,
) -> Vec<(ObjectGuid, Option<CreatureFleeAssistStateLikeCpp>)> {
    let dt = (f64::from(diff_ms) / 1000.0) as f32;
    let mut updates = Vec::with_capacity(active.len());
    for (guid, stored_victim, key, mut mode) in active {
        let Some(managed) = guard.find_map_mut(key.0, key.1) else {
            updates.push((guid, None));
            continue;
        };
        let map = managed.map_mut();
        let snap = map.get_typed_creature(guid).and_then(|c| {
            let ok = c.is_alive()
                && !prevents_fleeing(c)
                && !c.is_in_evade_mode_like_cpp()
                && c.ai_state() != CreatureAiState::Returning;
            ok.then_some((
                c.position(),
                c.faction(),
                c.visibility_range_like_cpp(),
                run_speed(c),
                victim_guid_of(c).or(stored_victim)?,
            ))
        });
        let Some((origin, fac, range, speed, victim)) = snap else {
            if let Some(c) = map.get_typed_creature_mut(guid) {
                set_fleeing_flag(c, false);
            }
            updates.push((guid, None));
            continue;
        };
        let mut keep = true;
        match &mut mode {
            CreatureFleeModeLikeCpp::SeekAssistance { ally_guid, dest } => {
                if let Some(ally) = map.get_typed_creature(*ally_guid)
                    && ally.is_alive()
                {
                    *dest = ally.position();
                }
                let next =
                    step_flee_move(map, key, guid, (origin, *dest), (speed, dt, range), pkts);
                if next.distance(dest) <= SEEK_ARRIVAL_DIST {
                    if let Some(c) = map.get_typed_creature_mut(guid) {
                        set_fleeing_flag(c, false);
                        c.set_no_call_assistance_like_cpp();
                    }
                    call_assist_locked(map, guid, *ally_guid, next, fac, victim);
                    summary.assistance_calls += 1;
                    keep = false;
                }
            }
            CreatureFleeModeLikeCpp::TimedFlee { dest, remaining_ms } => {
                let _ = step_flee_move(map, key, guid, (origin, *dest), (speed, dt, range), pkts);
                *remaining_ms = remaining_ms.saturating_sub(diff_ms);
                if *remaining_ms == 0 {
                    if let Some(c) = map.get_typed_creature_mut(guid) {
                        set_fleeing_flag(c, false);
                    }
                    summary.timed_flees_ended += 1;
                    keep = false;
                }
            }
        }
        updates.push((
            guid,
            keep.then_some(CreatureFleeAssistStateLikeCpp {
                victim_guid: Some(victim),
                kind: FleeKind::Active { key, mode },
            }),
        ));
    }
    updates
}

fn tick_inner(
    manager: &SharedCanonicalMapManager,
    diff_ms: u32,
) -> (CreatureFleeAndEvadeTickSummaryLikeCpp, Vec<QueuedPkt>) {
    let (mut pending, mut active) = (HashMap::new(), Vec::new());
    if let Ok(mut reg) = FLEE_ASSIST_REGISTRY.lock() {
        let p_guids: Vec<_> = reg
            .iter()
            .filter_map(|(&g, s)| matches!(s.kind, FleeKind::Pending { .. }).then_some(g))
            .collect();
        for g in p_guids {
            if let Some(CreatureFleeAssistStateLikeCpp {
                victim_guid,
                kind: FleeKind::Pending { radius },
            }) = reg.remove(&g)
            {
                pending.insert(g, (victim_guid, radius));
            }
        }
        for (&g, s) in &*reg {
            if let FleeKind::Active { key, mode } = s.kind {
                active.push((g, s.victim_guid, key, mode));
            }
        }
    }
    let mut nopath = NOPATH_TIMERS
        .lock()
        .map_or_else(|_| HashMap::new(), |g| g.clone());
    let (mut summary, mut pkts, mut seen_np, mut evaded) = (
        CreatureFleeAndEvadeTickSummaryLikeCpp::default(),
        Vec::new(),
        HashSet::new(),
        HashSet::new(),
    );
    let updates = {
        let Ok(mut guard) = manager.lock() else {
            return (summary, pkts);
        };
        if !pending.is_empty() {
            guard.do_for_all_maps_mut(|managed| {
                let (key, map) = ((managed.map_id(), managed.instance_id()), managed.map_mut());
                let hits: Vec<_> = pending
                    .keys()
                    .copied()
                    .filter(|&g| map.get_typed_creature(g).is_some())
                    .collect();
                for g in hits {
                    let Some((v, r)) = pending.remove(&g) else {
                        continue;
                    };
                    if let Some((mode, vg, pkt)) = start_flee_locked(map, key, g, v, r, true) {
                        pkts.push(pkt);
                        active.push((g, Some(vg), key, mode));
                    } else if let Some(c) = map.get_typed_creature_mut(g) {
                        set_fleeing_flag(c, false);
                    }
                }
            });
        }
        let upd = tick_active_locked(&mut guard, active, diff_ms, &mut summary, &mut pkts);
        guard.do_for_all_maps_mut(|managed| {
            let key = (managed.map_id(), managed.instance_id());
            let (is_dung, is_raid, map) = (
                managed.kind().is_dungeon() || key.1 != 0,
                matches!(managed.difficulty(), 3 | 4 | 5 | 6 | 9),
                managed.map_mut(),
            );
            for g in sorted_creatures(map, None) {
                let why = map.get_typed_creature(g).and_then(|c| {
                    if !c.is_alive()
                        || c.is_in_evade_mode_like_cpp()
                        || c.ai_state() == CreatureAiState::Returning
                    {
                        return None;
                    }
                    if c.runtime_state().evade_requested.is_some() {
                        return Some(true);
                    }
                    if !in_combat(c) {
                        return None;
                    }
                    if c.cannot_reach_target() && !is_raid {
                        seen_np.insert(g);
                        let t = nopath.entry(g).or_insert(c.cannot_reach_timer());
                        *t = t.saturating_add(diff_ms);
                        if (*t).max(c.cannot_reach_timer())
                            >= CREATURE_NOPATH_EVADE_TIME_MS_LIKE_CPP
                        {
                            return Some(true);
                        }
                    }
                    let h = c.ai_home_position();
                    let ok_h = h.x.abs() > f32::EPSILON
                        || h.y.abs() > f32::EPSILON
                        || h.z.abs() > f32::EPSILON;
                    (!is_dung
                        && ok_h
                        && c.position().distance_2d(&h)
                            > DEFAULT_OPEN_WORLD_LEASH_DISTANCE_LIKE_CPP)
                        .then_some(false)
                });
                if let Some(is_np) = why
                    && apply_evade_locked(map, key, g, &mut pkts)
                {
                    evaded.insert(g);
                    nopath.remove(&g);
                    if is_np {
                        summary.nopath_evades += 1;
                    } else {
                        summary.leash_evades += 1;
                    }
                }
            }
        });
        upd
    };
    if let Ok(mut reg) = FLEE_ASSIST_REGISTRY.lock() {
        for (g, st) in updates {
            if let Some(s) = st
                && !evaded.contains(&g)
            {
                reg.insert(g, s);
            } else {
                reg.remove(&g);
            }
        }
        for g in &evaded {
            reg.remove(g);
        }
    }
    if let Ok(mut timers) = NOPATH_TIMERS.lock() {
        nopath.retain(|g, _| seen_np.contains(g) && !evaded.contains(g));
        *timers = nopath;
    }
    (summary, pkts)
}

/// Drive pending/active flee-for-assistance, `m_cannotReachTimer` `NoPath` evades,
/// and open-world home-leash evades across loaded maps; deliver packets outside locks.
pub fn tick_creature_flee_and_evade_on_maps_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    diff_ms: u32,
) -> CreatureFleeAndEvadeTickSummaryLikeCpp {
    let recips = registry.creature_text_recipients(|_| None);
    let (mut summary, pkts) = tick_inner(manager, diff_ms);
    if !pkts.is_empty() && !recips.is_empty() {
        summary.packets_delivered =
            deliver_creature_text_packets_like_cpp(&build_deliveries(&pkts, &recips), registry);
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_constants::ServerOpcodes;
    use wow_entities::{AppliedAuraRef, MapObjectRecord};
    use wow_world_test_support::map_objects::{
        add_canonical_test_player_on_map, shared_map_manager,
    };

    static TEST_LOCK: Mutex<()> = Mutex::new(());
    fn px(x: f32) -> Position {
        Position::xyz(x, 10.0, 0.0)
    }
    fn with_c<R>(
        m: &SharedCanonicalMapManager,
        k: (u32, u32),
        g: ObjectGuid,
        f: impl FnOnce(&Creature) -> R,
    ) -> R {
        f(m.lock()
            .unwrap()
            .find_map(k.0, k.1)
            .unwrap()
            .map()
            .get_typed_creature(g)
            .unwrap())
    }
    fn with_cm<R>(
        m: &SharedCanonicalMapManager,
        k: (u32, u32),
        g: ObjectGuid,
        f: impl FnOnce(&mut Creature) -> R,
    ) -> R {
        f(m.lock()
            .unwrap()
            .find_map_mut(k.0, k.1)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(g)
            .unwrap())
    }
    fn setup(
        m: &SharedCanonicalMapManager,
        k: (u32, u32),
        id: u32,
        x: f32,
        hx: f32,
        fac: u32,
        v: Option<ObjectGuid>,
    ) -> ObjectGuid {
        let g = ObjectGuid::create_creature_like_cpp(0, k.0 as u16, 9400 + id, i64::from(id));
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(g);
        c.unit_mut().world_mut().object_mut().set_entry(9400 + id);
        c.unit_mut().world_mut().set_map(k.0, k.1).unwrap();
        c.unit_mut().world_mut().relocate(px(x));
        c.set_ai_home_position(px(hx));
        c.unit_mut().set_max_health(500);
        c.unit_mut().set_health(500);
        c.set_ai_identity_runtime(1, fac, 0, 0);
        if let Some(vic) = v {
            c.enter_combat(vic);
            let cb = &mut c.unit_mut().subsystems_mut().combat;
            let _ = cb.set_in_combat_with(vic, false, false);
            cb.add_threat(vic, 50.0);
            let fl = c.unit().unit_flags_like_cpp() | UnitFlags::IN_COMBAT;
            c.unit_mut().set_unit_flags_like_cpp(fl);
        }
        m.lock()
            .unwrap()
            .create_world_map(k.0, k.1)
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
        g
    }

    #[test]
    fn flee_blocked_by_prevents_fleeing_aura_like_cpp() {
        let _g = TEST_LOCK.lock().unwrap();
        reset_flee_assist_runtime_for_tests_like_cpp();
        let (mgr, reg, v) = (
            shared_map_manager(),
            PlayerRegistry::new(),
            ObjectGuid::create_player(1, 940_001),
        );
        let (mob, _ally) = (
            setup(&mgr, (0, 0), 1, 10.0, 10.0, 14, Some(v)),
            setup(&mgr, (0, 0), 2, 20.0, 20.0, 14, None),
        );
        with_cm(&mgr, (0, 0), mob, |c| {
            c.unit_mut()
                .subsystems_mut()
                .auras
                .set_prevents_fleeing_like_cpp(true)
        });
        assert!(
            !execute_do_flee_to_get_assistance_on_map_like_cpp(&mgr, &reg, 0, 0, mob, 30.0).started
        );
        with_cm(&mgr, (0, 0), mob, |c| {
            let a = &mut c.unit_mut().subsystems_mut().auras;
            a.set_prevents_fleeing_like_cpp(false);
            a.register_applied_aura_type_like_cpp(
                AppliedAuraRef::new(999, v, 0, 1),
                SPELL_AURA_PREVENTS_FLEEING,
            );
        });
        assert!(
            !execute_do_flee_to_get_assistance_on_map_like_cpp(&mgr, &reg, 0, 0, mob, 30.0).started
        );
        assert!(!with_c(&mgr, (0, 0), mob, |c| c
            .unit()
            .unit_flags_like_cpp()
            .contains(UnitFlags::FLEEING)));
    }

    #[test]
    fn flee_seeks_nearest_same_faction_ally_and_calls_assistance_like_cpp() {
        let _g = TEST_LOCK.lock().unwrap();
        reset_flee_assist_runtime_for_tests_like_cpp();
        let (mgr, reg, v) = (
            shared_map_manager(),
            PlayerRegistry::new(),
            ObjectGuid::create_player(1, 940_002),
        );
        let (mob, other, near, far) = (
            setup(&mgr, (0, 0), 3, 10.0, 10.0, 14, Some(v)),
            setup(&mgr, (0, 0), 4, 14.0, 14.0, 35, None),
            setup(&mgr, (0, 0), 5, 20.0, 20.0, 14, None),
            setup(&mgr, (0, 0), 6, 28.0, 28.0, 14, None),
        );
        let out = execute_do_flee_to_get_assistance_on_map_like_cpp(&mgr, &reg, 0, 0, mob, 30.0);
        assert_eq!(
            (out.started, out.mode),
            (
                true,
                Some(CreatureFleeModeLikeCpp::SeekAssistance {
                    ally_guid: near,
                    dest: px(20.0)
                })
            )
        );
        assert_eq!(
            tick_creature_flee_and_evade_on_maps_like_cpp(&mgr, &reg, 500).assistance_calls,
            0
        );
        assert_eq!(
            tick_creature_flee_and_evade_on_maps_like_cpp(&mgr, &reg, 1_000).assistance_calls,
            1
        );
        assert!(!with_c(&mgr, (0, 0), mob, |c| c
            .unit()
            .unit_flags_like_cpp()
            .contains(UnitFlags::FLEEING)));
        assert!(with_c(&mgr, (0, 0), near, |c| c
            .unit()
            .subsystems()
            .combat
            .is_in_combat_with(v)));
        assert!(with_c(&mgr, (0, 0), far, |c| c
            .unit()
            .subsystems()
            .combat
            .is_in_combat_with(v)));
        assert!(!with_c(&mgr, (0, 0), other, in_combat));
    }

    #[test]
    fn flee_without_ally_uses_timed_flee_fallback_like_cpp() {
        let _g = TEST_LOCK.lock().unwrap();
        reset_flee_assist_runtime_for_tests_like_cpp();
        let (mgr, reg, v) = (
            shared_map_manager(),
            PlayerRegistry::new(),
            ObjectGuid::create_player(1, 940_003),
        );
        add_canonical_test_player_on_map(&mgr, v, px(5.0), 0, 0);
        let mob = setup(&mgr, (0, 0), 7, 10.0, 10.0, 14, Some(v));
        let out = execute_do_flee_to_get_assistance_on_map_like_cpp(&mgr, &reg, 0, 0, mob, 30.0);
        let Some(CreatureFleeModeLikeCpp::TimedFlee { dest, remaining_ms }) = out.mode else {
            panic!("expected TimedFlee")
        };
        assert!(
            out.started
                && remaining_ms == DEFAULT_CREATURE_FLEE_DELAY_MS_LIKE_CPP
                && (dest.x - 35.0).abs() < 0.1
        );
        assert_eq!(
            tick_creature_flee_and_evade_on_maps_like_cpp(&mgr, &reg, 3_500).timed_flees_ended,
            0
        );
        assert_eq!(
            tick_creature_flee_and_evade_on_maps_like_cpp(&mgr, &reg, 3_500).timed_flees_ended,
            1
        );
        assert!(with_c(&mgr, (0, 0), mob, |c| !c
            .unit()
            .unit_flags_like_cpp()
            .contains(UnitFlags::FLEEING)
            && c.position().x > 30.0));
        let mob2 = setup(&mgr, (0, 0), 17, 10.0, 10.0, 14, Some(v));
        request_creature_flee_for_assist_like_cpp(
            mob2,
            Some(v),
            DEFAULT_CREATURE_FLEE_ASSISTANCE_RADIUS_LIKE_CPP,
        );
        assert_eq!(
            tick_creature_flee_and_evade_on_maps_like_cpp(&mgr, &reg, 7_000).timed_flees_ended,
            1
        );
    }

    #[test]
    fn nopath_timer_evades_resets_hp_and_emits_threat_clear_like_cpp() {
        let _g = TEST_LOCK.lock().unwrap();
        reset_flee_assist_runtime_for_tests_like_cpp();
        let (mgr, v) = (shared_map_manager(), ObjectGuid::create_player(1, 940_004));
        let mob = setup(&mgr, (0, 0), 8, 25.0, 10.0, 14, Some(v));
        with_cm(&mgr, (0, 0), mob, |c| {
            c.unit_mut().set_health(120);
            c.set_cannot_reach_target_like_cpp(true);
        });
        assert_eq!(tick_inner(&mgr, 2_500).0.nopath_evades, 0);
        let (summary, pkts) = tick_inner(&mgr, 2_500);
        let op = |p: &QueuedPkt| u16::from_le_bytes([p.bytes[0], p.bytes[1]]);
        assert_eq!(summary.nopath_evades, 1);
        assert!(
            pkts.iter()
                .any(|p| op(p) == ServerOpcodes::OnMonsterMove as u16 && !p.realm)
        );
        assert!(
            pkts.iter()
                .any(|p| op(p) == ServerOpcodes::ThreatClear as u16 && p.realm)
        );
        with_c(&mgr, (0, 0), mob, |c| {
            assert!(
                c.current_health() == 500
                    && !in_combat(c)
                    && !c.cannot_reach_target()
                    && c.unit().subsystems().combat.is_threat_list_empty(true)
                    && (c.position().x - 10.0).abs() < 0.01
            )
        });
    }

    #[test]
    fn open_world_home_leash_evades_past_60y_and_skips_instances_like_cpp() {
        let _g = TEST_LOCK.lock().unwrap();
        reset_flee_assist_runtime_for_tests_like_cpp();
        let (mgr, reg, v) = (
            shared_map_manager(),
            PlayerRegistry::new(),
            ObjectGuid::create_player(1, 940_005),
        );
        let (om, im) = (
            setup(&mgr, (0, 0), 9, 80.0, 10.0, 14, Some(v)),
            setup(&mgr, (36, 42), 10, 80.0, 10.0, 14, Some(v)),
        );
        with_cm(&mgr, (0, 0), om, |c| c.unit_mut().set_health(200));
        with_cm(&mgr, (36, 42), im, |c| c.unit_mut().set_health(200));
        assert_eq!(
            tick_creature_flee_and_evade_on_maps_like_cpp(&mgr, &reg, 500).leash_evades,
            1
        );
        with_c(&mgr, (0, 0), om, |c| {
            assert!(
                c.current_health() == 500 && !in_combat(c) && (c.position().x - 10.0).abs() < 0.01
            )
        });
        with_c(&mgr, (36, 42), im, |c| {
            assert!(
                c.current_health() == 200 && in_combat(c) && (c.position().x - 80.0).abs() < 0.01
            )
        });
    }
}
