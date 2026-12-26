// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure deterministic `EscortAI` and `FollowerAI` state machines matching C++ 3.4.3
//! `ScriptedEscortAI.{h,cpp}` and `ScriptedFollowerAI.{h,cpp}` (`Wave P2.234 / #48`).

use std::f32::consts::FRAC_PI_2;
use wow_core::{ObjectGuid, Position};

pub const DEFAULT_MAX_PLAYER_DISTANCE_LIKE_CPP: f32 = 100.0;
pub const STATE_ESCORT_NONE_LIKE_CPP: u32 = 0x000;
pub const STATE_ESCORT_ESCORTING_LIKE_CPP: u32 = 0x001;
pub const STATE_ESCORT_RETURNING_LIKE_CPP: u32 = 0x002;
pub const STATE_ESCORT_PAUSED_LIKE_CPP: u32 = 0x004;
pub const STATE_FOLLOW_NONE_LIKE_CPP: u32 = 0x000;
pub const STATE_FOLLOW_INPROGRESS_LIKE_CPP: u32 = 0x001;
pub const STATE_FOLLOW_PAUSED_LIKE_CPP: u32 = 0x002;
pub const STATE_FOLLOW_COMPLETE_LIKE_CPP: u32 = 0x004;
pub const STATE_FOLLOW_PREEVENT_LIKE_CPP: u32 = 0x008;
pub const STATE_FOLLOW_POSTEVENT_LIKE_CPP: u32 = 0x010;
pub const ESCORT_WAYPOINT_ARRIVAL_DIST_LIKE_CPP: f32 = 0.5;
pub const FOLLOWER_UPDATE_INTERVAL_MS_LIKE_CPP: u32 = 1_000;
pub const FOLLOWER_FOLLOW_HYSTERESIS_DIST_LIKE_CPP: f32 = 0.5;
const fn set_flag(bits: &mut u32, flag: u32, on: bool) {
    *bits = if on { *bits | flag } else { *bits & !flag };
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EscortWaypointLikeCpp {
    pub id: u32,
    pub position: Position,
    pub wait_time_ms: u32,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EscortAiOutputLikeCpp {
    None,
    MoveToWaypoint {
        id: u32,
        position: Position,
        run: bool,
    },
    WaypointReached {
        id: u32,
    },
    ReturnToLastPoint(Position),
    EscortCompleted,
    FailQuestForPlayerAndGroup {
        player_guid: ObjectGuid,
        quest_id: u32,
    },
    Despawn,
}
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct EscortAiStateLikeCpp {
    pub player_guid: ObjectGuid,
    pub quest_id: u32,
    pub escort_state: u32,
    pub waypoints: Vec<EscortWaypointLikeCpp>,
    pub current_index: usize,
    pub wait_timer_ms: u32,
    pub max_player_distance: f32,
    pub despawn_at_end: bool,
    pub despawn_at_far: bool,
    pub run_mode: bool,
    pub last_reached_position: Option<Position>,
    pub combat_active: bool,
}
impl Default for EscortAiStateLikeCpp {
    fn default() -> Self {
        Self {
            player_guid: ObjectGuid::EMPTY,
            quest_id: 0,
            escort_state: STATE_ESCORT_NONE_LIKE_CPP,
            waypoints: Vec::new(),
            current_index: 0,
            wait_timer_ms: 0,
            max_player_distance: DEFAULT_MAX_PLAYER_DISTANCE_LIKE_CPP,
            despawn_at_end: true,
            despawn_at_far: true,
            run_mode: false,
            last_reached_position: None,
            combat_active: false,
        }
    }
}
impl EscortAiStateLikeCpp {
    pub fn new() -> Self {
        Self::default()
    }
    pub const fn has_escort_state(&self, s: u32) -> bool {
        (self.escort_state & s) != 0
    }
    pub const fn set_despawn_at_end(&mut self, v: bool) {
        self.despawn_at_end = v;
    }
    pub const fn set_despawn_at_far(&mut self, v: bool) {
        self.despawn_at_far = v;
    }
    pub const fn set_max_player_distance(&mut self, d: f32) {
        self.max_player_distance = d;
    }
    pub const fn set_escort_paused(&mut self, on: bool) {
        if self.has_escort_state(STATE_ESCORT_ESCORTING_LIKE_CPP) {
            set_flag(&mut self.escort_state, STATE_ESCORT_PAUSED_LIKE_CPP, on);
        }
    }
    pub const fn on_enter_combat(&mut self, pos: Position) {
        (self.combat_active, self.last_reached_position) = (true, Some(pos));
    }
    pub const fn on_just_reached_home(&mut self) {
        self.combat_active = false;
        self.escort_state &= !STATE_ESCORT_RETURNING_LIKE_CPP;
    }
    const fn fail_out(&self) -> EscortAiOutputLikeCpp {
        EscortAiOutputLikeCpp::FailQuestForPlayerAndGroup {
            player_guid: self.player_guid,
            quest_id: self.quest_id,
        }
    }
    pub fn start(&mut self, p: ObjectGuid, q: u32, w: Vec<EscortWaypointLikeCpp>, r: bool) -> bool {
        if self.combat_active || self.has_escort_state(STATE_ESCORT_ESCORTING_LIKE_CPP) {
            return false;
        }
        if !w.is_empty() {
            self.waypoints = w;
        }
        if self.waypoints.is_empty() {
            return false;
        }
        (self.player_guid, self.quest_id, self.run_mode) = (p, q, r);
        (self.current_index, self.wait_timer_ms) = (0, 0);
        self.escort_state = STATE_ESCORT_ESCORTING_LIKE_CPP;
        true
    }
    pub fn on_leave_combat(&mut self) -> Option<EscortAiOutputLikeCpp> {
        self.combat_active = false;
        if !self.has_escort_state(STATE_ESCORT_ESCORTING_LIKE_CPP) {
            return None;
        }
        self.escort_state |= STATE_ESCORT_RETURNING_LIKE_CPP;
        self.last_reached_position
            .map(EscortAiOutputLikeCpp::ReturnToLastPoint)
    }
    pub fn on_just_died(&mut self) -> EscortAiOutputLikeCpp {
        let active = self.has_escort_state(STATE_ESCORT_ESCORTING_LIKE_CPP);
        let ok = active && !self.player_guid.is_empty() && self.quest_id != 0;
        (self.combat_active, self.escort_state) = (false, STATE_ESCORT_NONE_LIKE_CPP);
        if ok {
            return self.fail_out();
        }
        EscortAiOutputLikeCpp::None
    }
    pub fn update(
        &mut self,
        diff_ms: u32,
        pos: Position,
        dist: Option<f32>,
        quest_active: bool,
    ) -> Vec<EscortAiOutputLikeCpp> {
        use EscortAiOutputLikeCpp as O;
        if !self.has_escort_state(STATE_ESCORT_ESCORTING_LIKE_CPP) || self.combat_active {
            return Vec::new();
        }
        if self.has_escort_state(STATE_ESCORT_RETURNING_LIKE_CPP) {
            if let Some(p) = self.last_reached_position {
                return vec![O::ReturnToLastPoint(p)];
            }
            self.escort_state &= !STATE_ESCORT_RETURNING_LIKE_CPP;
        }
        let mut out = Vec::new();
        let far = dist.is_none_or(|d| d > self.max_player_distance);
        let bad = far || (self.quest_id != 0 && !quest_active);
        if !self.player_guid.is_empty() && bad && (self.despawn_at_far || self.quest_id != 0) {
            if self.quest_id != 0 {
                out.push(self.fail_out());
            }
            if self.despawn_at_far {
                out.push(O::Despawn);
            }
            self.escort_state = STATE_ESCORT_NONE_LIKE_CPP;
            return out;
        }
        if self.has_escort_state(STATE_ESCORT_PAUSED_LIKE_CPP) {
            return out;
        }
        if self.wait_timer_ms > diff_ms {
            self.wait_timer_ms -= diff_ms;
            return out;
        }
        self.wait_timer_ms = 0;
        if let Some(&wp) = self.waypoints.get(self.current_index)
            && pos.distance(&wp.position) <= ESCORT_WAYPOINT_ARRIVAL_DIST_LIKE_CPP
        {
            self.last_reached_position = Some(wp.position);
            out.push(O::WaypointReached { id: wp.id });
            self.current_index += 1;
            if wp.wait_time_ms > 0 {
                self.wait_timer_ms = wp.wait_time_ms;
                return out;
            }
        }
        if let Some(&wp) = self.waypoints.get(self.current_index) {
            let (id, position, run) = (wp.id, wp.position, self.run_mode);
            out.push(O::MoveToWaypoint { id, position, run });
        } else {
            out.push(O::EscortCompleted);
            if self.despawn_at_end {
                out.push(O::Despawn);
            }
            self.escort_state &= !STATE_ESCORT_ESCORTING_LIKE_CPP;
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FollowerAiOutputLikeCpp {
    FollowMoveTo(Position),
    ResumeFollow(ObjectGuid, f32, f32),
    AssistAttacker(ObjectGuid),
    FailQuestForPlayerAndGroup {
        player_guid: ObjectGuid,
        quest_id: u32,
    },
    Despawn,
}
#[derive(Debug, Clone, PartialEq)]
pub struct FollowerAiStateLikeCpp {
    pub leader_guid: ObjectGuid,
    pub quest_id: u32,
    pub follow_state: u32,
    pub follow_dist: f32,
    pub follow_angle: f32,
    pub update_follow_timer_ms: u32,
    pub max_leader_distance: f32,
}
impl Default for FollowerAiStateLikeCpp {
    fn default() -> Self {
        Self {
            leader_guid: ObjectGuid::EMPTY,
            quest_id: 0,
            follow_state: STATE_FOLLOW_NONE_LIKE_CPP,
            follow_dist: 1.0,
            follow_angle: FRAC_PI_2,
            update_follow_timer_ms: FOLLOWER_UPDATE_INTERVAL_MS_LIKE_CPP,
            max_leader_distance: DEFAULT_MAX_PLAYER_DISTANCE_LIKE_CPP,
        }
    }
}
impl FollowerAiStateLikeCpp {
    pub fn new() -> Self {
        Self::default()
    }
    pub const fn has_follow_state(&self, s: u32) -> bool {
        (self.follow_state & s) != 0
    }
    const fn stopped(&self) -> bool {
        self.has_follow_state(STATE_FOLLOW_PAUSED_LIKE_CPP | STATE_FOLLOW_COMPLETE_LIKE_CPP)
    }
    const fn fail_out(&self) -> FollowerAiOutputLikeCpp {
        FollowerAiOutputLikeCpp::FailQuestForPlayerAndGroup {
            player_guid: self.leader_guid,
            quest_id: self.quest_id,
        }
    }
    pub const fn set_follow_paused(&mut self, on: bool) {
        let active = self.has_follow_state(STATE_FOLLOW_INPROGRESS_LIKE_CPP);
        if active && !self.has_follow_state(STATE_FOLLOW_COMPLETE_LIKE_CPP) {
            set_flag(&mut self.follow_state, STATE_FOLLOW_PAUSED_LIKE_CPP, on);
        }
    }
    pub const fn set_follow_complete(&mut self, end: bool) {
        set_flag(&mut self.follow_state, STATE_FOLLOW_POSTEVENT_LIKE_CPP, end);
        self.follow_state |= STATE_FOLLOW_COMPLETE_LIKE_CPP;
    }
    pub fn start_follow(&mut self, ldr: ObjectGuid, q: u32, dist: f32, angle: f32) -> bool {
        if ldr.is_empty() || self.has_follow_state(STATE_FOLLOW_INPROGRESS_LIKE_CPP) {
            return false;
        }
        (self.leader_guid, self.quest_id, self.follow_angle) = (ldr, q, angle);
        self.follow_dist = if dist > 0.0 { dist } else { 1.0 };
        self.follow_state = STATE_FOLLOW_INPROGRESS_LIKE_CPP;
        self.update_follow_timer_ms = FOLLOWER_UPDATE_INTERVAL_MS_LIKE_CPP;
        true
    }
    pub fn owner_attacked_by(&self, atk: ObjectGuid) -> Option<FollowerAiOutputLikeCpp> {
        let ok = !atk.is_empty() && self.has_follow_state(STATE_FOLLOW_INPROGRESS_LIKE_CPP);
        (ok && !self.stopped()).then_some(FollowerAiOutputLikeCpp::AssistAttacker(atk))
    }
    pub fn on_just_reached_home(&mut self) -> Option<FollowerAiOutputLikeCpp> {
        use FollowerAiOutputLikeCpp as O;
        if !self.has_follow_state(STATE_FOLLOW_INPROGRESS_LIKE_CPP) {
            return None;
        }
        if self.leader_guid.is_empty() {
            self.follow_state = STATE_FOLLOW_NONE_LIKE_CPP;
            return Some(O::Despawn);
        }
        let r = O::ResumeFollow(self.leader_guid, self.follow_dist, self.follow_angle);
        (!self.stopped()).then_some(r)
    }
    pub fn on_just_died(&mut self) -> Option<FollowerAiOutputLikeCpp> {
        let active = self.has_follow_state(STATE_FOLLOW_INPROGRESS_LIKE_CPP)
            && !self.has_follow_state(STATE_FOLLOW_COMPLETE_LIKE_CPP);
        let ok = active && !self.leader_guid.is_empty() && self.quest_id != 0;
        self.follow_state = STATE_FOLLOW_NONE_LIKE_CPP;
        ok.then(|| self.fail_out())
    }
    pub fn update(
        &mut self,
        diff_ms: u32,
        pos: Position,
        leader_pos: Option<Position>,
        quest_active: bool,
    ) -> Vec<FollowerAiOutputLikeCpp> {
        use FollowerAiOutputLikeCpp as O;
        if !self.has_follow_state(STATE_FOLLOW_INPROGRESS_LIKE_CPP) {
            return Vec::new();
        }
        let mut out = Vec::new();
        if diff_ms >= self.update_follow_timer_ms {
            self.update_follow_timer_ms = FOLLOWER_UPDATE_INTERVAL_MS_LIKE_CPP;
            if self.has_follow_state(STATE_FOLLOW_COMPLETE_LIKE_CPP) {
                if self.has_follow_state(STATE_FOLLOW_POSTEVENT_LIKE_CPP) {
                    return out;
                }
                self.follow_state = STATE_FOLLOW_NONE_LIKE_CPP;
                return vec![O::Despawn];
            }
            let far = leader_pos.is_none_or(|p| pos.distance(&p) > self.max_leader_distance);
            if far || (self.quest_id != 0 && !quest_active) {
                if self.quest_id != 0 && !self.leader_guid.is_empty() {
                    out.push(self.fail_out());
                }
                self.follow_state = STATE_FOLLOW_NONE_LIKE_CPP;
                out.push(O::Despawn);
                return out;
            }
        } else {
            self.update_follow_timer_ms -= diff_ms;
        }
        if !self.stopped()
            && let Some(lp) = leader_pos
            && pos.distance(&lp) <= self.max_leader_distance
        {
            let tgt = lp.point_at_distance(self.follow_dist, self.follow_angle);
            if pos.distance(&tgt) > FOLLOWER_FOLLOW_HYSTERESIS_DIST_LIKE_CPP {
                out.push(O::FollowMoveTo(tgt));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{EscortAiOutputLikeCpp as E, FollowerAiOutputLikeCpp as F, *};
    fn wp(id: u32, x: f32, wait_time_ms: u32) -> EscortWaypointLikeCpp {
        EscortWaypointLikeCpp {
            id,
            position: Position::xyz(x, 0.0, 0.0),
            wait_time_ms,
        }
    }
    fn ef(player_guid: ObjectGuid, quest_id: u32) -> E {
        E::FailQuestForPlayerAndGroup {
            player_guid,
            quest_id,
        }
    }
    #[test]
    fn escort_advances_waypoints_waits_and_completes_with_despawn() {
        let p = ObjectGuid::create_player(1, 100);
        let (w1, w2) = (wp(1, 10.0, 1_000), wp(2, 20.0, 0));
        let mut e = EscortAiStateLikeCpp::new();
        assert!(e.start(p, 500, vec![w1, w2], true));
        let u1 = e.update(200, Position::ZERO, Some(5.0), true);
        assert!(matches!(u1[..], [E::MoveToWaypoint { id: 1, .. }]));
        let r1 = e.update(200, w1.position, Some(5.0), true);
        assert_eq!(r1, [E::WaypointReached { id: 1 }]);
        assert!(e.update(500, w1.position, Some(5.0), true).is_empty());
        e.set_escort_paused(true);
        assert!(e.update(500, w1.position, Some(5.0), true).is_empty());
        e.set_escort_paused(false);
        let u2 = e.update(500, w1.position, Some(5.0), true);
        assert!(matches!(u2[..], [E::MoveToWaypoint { id: 2, .. }]));
        let end = [E::WaypointReached { id: 2 }, E::EscortCompleted, E::Despawn];
        assert_eq!(e.update(200, w2.position, Some(5.0), true), end);
    }
    #[test]
    fn escort_combat_return_to_last_point_and_death_quest_fail() {
        let (p, c) = (
            ObjectGuid::create_player(1, 101),
            Position::xyz(5.0, 2.0, 0.0),
        );
        let mut e = EscortAiStateLikeCpp::new();
        assert!(e.start(p, 601, vec![wp(1, 15.0, 0)], false));
        e.on_enter_combat(c);
        assert!(e.update(500, c, Some(4.0), true).is_empty());
        assert_eq!(e.on_leave_combat(), Some(E::ReturnToLastPoint(c)));
        let ret = e.update(500, Position::xyz(8.0, 2.0, 0.0), Some(4.0), true);
        assert_eq!(ret, [E::ReturnToLastPoint(c)]);
        e.on_just_reached_home();
        let mv = e.update(200, c, Some(4.0), true);
        assert!(matches!(mv[..], [E::MoveToWaypoint { id: 1, .. }]));
        assert_eq!((e.on_just_died(), e.on_just_died()), (ef(p, 601), E::None));
    }
    #[test]
    fn escort_fails_quest_and_despawns_when_player_too_far_or_quest_abandoned() {
        let (p, z) = (ObjectGuid::create_player(1, 102), Position::ZERO);
        let mut e = EscortAiStateLikeCpp::new();
        e.set_max_player_distance(80.0);
        assert!(e.start(p, 701, vec![wp(1, 30.0, 0)], false));
        assert_eq!(e.update(100, z, Some(85.0), true), [ef(p, 701), E::Despawn]);
        e.set_despawn_at_far(false);
        assert!(e.start(p, 702, vec![wp(1, 30.0, 0)], false));
        assert_eq!(e.update(100, z, Some(10.0), false), [ef(p, 702)]);
    }
    #[test]
    fn follower_follows_assists_resumes_after_home_and_despawns_on_far_or_complete() {
        let (l, z) = (ObjectGuid::create_player(1, 103), Position::ZERO);
        let atk = ObjectGuid::create_creature_like_cpp(0, 0, 500, 1);
        let px = |x| Some(Position::xyz(x, 0.0, 0.0));
        let mut f = FollowerAiStateLikeCpp::new();
        assert!(f.start_follow(l, 801, 2.0, FRAC_PI_2));
        let mv = f.update(500, z, px(10.0), true);
        assert!(matches!(mv[..], [F::FollowMoveTo(_)]));
        assert_eq!(f.owner_attacked_by(atk), Some(F::AssistAttacker(atk)));
        f.set_follow_paused(true);
        assert!(f.owner_attacked_by(atk).is_none() && f.on_just_reached_home().is_none());
        f.set_follow_paused(false);
        let res = Some(F::ResumeFollow(l, 2.0, FRAC_PI_2));
        assert_eq!(f.on_just_reached_home(), res);
        let u = f.update(1_000, z, px(150.0), true);
        assert!(matches!(
            u[0],
            F::FailQuestForPlayerAndGroup { quest_id: 801, .. }
        ));
        assert_eq!(u.get(1), Some(&F::Despawn));
        assert!(f.start_follow(l, 802, 2.0, FRAC_PI_2));
        f.set_follow_complete(true);
        assert!(f.update(1_000, z, px(5.0), true).is_empty());
        f.set_follow_complete(false);
        assert_eq!(f.update(1_000, z, px(5.0), true), [F::Despawn]);
    }
}
