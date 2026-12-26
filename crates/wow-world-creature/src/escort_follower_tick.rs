// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live world-loop driver for `EscortAI` and `FollowerAI` (`Wave P2.234 / #48`).
//! Lock discipline: `ESCORT_FOLLOWER_REGISTRY` and `MapManager` are NEVER nested.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use wow_ai::{
    ESCORT_WAYPOINT_ARRIVAL_DIST_LIKE_CPP as WP_ARRIVAL, EscortAiOutputLikeCpp as EOut,
    EscortAiStateLikeCpp as EState, FollowerAiOutputLikeCpp as FOut,
    FollowerAiStateLikeCpp as FState, STATE_ESCORT_ESCORTING_LIKE_CPP as S_ESCORT,
};
use wow_constants::ServerOpcodes;
use wow_constants::quest::{
    QUEST_STATUS_COMPLETE_LIKE_CPP as Q_COMP, QUEST_STATUS_FAILED_LIKE_CPP as Q_FAIL,
    QUEST_STATUS_INCOMPLETE_LIKE_CPP as Q_INCOMP,
};
use wow_core::{ObjectGuid, Position};
use wow_map::Map;
use wow_packet::packets::movement::MonsterMove;
use wow_packet::{ServerPacket, WorldPacket};
use wow_world_core::runtime_plan::{RecipientRule, RuntimeEvent};
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerRegistry;

use crate::pet_ai_tick::step_position_toward_like_cpp;

const WALK_SPEED: f32 = 2.5;
const RUN_SPEED: f32 = 7.0;
const QUEST_STATE_FAIL: u32 = 0x0002;
static NEXT_SPLINE_ID: AtomicU32 = AtomicU32::new(920_000);

type Snap = (Position, bool, bool, f32, bool);

#[derive(Debug, Clone)]
enum ActiveAi {
    Escort(EState),
    Follower(FState),
}

fn on_died(ai: &mut ActiveAi) -> Option<(ObjectGuid, u32)> {
    match ai {
        ActiveAi::Escort(e) => match e.on_just_died() {
            EOut::FailQuestForPlayerAndGroup {
                player_guid,
                quest_id,
            } => Some((player_guid, quest_id)),
            _ => None,
        },
        ActiveAi::Follower(f) => match f.on_just_died()? {
            FOut::FailQuestForPlayerAndGroup {
                player_guid,
                quest_id,
            } => Some((player_guid, quest_id)),
            _ => None,
        },
    }
}

#[derive(Debug, Default)]
pub struct EscortFollowerRegistryLikeCpp {
    entries: HashMap<ObjectGuid, (u16, u32, ActiveAi)>,
}

static ESCORT_FOLLOWER_REGISTRY: OnceLock<Mutex<EscortFollowerRegistryLikeCpp>> = OnceLock::new();

fn reg() -> &'static Mutex<EscortFollowerRegistryLikeCpp> {
    ESCORT_FOLLOWER_REGISTRY.get_or_init(|| Mutex::new(EscortFollowerRegistryLikeCpp::default()))
}
pub fn register_escort_ai_like_cpp(m: u16, i: u32, g: ObjectGuid, s: EState) {
    if let Ok(mut r) = reg().lock() {
        r.entries.insert(g, (m, i, ActiveAi::Escort(s)));
    }
}
pub fn register_follower_ai_like_cpp(m: u16, i: u32, g: ObjectGuid, s: FState) {
    if let Ok(mut r) = reg().lock() {
        r.entries.insert(g, (m, i, ActiveAi::Follower(s)));
    }
}
pub fn set_escort_paused_like_cpp(guid: ObjectGuid, paused: bool) -> bool {
    if let Ok(mut r) = reg().lock()
        && let Some((_, _, ActiveAi::Escort(e))) = r.entries.get_mut(&guid)
    {
        e.set_escort_paused(paused);
        return true;
    }
    false
}
pub fn set_follower_paused_like_cpp(guid: ObjectGuid, paused: bool) -> bool {
    if let Ok(mut r) = reg().lock()
        && let Some((_, _, ActiveAi::Follower(f))) = r.entries.get_mut(&guid)
    {
        f.set_follow_paused(paused);
        return true;
    }
    false
}
pub fn unregister_escort_or_follower_like_cpp(guid: ObjectGuid) -> bool {
    reg()
        .lock()
        .is_ok_and(|mut r| r.entries.remove(&guid).is_some())
}

pub fn notify_follower_owner_attacked_by_like_cpp(
    manager: &SharedCanonicalMapManager,
    owner: ObjectGuid,
    atk: ObjectGuid,
) -> usize {
    let mut list = Vec::new();
    if let Ok(r) = reg().lock() {
        for (&cg, &(m, i, ref ai)) in &r.entries {
            if let ActiveAi::Follower(f) = ai
                && f.leader_guid == owner
                && let Some(FOut::AssistAttacker(a)) = f.owner_attacked_by(atk)
            {
                list.push((m, i, cg, a));
            }
        }
    }
    if list.is_empty() {
        return 0;
    }
    let Ok(mut g) = manager.lock() else {
        return 0;
    };
    let mut n = 0;
    for (m, i, cg, a) in list {
        if let Some(mm) = g.find_map_mut(u32::from(m), i) {
            let _ = mm.map_mut().with_creature_mut_like_cpp(cg, |c| {
                if c.is_alive() {
                    c.enter_combat(a);
                    n += 1;
                }
            });
        }
    }
    n
}

pub fn notify_escort_or_follower_just_died_like_cpp(
    manager: &SharedCanonicalMapManager,
    guid: ObjectGuid,
) -> Vec<RuntimeEvent> {
    let fail = reg().lock().ok().and_then(|mut r| {
        let (m, i, mut ai) = r.entries.remove(&guid)?;
        on_died(&mut ai).map(|(p, q)| (m, i, p, q))
    });
    let Some((m, i, pg, qid)) = fail else {
        return Vec::new();
    };
    let mut ev = Vec::new();
    if let Ok(mut g) = manager.lock()
        && let Some(mm) = g.find_map_mut(u32::from(m), i)
    {
        fail_quest(mm.map_mut(), guid, pg, qid, &mut ev);
    }
    ev
}

fn same_map_group(map: &Map, pg: ObjectGuid) -> Vec<ObjectGuid> {
    let Some(owner) = map.get_typed_player(pg) else {
        return Vec::new();
    };
    let mut out = vec![pg];
    let Some(gid) = owner.gameplay_state().group.as_ref().map(|g| g.group_guid) else {
        return out;
    };
    for &o in map.map_reference_order_like_cpp() {
        if o != pg
            && let Some(p) = map.get_typed_player(o)
            && p.gameplay_state()
                .group
                .as_ref()
                .is_some_and(|g| g.group_guid == gid)
        {
            out.push(o);
        }
    }
    out
}

fn fail_quest(map: &mut Map, cg: ObjectGuid, pg: ObjectGuid, qid: u32, ev: &mut Vec<RuntimeEvent>) {
    if qid == 0 {
        return;
    }
    for tgt in same_map_group(map, pg) {
        let Some(p) = map.get_typed_player_mut(tgt) else {
            continue;
        };
        let Some(rec) = p.gameplay_state_mut().quests.status_mut_like_cpp(qid) else {
            continue;
        };
        if rec.status != Q_INCOMP {
            continue;
        }
        rec.status = Q_FAIL;
        if let Some(s) = p.find_quest_slot_like_cpp(qid) {
            let _ = p.set_quest_slot_state_like_cpp(s, QUEST_STATE_FAIL);
        }
        let mut pkt = WorldPacket::new_server(ServerOpcodes::QuestUpdateFailed);
        pkt.write_uint32(qid);
        let recipients = RecipientRule::ExplicitPlayer(tgt);
        let packet_bytes = pkt.into_data();
        ev.push(RuntimeEvent {
            source_guid: cg,
            recipients,
            packet_bytes,
        });
    }
}

struct TickCtx<'a> {
    map: &'a mut Map,
    mi: (u16, u32),
    diff_ms: u32,
    ev: Vec<RuntimeEvent>,
}

impl TickCtx<'_> {
    fn despawn(&mut self, g: ObjectGuid) -> bool {
        let _ = self.map.remove_map_object(g);
        false
    }
    fn mv(&mut self, g: ObjectGuid, from: Position, to: Position, spd: f32, vis: f32) -> Position {
        let dt = (f64::from(self.diff_ms) / 1000.0) as f32;
        let next = step_position_toward_like_cpp(from, to, spd * dt);
        let dist = from.distance(&next);
        if dist > 0.01 && self.map.relocate_map_object_like_cpp(g, next).is_ok() {
            let ms = ((dist / spd) * 1000.0).clamp(50.0, 5000.0) as u32;
            let sid = NEXT_SPLINE_ID.fetch_add(1, Ordering::Relaxed);
            let (map_id, instance_id) = self.mi;
            let recipients = RecipientRule::NearbyVisible {
                source_guid: g,
                map_id,
                instance_id,
                source_position: next,
                range: vis.max(90.0),
                required_3d: false,
            };
            let pkt = MonsterMove::single_destination(g, from, sid, ms, 0, next).to_bytes();
            self.ev.push(RuntimeEvent {
                source_guid: g,
                recipients,
                packet_bytes: pkt,
            });
        }
        next
    }
    fn step_escort(&mut self, g: ObjectGuid, e: &mut EState, s: Snap, grp: &[ObjectGuid]) -> bool {
        let (pos, combat, home, vis, q_ok) = s;
        if combat && !e.combat_active {
            e.on_enter_combat(pos);
        } else if !combat && e.combat_active {
            let _ = e.on_leave_combat();
        }
        if home {
            e.on_just_reached_home();
        }
        let dist = grp
            .iter()
            .filter_map(|&m| self.map.get_typed_player(m))
            .map(|p| pos.distance(&p.unit().world().position()))
            .reduce(f32::min);
        let mut keep = true;
        for o in e.update(self.diff_ms, pos, dist, q_ok) {
            match o {
                EOut::MoveToWaypoint { position, run, .. } => {
                    let spd = if run { RUN_SPEED } else { WALK_SPEED };
                    let _ = self.mv(g, pos, position, spd, vis);
                }
                EOut::ReturnToLastPoint(p) => {
                    if self.mv(g, pos, p, RUN_SPEED, vis).distance(&p) <= WP_ARRIVAL {
                        e.on_just_reached_home();
                    }
                }
                EOut::FailQuestForPlayerAndGroup {
                    player_guid,
                    quest_id,
                } => {
                    fail_quest(self.map, g, player_guid, quest_id, &mut self.ev);
                }
                EOut::Despawn => keep = self.despawn(g),
                EOut::EscortCompleted if !e.has_escort_state(S_ESCORT) => keep = false,
                _ => {}
            }
        }
        keep
    }
    fn step_follow(&mut self, g: ObjectGuid, f: &mut FState, s: Snap, grp: &[ObjectGuid]) -> bool {
        let (pos, combat, home, vis, q_ok) = s;
        let mut l_pos = None;
        for &m in grp {
            if let Some(p) = self.map.get_typed_player(m)
                && p.unit().is_alive()
            {
                let mp = p.unit().world().position();
                if m == f.leader_guid || pos.distance(&mp) <= f.max_leader_distance {
                    (f.leader_guid, l_pos) = (m, Some(mp));
                    break;
                }
            }
        }
        if home && matches!(f.on_just_reached_home(), Some(FOut::Despawn)) {
            return self.despawn(g);
        }
        let mut keep = true;
        if !combat {
            for o in f.update(self.diff_ms, pos, l_pos, q_ok) {
                match o {
                    FOut::FollowMoveTo(p) => {
                        let _ = self.mv(g, pos, p, RUN_SPEED, vis);
                    }
                    FOut::AssistAttacker(a) => {
                        let _ = self
                            .map
                            .with_creature_mut_like_cpp(g, |c| c.enter_combat(a));
                    }
                    FOut::FailQuestForPlayerAndGroup {
                        player_guid,
                        quest_id,
                    } => {
                        fail_quest(self.map, g, player_guid, quest_id, &mut self.ev);
                    }
                    FOut::Despawn => keep = self.despawn(g),
                    FOut::ResumeFollow(..) => {}
                }
            }
        }
        keep
    }
}

pub fn tick_escort_and_follower_creatures_on_map_like_cpp(
    manager: &SharedCanonicalMapManager,
    map_id: u16,
    instance_id: u32,
    diff_ms: u32,
) -> Vec<RuntimeEvent> {
    let mi = (map_id, instance_id);
    let Ok(r) = reg().lock() else {
        return Vec::new();
    };
    let work: Vec<_> = r
        .entries
        .iter()
        .filter(|(_, v)| (v.0, v.1) == mi)
        .map(|(&g, v)| (g, v.2.clone()))
        .collect();
    drop(r);
    if work.is_empty() {
        return Vec::new();
    }
    let (mut res, mut events) = (Vec::with_capacity(work.len()), Vec::new());
    if let Ok(mut guard) = manager.lock()
        && let Some(mm) = guard.find_map_mut(u32::from(map_id), instance_id)
    {
        let mut ctx = TickCtx {
            map: mm.map_mut(),
            mi,
            diff_ms,
            ev: Vec::new(),
        };
        for (g, mut ai) in work {
            let Some(c) = ctx.map.get_typed_creature_mut(g) else {
                res.push((g, None));
                continue;
            };
            let keep = if c.is_alive() {
                let (pos, cb) = (c.position(), c.is_in_combat());
                let (hm, vis) = (c.take_ai_just_reached_home(), c.visibility_range_like_cpp());
                let (owner, qid) = match &ai {
                    ActiveAi::Escort(e) => (e.player_guid, e.quest_id),
                    ActiveAi::Follower(f) => (f.leader_guid, f.quest_id),
                };
                let grp = same_map_group(ctx.map, owner);
                let has_q = |&m| {
                    ctx.map
                        .get_typed_player(m)
                        .and_then(|p| p.gameplay_state().quests.status_like_cpp(qid))
                        .is_some_and(|s| matches!(s.status, Q_INCOMP | Q_COMP))
                };
                let snap = (pos, cb, hm, vis, qid == 0 || grp.iter().any(has_q));
                match &mut ai {
                    ActiveAi::Escort(e) => ctx.step_escort(g, e, snap, &grp),
                    ActiveAi::Follower(f) => ctx.step_follow(g, f, snap, &grp),
                }
            } else {
                if let Some((p, q)) = on_died(&mut ai) {
                    fail_quest(ctx.map, g, p, q, &mut ctx.ev);
                }
                false
            };
            res.push((g, keep.then_some(ai)));
        }
        events = ctx.ev;
    }
    if let Ok(mut r) = reg().lock() {
        for (g, upd) in res {
            if let Some(ai) = upd {
                if let Some((_, _, cur)) = r.entries.get_mut(&g) {
                    *cur = ai;
                }
            } else {
                r.entries.remove(&g);
            }
        }
    }
    events
}

pub fn tick_escort_and_follower_creatures_on_maps_like_cpp(
    manager: &SharedCanonicalMapManager,
    players: &PlayerRegistry,
    diff_ms: u32,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }
    let Ok(r) = reg().lock() else {
        return 0;
    };
    let mut maps: Vec<_> = r.entries.values().map(|v| (v.0, v.1)).collect();
    drop(r);
    maps.sort_unstable();
    maps.dedup();
    let (mut recips, mut sent) = (None, 0);
    for (m, i) in maps {
        let count = || reg().lock().map_or(0, |r| r.entries.len());
        let before = count();
        let evs = tick_escort_and_follower_creatures_on_map_like_cpp(manager, m, i, diff_ms);
        if count() < before && !dirty_maps.contains(&(m, i)) {
            dirty_maps.push((m, i));
        }
        for ev in evs {
            match ev.recipients {
                RecipientRule::ExplicitPlayer(pg) => {
                    if let Some(rr) = players.current_registration_like_cpp(pg) {
                        let ok = players
                            .try_send_current_realm_packet(rr, ev.packet_bytes)
                            .is_ok();
                        sent += usize::from(ok);
                    }
                }
                RecipientRule::NearbyVisible {
                    map_id,
                    instance_id,
                    source_position: sp,
                    range,
                    ..
                } => {
                    let list =
                        recips.get_or_insert_with(|| players.creature_text_recipients(|_| None));
                    for r in list {
                        let near = r.is_in_world
                            && (r.map_id, r.instance_id) == (map_id, instance_id)
                            && r.position.distance_2d_sq(&sp) <= range * range;
                        if near {
                            let pkt = ev.packet_bytes.clone();
                            let ok = players.try_send_current_packet(r.registration, pkt).is_ok();
                            sent += usize::from(ok);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    sent
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;
    use wow_ai::EscortWaypointLikeCpp;
    use wow_entities::{PlayerGroupState, PlayerQuestStatusRecord};
    use wow_world_test_support::map_objects::{
        add_canonical_test_creature_on_map, add_canonical_test_player_on_map, shared_map_manager,
    };

    const MV: u16 = ServerOpcodes::OnMonsterMove as u16;
    const FAIL: u16 = ServerOpcodes::QuestUpdateFailed as u16;
    fn op(e: &RuntimeEvent) -> u16 {
        u16::from_le_bytes([e.packet_bytes[0], e.packet_bytes[1]])
    }
    fn on_map<R>(sh: &SharedCanonicalMapManager, i: u32, f: impl FnOnce(&mut Map) -> R) -> R {
        f(sh.lock().unwrap().find_map_mut(0, i).unwrap().map_mut())
    }
    fn q_st(sh: &SharedCanonicalMapManager, i: u32, p: ObjectGuid, q: u32) -> u8 {
        on_map(sh, i, |m| {
            let pl = m.get_typed_player(p).unwrap();
            pl.gameplay_state()
                .quests
                .status_like_cpp(q)
                .unwrap()
                .status
        })
    }
    fn add_player(
        sh: &SharedCanonicalMapManager,
        i: u32,
        g: ObjectGuid,
        x: f32,
        q: u32,
        grp: Option<ObjectGuid>,
    ) {
        add_canonical_test_player_on_map(sh, g, Position::xyz(x, 10.0, 0.0), 0, i);
        on_map(sh, i, |m| {
            let p = m.get_typed_player_mut(g).unwrap();
            let rec = PlayerQuestStatusRecord {
                quest_id: q,
                status: Q_INCOMP,
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: Vec::new(),
                slot: 0,
            };
            p.gameplay_state_mut().quests.insert_status_like_cpp(q, rec);
            if let Some(group_guid) = grp {
                let gs = PlayerGroupState {
                    group_guid,
                    leader_guid: g,
                    role_mask: 0,
                    subgroup: 0,
                };
                p.set_group_like_cpp(Some(gs));
            }
        });
    }

    fn add_npc(sh: &SharedCanonicalMapManager, i: u32, g: ObjectGuid, e: u32, x: f32) {
        add_canonical_test_creature_on_map(sh, g, e, Position::xyz(x, 10.0, 0.0), 0, 0, i);
    }

    #[test]
    fn escort_tick_moves_creature_and_fails_group_quest_with_despawn_when_far() {
        let sh = shared_map_manager();
        let p1 = ObjectGuid::create_player(1, 910_010);
        let p2 = ObjectGuid::create_player(1, 910_011);
        let grp = ObjectGuid::create_group(9101);
        let npc = ObjectGuid::create_creature_like_cpp(0, 0, 9101, 910_001);
        add_player(&sh, 9101, p1, 10.0, 9101, Some(grp));
        add_player(&sh, 9101, p2, 12.0, 9101, Some(grp));
        add_npc(&sh, 9101, npc, 9101, 10.0);
        let wp = EscortWaypointLikeCpp {
            id: 1,
            position: Position::xyz(30.0, 10.0, 0.0),
            wait_time_ms: 0,
        };
        let mut e = EState::new();
        assert!(e.start(p1, 9101, vec![wp], true));
        register_escort_ai_like_cpp(0, 9101, npc, e);
        let ev1 = tick_escort_and_follower_creatures_on_map_like_cpp(&sh, 0, 9101, 500);
        assert_eq!((ev1.len(), op(&ev1[0])), (1, MV));
        on_map(&sh, 9101, |m| {
            assert!(m.get_typed_creature(npc).unwrap().position().x > 12.0);
            m.get_typed_player_mut(p1)
                .unwrap()
                .unit_mut()
                .world_mut()
                .relocate(Position::xyz(200.0, 10.0, 0.0));
            m.get_typed_player_mut(p2)
                .unwrap()
                .unit_mut()
                .world_mut()
                .relocate(Position::xyz(205.0, 10.0, 0.0));
        });
        let ev2 = tick_escort_and_follower_creatures_on_map_like_cpp(&sh, 0, 9101, 500);
        assert_eq!((ev2.len(), ev2.iter().all(|e| op(e) == FAIL)), (2, true));
        assert!(on_map(&sh, 9101, |m| m.get_typed_creature(npc).is_none()));
        let sts = (q_st(&sh, 9101, p1, 9101), q_st(&sh, 9101, p2, 9101));
        assert_eq!(sts, (Q_FAIL, Q_FAIL));
    }

    #[test]
    fn follower_tick_follows_assists_owner_and_fails_quest_on_death() {
        let sh = shared_map_manager();
        let ldr = ObjectGuid::create_player(1, 910_020);
        let npc = ObjectGuid::create_creature_like_cpp(0, 0, 9102, 910_002);
        let atk = ObjectGuid::create_creature_like_cpp(0, 0, 9103, 910_021);
        add_player(&sh, 9102, ldr, 25.0, 9102, None);
        add_npc(&sh, 9102, npc, 9102, 10.0);
        add_npc(&sh, 9102, atk, 9103, 26.0);
        let mut f = FState::new();
        assert!(f.start_follow(ldr, 9102, 2.0, FRAC_PI_2));
        register_follower_ai_like_cpp(0, 9102, npc, f);
        let ev1 = tick_escort_and_follower_creatures_on_map_like_cpp(&sh, 0, 9102, 500);
        assert_eq!((ev1.len(), op(&ev1[0])), (1, MV));
        assert_eq!(notify_follower_owner_attacked_by_like_cpp(&sh, ldr, atk), 1);
        let tgt = on_map(&sh, 9102, |m| {
            let c = m.get_typed_creature(npc).unwrap();
            c.ai_ownership().combat_target
        });
        assert_eq!(tgt, Some(atk));
        let d = notify_escort_or_follower_just_died_like_cpp(&sh, npc);
        assert_eq!((d.len(), op(&d[0])), (1, FAIL));
        assert_eq!(q_st(&sh, 9102, ldr, 9102), Q_FAIL);
        assert!(!unregister_escort_or_follower_like_cpp(npc));
    }
}
