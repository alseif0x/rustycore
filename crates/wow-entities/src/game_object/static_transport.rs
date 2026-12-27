// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! WotLK 3.4.3 `GameObjectType::Transport` (`GAMEOBJECT_TYPE_TRANSPORT = 11`:
//! elevators, lifts, Deeprun Tram, `GameObject.cpp:126-445, 994-998, 1075-1086, 3984-4008`,
//! `SharedDefines.h:2930, 2940-2945`, Wave P2.230 / `#48`).

use super::*;
use crate::calculate_passenger_position;

/// C++ `GO_DYNFLAG_LO_INVERTED_MOVEMENT` (`SharedDefines.h:2930`).
pub const GO_DYNFLAG_LO_INVERTED_MOVEMENT_LIKE_CPP: u32 = 0x0100;
/// C++ `GO_STATE_TRANSPORT_ACTIVE` (`SharedDefines.h:2940`).
pub const GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP: i8 = 24;
/// C++ `GO_STATE_TRANSPORT_STOPPED` (`SharedDefines.h:2941`, first stop frame).
pub const GO_STATE_TRANSPORT_STOPPED_RAW_LIKE_CPP: i8 = 25;
/// C++ `MAX_GO_STATE_TRANSPORT_STOP_FRAMES` (`SharedDefines.h:2945`).
pub const MAX_GO_STATE_TRANSPORT_STOP_FRAMES_LIKE_CPP: usize = 9;
/// C++ `GameObjectType::Transport::PositionUpdateInterval = 50ms` (`GameObject.cpp:129`).
pub const STATIC_TRANSPORT_POSITION_UPDATE_INTERVAL_MS_LIKE_CPP: u32 = 50;

/// Template `data[]` indices for `Timeto2ndfloor..Timeto10thfloor` (`GameObjectData.h:261-281`).
const STOP_FRAME_DATA_INDICES_LIKE_CPP: [usize; MAX_GO_STATE_TRANSPORT_STOP_FRAMES_LIKE_CPP] =
    [0, 6, 8, 10, 12, 14, 16, 18, 20];

/// Template `data[]` indices for `Reached1stfloor..Reached10thfloor` (`GameObjectData.h:264-282`).
const REACHED_FLOOR_EVENT_DATA_INDICES_LIKE_CPP: [usize; 10] = [3, 4, 7, 9, 11, 13, 15, 17, 19, 21];

/// Decoupled animation sampler implemented over `TransportAnimationInfoLikeCpp` so
/// `wow-entities` stays free of a `wow-data` dependency edge.
pub trait StaticTransportAnimSamplerLikeCpp {
    fn total_time(&self) -> u32;
    fn prev_pos(&self, time: u32) -> Option<(u32, [f32; 3])>;
    fn next_pos(&self, time: u32) -> Option<(u32, [f32; 3])>;
    fn prev_rot(&self, time: u32) -> Option<(u32, [f32; 4])>;
    fn next_rot(&self, time: u32) -> Option<(u32, [f32; 4])>;
}

/// Canonical runtime state for C++ `GameObjectType::Transport` (`GAMEOBJECT_TYPE_TRANSPORT = 11`).
#[derive(Debug, Clone, PartialEq)]
pub struct StaticTransportStateLikeCpp {
    pub stop_frames: Vec<u32>,
    pub floor_events: [u32; 10],
    pub start_open: bool,
    pub path_progress: u32,
    pub state_change_time: u32,
    pub state_change_progress: u32,
    pub position_update_timer_ms: u32,
    pub auto_cycle_between_stop_frames: bool,
    pub passengers: HashSet<ObjectGuid>,
}

impl StaticTransportStateLikeCpp {
    #[must_use]
    pub fn from_template_data(data: &[u32; MAX_GAMEOBJECT_DATA]) -> Self {
        let mut stop_frames = Vec::new();
        for idx in STOP_FRAME_DATA_INDICES_LIKE_CPP {
            let t = data[idx];
            if t > 0 {
                stop_frames.push(t);
            } else {
                break;
            }
        }
        let mut floor_events = [0u32; 10];
        for (slot, &idx) in REACHED_FLOOR_EVENT_DATA_INDICES_LIKE_CPP.iter().enumerate() {
            floor_events[slot] = data[idx];
        }
        Self {
            stop_frames,
            floor_events,
            start_open: data[1] != 0,
            path_progress: 0,
            state_change_time: 0,
            state_change_progress: 0,
            position_update_timer_ms: STATIC_TRANSPORT_POSITION_UPDATE_INTERVAL_MS_LIKE_CPP,
            auto_cycle_between_stop_frames: false,
            passengers: HashSet::new(),
        }
    }
}

/// Side-effect summary emitted by one `GameObject::tick_static_transport_like_cpp` step.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StaticTransportTickOutputLikeCpp {
    pub relocated: bool,
    pub new_position: Option<Position>,
    pub new_local_rotation: Option<[f32; 4]>,
    pub reached_floor_event_id: Option<u32>,
    pub auto_cycled_to_state: Option<i8>,
    pub passengers: Vec<ObjectGuid>,
}

/// C++ `G3D::Vector3 * G3D::Matrix3(G3D::Quat)` (`GameObject.cpp:301-315`,
/// `Matrix3.cpp:122-142`, `Matrix3.h:185-188`): row-vector times rotation matrix.
#[must_use]
pub fn rotate_vec3_by_parent_quat_like_cpp(v: [f32; 3], q: [f32; 4]) -> [f32; 3] {
    let norm_sq = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if norm_sq <= f32::EPSILON {
        return v;
    }
    let inv = norm_sq.sqrt().recip();
    let x = q[0] * inv;
    let y = q[1] * inv;
    let z = q[2] * inv;
    let w = q[3] * inv;

    let xx = 2.0 * x * x;
    let xy = 2.0 * x * y;
    let xz = 2.0 * x * z;
    let xw = 2.0 * x * w;
    let yy = 2.0 * y * y;
    let yz = 2.0 * y * z;
    let yw = 2.0 * y * w;
    let zz = 2.0 * z * z;
    let zw = 2.0 * z * w;

    // Matrix3(Quat) rows:
    let m0 = [1.0 - yy - zz, xy - zw, xz + yw];
    let m1 = [xy + zw, 1.0 - xx - zz, yz - xw];
    let m2 = [xz - yw, yz + xw, 1.0 - xx - yy];

    // Row-vector multiplication `v * M`: out[c] = sum_r v[r] * M[r][c]
    [
        v[0] * m0[0] + v[1] * m1[0] + v[2] * m2[0],
        v[0] * m0[1] + v[1] * m1[1] + v[2] * m2[1],
        v[0] * m0[2] + v[1] * m1[2] + v[2] * m2[2],
    ]
}

/// Shortest-arc quaternion spherical linear interpolation (`G3D::Quat::slerp`, `GameObject.cpp:334`).
#[must_use]
pub fn slerp_quat_like_cpp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let norm = |q: [f32; 4]| {
        let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        if len <= f32::EPSILON {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
        }
    };
    let qa = norm(a);
    let mut qb = norm(b);
    let mut dot = qa[0] * qb[0] + qa[1] * qb[1] + qa[2] * qb[2] + qa[3] * qb[3];
    if dot < 0.0 {
        dot = -dot;
        qb = [-qb[0], -qb[1], -qb[2], -qb[3]];
    }
    let alpha = t.clamp(0.0, 1.0);
    if dot > 0.9995 {
        return norm([
            qa[0] + alpha * (qb[0] - qa[0]),
            qa[1] + alpha * (qb[1] - qa[1]),
            qa[2] + alpha * (qb[2] - qa[2]),
            qa[3] + alpha * (qb[3] - qa[3]),
        ]);
    }
    let theta_0 = dot.clamp(-1.0, 1.0).acos();
    let sin_theta_0 = theta_0.sin();
    let theta = theta_0 * alpha;
    let s0 = (theta_0 - theta).sin() / sin_theta_0;
    let s1 = theta.sin() / sin_theta_0;
    norm([
        s0 * qa[0] + s1 * qb[0],
        s0 * qa[1] + s1 * qb[1],
        s0 * qa[2] + s1 * qb[2],
        s0 * qa[3] + s1 * qb[3],
    ])
}

impl GameObject {
    /// Initialize `GameObjectType::Transport` (`GameObject.cpp:997, 1075-1086`).
    pub fn init_static_transport_like_cpp(
        &mut self,
        template: &GameObjectTemplateLifecycleRecord,
        anim_progress: u8,
    ) {
        self.world
            .object_mut()
            .create_flags_mut()
            .insert(CreateObjectFlags::SERVER_TIME);
        let state = StaticTransportStateLikeCpp::from_template_data(&template.data);
        let initial_go_state = if state.start_open {
            GO_STATE_TRANSPORT_STOPPED_RAW_LIKE_CPP
        } else {
            GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP
        };
        self.static_transport_like_cpp = Some(state);
        self.set_static_transport_go_state_like_cpp(initial_go_state, 0, 1);
        self.set_go_anim_progress_like_cpp(anim_progress);
    }

    #[must_use]
    pub const fn static_transport_like_cpp(&self) -> Option<&StaticTransportStateLikeCpp> {
        self.static_transport_like_cpp.as_ref()
    }

    pub fn static_transport_mut_like_cpp(&mut self) -> Option<&mut StaticTransportStateLikeCpp> {
        self.static_transport_like_cpp.as_mut()
    }

    /// C++ `GameObject::GetPauseTimes` (`GameObject.cpp:3984-3990`).
    #[must_use]
    pub fn static_transport_pause_times_like_cpp(&self) -> &[u32] {
        self.static_transport_like_cpp
            .as_ref()
            .map_or(&[], |s| s.stop_frames.as_slice())
    }

    /// Update local quaternion and recompute packed local rotation (`GameObject::SetLocalRotation`).
    pub fn set_local_rotation_like_cpp(&mut self, rotation: [f32; 4]) {
        self.local_rotation = rotation;
        self.packed_rotation = pack_gameobject_local_rotation(rotation);
    }

    /// C++ `GameObject::EnableAutoCycleBetweenStopFrames` (`GameObject.cpp:274`).
    pub fn set_static_transport_auto_cycle_like_cpp(&mut self, enabled: bool) {
        if let Some(st) = self.static_transport_like_cpp.as_mut() {
            st.auto_cycle_between_stop_frames = enabled;
        }
    }

    /// C++ `GameObjectType::Transport::AddPassenger` (`GameObject.cpp:437-446`).
    pub fn add_static_transport_passenger_like_cpp(&mut self, passenger_guid: ObjectGuid) -> bool {
        if !self.world.object().is_in_world() || passenger_guid.is_empty() {
            return false;
        }
        let Some(st) = self.static_transport_like_cpp.as_mut() else {
            return false;
        };
        st.passengers.insert(passenger_guid)
    }

    /// C++ `GameObjectType::Transport::RemovePassenger` (`GameObject.cpp:448-455`).
    pub fn remove_static_transport_passenger_like_cpp(
        &mut self,
        passenger_guid: ObjectGuid,
    ) -> bool {
        let Some(st) = self.static_transport_like_cpp.as_mut() else {
            return false;
        };
        st.passengers.remove(&passenger_guid)
    }

    #[must_use]
    pub fn static_transport_passengers_like_cpp(&self) -> Option<&HashSet<ObjectGuid>> {
        self.static_transport_like_cpp
            .as_ref()
            .map(|s| &s.passengers)
    }

    /// C++ `TransportBase::CalculatePassengerPosition` for this `StaticTransport`.
    #[must_use]
    pub fn calculate_static_transport_passenger_position_like_cpp(
        &self,
        local_offset: Position,
    ) -> Position {
        calculate_passenger_position(local_offset, self.world.position())
    }

    /// Raw `GameObjectData::State` setter with full C++ `GameObjectType::Transport::OnStateChanged`
    /// semantics (`GameObject.cpp:345-402`) supporting all 9 stop frames (`25..=33`).
    pub fn set_static_transport_go_state_like_cpp(
        &mut self,
        requested_state: i8,
        now_ms: u32,
        period_ms: u32,
    ) {
        let old_state = self.data.state;
        let new_state = if let Some(st) = self.static_transport_like_cpp.as_ref() {
            if st.stop_frames.is_empty() {
                GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP
            } else {
                let max_state = GO_STATE_TRANSPORT_STOPPED_RAW_LIKE_CPP
                    .saturating_add((st.stop_frames.len().saturating_sub(1)) as i8);
                requested_state.clamp(GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP, max_state)
            }
        } else {
            requested_state
        };

        self.set_i8_field(GAME_OBJECT_DATA_STATE_BIT, new_state, |data| {
            &mut data.state
        });

        let Some(st) = self.static_transport_like_cpp.as_mut() else {
            return;
        };
        if st.stop_frames.is_empty() {
            return;
        }

        let stop_path_progress: i32 = if new_state == GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP {
            0
        } else {
            let idx = (new_state - GO_STATE_TRANSPORT_STOPPED_RAW_LIKE_CPP) as usize;
            st.stop_frames.get(idx).copied().unwrap_or(0) as i32
        };

        st.state_change_time = now_ms;
        st.state_change_progress = st.path_progress;
        let path_progress = st.path_progress;
        let pause_times_count = st.stop_frames.len() as i32;
        let time_to_stop = (path_progress as i32 - stop_path_progress).unsigned_abs();
        let period = period_ms.max(1);

        self.set_level(now_ms.wrapping_add(time_to_stop));
        self.set_path_progress_for_client(path_progress as f32 / period as f32);

        let inverted = if old_state == GoState::Active as i8 || old_state == new_state {
            (path_progress as i32) > stop_path_progress
        } else {
            let mut new_to_old = i32::from(new_state) - i32::from(old_state);
            if new_to_old < 0 {
                new_to_old += pause_times_count + 1;
            }
            let mut old_to_new = i32::from(old_state) - i32::from(new_state);
            if old_to_new < 0 {
                old_to_new += pause_times_count + 1;
            }
            let is_at_start_of_path = path_progress == 0;
            old_to_new < new_to_old && !is_at_start_of_path
        };

        if inverted {
            self.world
                .object_mut()
                .set_dynamic_flag(GO_DYNFLAG_LO_INVERTED_MOVEMENT_LIKE_CPP);
        } else {
            self.world
                .object_mut()
                .remove_dynamic_flag(GO_DYNFLAG_LO_INVERTED_MOVEMENT_LIKE_CPP);
        }
    }

    /// C++ `GameObjectType::Transport::Update(diff)` (`GameObject.cpp:180-343`).
    pub fn tick_static_transport_like_cpp(
        &mut self,
        diff_ms: u32,
        now_ms: u32,
        sampler: &dyn StaticTransportAnimSamplerLikeCpp,
    ) -> StaticTransportTickOutputLikeCpp {
        let mut out = StaticTransportTickOutputLikeCpp::default();
        let period = sampler.total_time();
        if period == 0 {
            return out;
        }
        let Some(st) = self.static_transport_like_cpp.as_mut() else {
            return out;
        };

        if st.position_update_timer_ms > diff_ms {
            st.position_update_timer_ms -= diff_ms;
            return out;
        }
        st.position_update_timer_ms = STATIC_TRANSPORT_POSITION_UPDATE_INTERVAL_MS_LIKE_CPP;

        let cur_state = self.data.state;
        let inverted = self
            .world
            .object()
            .has_dynamic_flag(GO_DYNFLAG_LO_INVERTED_MOVEMENT_LIKE_CPP);

        let new_progress: u32;
        let mut reached_event: Option<u32> = None;
        let mut next_auto_cycle_state: Option<i8> = None;

        if st.stop_frames.is_empty() {
            new_progress = now_ms % period;
        } else {
            let stop_target_time: i32 = if cur_state == GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP {
                0
            } else {
                let idx = (cur_state - GO_STATE_TRANSPORT_STOPPED_RAW_LIKE_CPP).max(0) as usize;
                st.stop_frames
                    .get(idx)
                    .or_else(|| st.stop_frames.last())
                    .copied()
                    .unwrap_or(0) as i32
            };

            let level_target_ms = self.data.level as u32;
            if now_ms < level_target_ms {
                let time_to_stop = (level_target_ms.wrapping_sub(st.state_change_time)) as i32;
                if time_to_stop > 0 {
                    let stop_source_pct = st.state_change_progress as f32 / period as f32;
                    let mut stop_target_pct = stop_target_time as f32 / period as f32;
                    let time_since_pct =
                        now_ms.wrapping_sub(st.state_change_time) as f32 / time_to_stop as f32;

                    let progress_pct = if !inverted {
                        if cur_state == GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP {
                            stop_target_pct = 1.0;
                        }
                        let mut path_between = stop_target_pct - stop_source_pct;
                        if path_between < 0.0 {
                            path_between += 1.0;
                        }
                        let mut p = path_between * time_since_pct + stop_source_pct;
                        if p > 1.0 {
                            p -= 1.0;
                        }
                        p
                    } else {
                        let mut path_between = stop_source_pct - stop_target_pct;
                        if path_between < 0.0 {
                            path_between += 1.0;
                        }
                        let mut p = stop_source_pct - path_between * time_since_pct;
                        if p < 0.0 {
                            p += 1.0;
                        }
                        p
                    };
                    new_progress = ((period as f32 * progress_pct) as u32) % period;
                } else {
                    new_progress = stop_target_time.max(0) as u32;
                }
            } else {
                new_progress = stop_target_time.max(0) as u32;
            }

            if new_progress as i32 == stop_target_time && new_progress != st.path_progress {
                let floor_idx = (cur_state - GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP) as usize;
                if floor_idx < st.floor_events.len() {
                    let ev = st.floor_events[floor_idx];
                    if ev != 0 {
                        reached_event = Some(ev);
                    }
                }
                if st.auto_cycle_between_stop_frames {
                    let next_state = if cur_state == GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP {
                        GO_STATE_TRANSPORT_STOPPED_RAW_LIKE_CPP
                    } else if usize::from(
                        (cur_state - GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP) as u8,
                    ) == st.stop_frames.len()
                    {
                        cur_state - 1
                    } else if inverted {
                        cur_state - 1
                    } else {
                        cur_state + 1
                    };
                    next_auto_cycle_state = Some(next_state);
                }
            }
        }

        out.reached_floor_event_id = reached_event;
        if let Some(next_state) = next_auto_cycle_state {
            // Update `path_progress` to `new_progress` first so `OnStateChanged` sees the
            // exact reached stop-frame progress (`GameObject.cpp:287, 368`) before applying!
            if let Some(st_mut) = self.static_transport_like_cpp.as_mut() {
                st_mut.path_progress = new_progress;
            }
            self.set_static_transport_go_state_like_cpp(next_state, now_ms, period);
            out.auto_cycled_to_state = Some(next_state);
        } else {
            let st_mut = self.static_transport_like_cpp.as_mut().unwrap();
            if st_mut.path_progress == new_progress {
                return out;
            }
            st_mut.path_progress = new_progress;
        }

        if let (Some((t0, p0)), Some((t1, p1))) = (
            sampler.prev_pos(new_progress),
            sampler.next_pos(new_progress),
        ) {
            let mut dst = p1;
            if p0 != p1 && t1 != t0 {
                let anim_progress =
                    new_progress.wrapping_sub(t0) as f32 / t1.wrapping_sub(t0) as f32;
                dst = [
                    p0[0] + (p1[0] - p0[0]) * anim_progress,
                    p0[1] + (p1[1] - p0[1]) * anim_progress,
                    p0[2] + (p1[2] - p0[2]) * anim_progress,
                ];
            }
            let rotated = rotate_vec3_by_parent_quat_like_cpp(dst, self.data.parent_rotation);
            let st_pos = self.stationary_position;
            let new_pos = Position::new(
                st_pos.x + rotated[0],
                st_pos.y + rotated[1],
                st_pos.z + rotated[2],
                self.world.position().orientation,
            );
            self.world.relocate(new_pos);
            out.relocated = true;
            out.new_position = Some(new_pos);
        }

        if let (Some((t0, r0)), Some((t1, r1))) = (
            sampler.prev_rot(new_progress),
            sampler.next_rot(new_progress),
        ) {
            let rot = if r0 != r1 && t1 != t0 {
                let anim_progress =
                    new_progress.wrapping_sub(t0) as f32 / t1.wrapping_sub(t0) as f32;
                slerp_quat_like_cpp(r0, r1, anim_progress)
            } else {
                r1
            };
            self.set_local_rotation_like_cpp(rot);
            out.new_local_rotation = Some(rot);
        }

        self.set_path_progress_for_client(new_progress as f32 / period as f32);
        if let Some(st_ref) = self.static_transport_like_cpp.as_ref() {
            out.passengers = st_ref.passengers.iter().copied().collect();
            out.passengers.sort_unstable();
        }
        out
    }
}
