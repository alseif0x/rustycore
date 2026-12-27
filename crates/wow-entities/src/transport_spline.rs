// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Exact C++ `TransportMgr::GeneratePath`, `InitializeLeg`,
//! `TransportTemplate::ComputePosition`, `GetLegForTime`,
//! `GetNextPauseWaypointTimestamp`, and `CalculateDistanceMoved`
//! (`TransportMgr.cpp:42-175, 350-561`, Wave P2.207).

use std::collections::BTreeSet;
use std::f32::consts::PI;

use wow_core::Position;

use crate::{
    TransportMovementState, TransportPathEvent, TransportPathLeg, TransportPathSegment,
    TransportTemplate,
};

/// C++ `TAXI_PATH_NODE_FLAG_TELEPORT` (`DBCEnums.h`).
pub const TAXI_PATH_NODE_FLAG_TELEPORT_LIKE_CPP: i32 = 0x1;
/// C++ `TAXI_PATH_NODE_FLAG_STOP` (`DBCEnums.h`).
pub const TAXI_PATH_NODE_FLAG_STOP_LIKE_CPP: i32 = 0x2;
/// C++ `leg->Spline->set_steps_per_segment(20)` (`TransportMgr.cpp:374`).
pub const TRANSPORT_SPLINE_STEPS_PER_SEGMENT_LIKE_CPP: usize = 20;

/// One `TaxiPathNode.db2` row normalized for `TransportTemplate::generate_path_like_cpp`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransportPathWaypointLikeCpp {
    pub node_index: u16,
    pub continent_id: u16,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub flags: i32,
    pub delay_secs: u32,
    pub arrival_event_id: u32,
    pub departure_event_id: u32,
}

/// Static spawn/create metadata kept on a canonical `Transport` so `Map::SendInitTransports`
/// and cross-map `CreateObject` can build wire blocks without DB queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TransportMetadataLikeCpp {
    pub phase_use_flags: u8,
    pub phase_id: u16,
    pub phase_group_id: u32,
    pub gameobject_flags: u32,
    pub faction_template: i32,
}

/// Recorded when `Transport::Update` advances from `_currentPathLeg` to a different leg
/// (`Transport.cpp:240-246`, `TeleportTransport`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransportLegTransitionLikeCpp {
    pub old_map_id: u32,
    pub new_map_id: u32,
    pub destination: Position,
}

/// Output of `TransportTemplate::compute_position_like_cpp` (`TransportMgr.cpp:42-93`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComputedTransportPositionLikeCpp {
    pub position: Position,
    pub movement_state: TransportMovementState,
    pub leg_index: usize,
    pub map_id: u32,
}

/// Exact C++ `Movement::Spline<double>` in `ModeCatmullrom` (`SplineRawInitializer`,
/// `TransportMgr.cpp:350-376`), parameterized by arc length with 20 subdivisions per segment.
#[derive(Debug, Clone, PartialEq)]
pub struct TransportCatmullRomSplineLikeCpp {
    points: Vec<[f64; 3]>,
    lengths: Vec<f64>,
    lo: usize,
    hi: usize,
    /// Offset applied when short synthetic routes (`< 4` waypoints) required phantom padding.
    padded_endpoints: bool,
}

impl TransportCatmullRomSplineLikeCpp {
    /// Build a Catmull-Rom spline matching C++ `SplineRawInitializer`:
    /// - For standard WoW DB2 legs (`raw_points.len() >= 4`): exact `lo = 1, hi = n - 2`
    ///   where `points[0]` and `points[n - 1]` are tangent control points.
    /// - For compact legs (`2..=3` points): pad one phantom tangent before start and after end
    ///   so `lo = 1, hi = padded.len() - 2` remains valid without panicking.
    #[must_use]
    pub fn from_points_like_cpp(raw_points: &[[f64; 3]]) -> Option<Self> {
        if raw_points.len() < 2 {
            return None;
        }
        let (points, padded_endpoints) = if raw_points.len() >= 4 {
            (raw_points.to_vec(), false)
        } else {
            let mut padded = Vec::with_capacity(raw_points.len() + 2);
            let p0 = raw_points[0];
            let p1 = raw_points[1];
            padded.push([
                2.0 * p0[0] - p1[0],
                2.0 * p0[1] - p1[1],
                2.0 * p0[2] - p1[2],
            ]);
            padded.extend_from_slice(raw_points);
            let pn = raw_points[raw_points.len() - 1];
            let pm = raw_points[raw_points.len() - 2];
            padded.push([
                2.0 * pn[0] - pm[0],
                2.0 * pn[1] - pm[1],
                2.0 * pn[2] - pm[2],
            ]);
            (padded, true)
        };
        let lo = 1usize;
        let hi = points.len() - 2;
        let mut spline = Self {
            points,
            lengths: vec![0.0; hi + 1],
            lo,
            hi,
            padded_endpoints,
        };
        spline.init_lengths_like_cpp();
        Some(spline)
    }

    fn init_lengths_like_cpp(&mut self) {
        let mut total = 0.0f64;
        for seg in self.lo..self.hi {
            self.lengths[seg] = total;
            let mut prev = self.evaluate_percent_like_cpp(seg, 0.0);
            for step in 1..=TRANSPORT_SPLINE_STEPS_PER_SEGMENT_LIKE_CPP {
                let u = step as f64 / TRANSPORT_SPLINE_STEPS_PER_SEGMENT_LIKE_CPP as f64;
                let curr = self.evaluate_percent_like_cpp(seg, u);
                let dx = curr[0] - prev[0];
                let dy = curr[1] - prev[1];
                let dz = curr[2] - prev[2];
                total += (dx * dx + dy * dy + dz * dz).sqrt();
                prev = curr;
            }
            self.lengths[seg + 1] = total;
        }
    }

    /// Total arc length of the leg (`leg->Spline->length()`).
    #[must_use]
    pub fn total_length_like_cpp(&self) -> f64 {
        self.lengths.get(self.hi).copied().unwrap_or(0.0)
    }

    /// Cumulative arc length up to raw waypoint index (`leg->Spline->length(idx)`).
    #[must_use]
    pub fn length_at_waypoint_like_cpp(&self, raw_idx: usize) -> f64 {
        let idx = if self.padded_endpoints {
            raw_idx + 1
        } else {
            raw_idx
        };
        let clamped = idx.clamp(self.lo, self.hi);
        self.lengths.get(clamped).copied().unwrap_or(0.0)
    }

    /// Whether raw waypoint `raw_idx` is the C++ fake trailing control point (`pathPoints.back()`).
    #[must_use]
    pub const fn is_fake_trailing_control_point_like_cpp(
        &self,
        raw_idx: usize,
        raw_len: usize,
    ) -> bool {
        !self.padded_endpoints && raw_len >= 4 && raw_idx + 1 == raw_len
    }

    /// C++ `Spline::computeIndex(float t, index_type& index, float& u)`:
    /// converts normalized distance `t_fraction in [0, 1]` into `(segment_index, local_u)`.
    #[must_use]
    pub fn compute_index_like_cpp(&self, t_fraction: f64) -> (usize, f64) {
        let total = self.total_length_like_cpp();
        if self.hi <= self.lo || total <= 0.0 {
            return (self.lo, 0.0);
        }
        let target = t_fraction.clamp(0.0, 1.0) * total;
        for seg in self.lo..self.hi {
            let seg_start = self.lengths[seg];
            let seg_end = self.lengths[seg + 1];
            if target <= seg_end || seg + 1 == self.hi {
                let seg_len = seg_end - seg_start;
                let u = if seg_len > 0.0 {
                    ((target - seg_start) / seg_len).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                return (seg, u);
            }
        }
        (self.hi - 1, 1.0)
    }

    /// C++ `SplineBase::EvaluateCatmullRom(index, u, pos)` (`Spline.cpp`).
    #[must_use]
    pub fn evaluate_percent_like_cpp(&self, index: usize, u: f64) -> [f64; 3] {
        let idx = index.clamp(self.lo, self.hi.saturating_sub(1).max(self.lo));
        let p0 = self.points[idx - 1];
        let p1 = self.points[idx];
        let p2 = self.points[idx + 1];
        let p3 = self.points[idx + 2];
        let u2 = u * u;
        let u3 = u2 * u;
        let eval = |a: f64, b: f64, c: f64, d: f64| {
            0.5 * ((2.0 * b)
                + (-a + c) * u
                + (2.0 * a - 5.0 * b + 4.0 * c - d) * u2
                + (-a + 3.0 * b - 3.0 * c + d) * u3)
        };
        [
            eval(p0[0], p1[0], p2[0], p3[0]),
            eval(p0[1], p1[1], p2[1], p3[1]),
            eval(p0[2], p1[2], p2[2], p3[2]),
        ]
    }

    /// C++ `SplineBase::EvaluateDerivativeCatmullRom(index, u, dir)` (`Spline.cpp`).
    #[must_use]
    pub fn evaluate_derivative_like_cpp(&self, index: usize, u: f64) -> [f64; 3] {
        let idx = index.clamp(self.lo, self.hi.saturating_sub(1).max(self.lo));
        let p0 = self.points[idx - 1];
        let p1 = self.points[idx];
        let p2 = self.points[idx + 1];
        let p3 = self.points[idx + 2];
        let u2 = u * u;
        let deriv = |a: f64, b: f64, c: f64, d: f64| {
            0.5 * ((-a + c)
                + 2.0 * (2.0 * a - 5.0 * b + 4.0 * c - d) * u
                + 3.0 * (-a + 3.0 * b - 3.0 * c + d) * u2)
        };
        [
            deriv(p0[0], p1[0], p2[0], p3[0]),
            deriv(p0[1], p1[1], p2[1], p3[1]),
            deriv(p0[2], p1[2], p2[2], p3[2]),
        ]
    }
}

fn leg_time_accel_decel_ms(dist: f64, speed: f64, accel: f64) -> u32 {
    if dist <= 0.0 {
        return 0;
    }
    let accel_dist = 0.5 * speed * speed / accel;
    if accel_dist >= dist * 0.5 {
        ((dist / accel).sqrt() * 2000.0) as u32
    } else {
        ((dist - (accel_dist + accel_dist)) / speed * 1000.0 + speed / accel * 2000.0) as u32
    }
}

fn leg_time_accel_ms(dist: f64, speed: f64, accel: f64) -> u32 {
    if dist <= 0.0 {
        return 0;
    }
    let accel_dist = 0.5 * speed * speed / accel;
    if accel_dist >= dist {
        (((dist + dist) / accel).sqrt() * 1000.0) as u32
    } else {
        (((dist - accel_dist) / speed + speed / accel) * 1000.0) as u32
    }
}

fn initialize_leg_like_cpp(
    map_id: u32,
    path_points: &[TransportPathWaypointLikeCpp],
    pauses: &[usize],
    events: &[usize],
    speed: f64,
    accel: f64,
    total_time: &mut u32,
    out_events: &mut Vec<TransportPathEvent>,
) -> Option<(TransportPathLeg, TransportCatmullRomSplineLikeCpp)> {
    let raw_pts: Vec<[f64; 3]> = path_points
        .iter()
        .map(|n| [f64::from(n.x), f64::from(n.y), f64::from(n.z)])
        .collect();
    let spline = TransportCatmullRomSplineLikeCpp::from_points_like_cpp(&raw_pts)?;
    let mut segments = vec![TransportPathSegment::default(); pauses.len() + 1];
    let mut leg_duration = 0u32;
    let mut pause_itr = 0usize;
    let mut event_itr = 0usize;
    let mut spline_len_to_prev = 0.0f64;
    let mut delay_sum = 0u32;

    while pause_itr < pauses.len() {
        let pause_idx = pauses[pause_itr];
        if spline.is_fake_trailing_control_point_like_cpp(pause_idx, path_points.len()) {
            break;
        }
        while event_itr < events.len() {
            let ev_idx = events[event_itr];
            if ev_idx > pause_idx {
                break;
            }
            let length = (spline.length_at_waypoint_like_cpp(ev_idx) - spline_len_to_prev).max(0.0);
            let spline_time = if pause_itr > 0 {
                leg_time_accel_decel_ms(length, speed, accel)
            } else {
                leg_time_accel_ms(length, speed, accel)
            };
            let ev_node = path_points[ev_idx];
            if ev_node.arrival_event_id != 0 {
                out_events.push(TransportPathEvent {
                    timestamp_ms: (*total_time)
                        .saturating_add(spline_time)
                        .saturating_add(leg_duration)
                        .saturating_add(delay_sum),
                    event_id: ev_node.arrival_event_id,
                });
            }
            if ev_node.departure_event_id != 0 {
                let extra_delay = if ev_idx == pause_idx {
                    ev_node.delay_secs.saturating_mul(1_000)
                } else {
                    0
                };
                out_events.push(TransportPathEvent {
                    timestamp_ms: (*total_time)
                        .saturating_add(spline_time)
                        .saturating_add(leg_duration)
                        .saturating_add(delay_sum)
                        .saturating_add(extra_delay),
                    event_id: ev_node.departure_event_id,
                });
            }
            event_itr += 1;
        }

        let spline_len_to_curr = spline.length_at_waypoint_like_cpp(pause_idx);
        let length = (spline_len_to_curr - spline_len_to_prev).max(0.0);
        let movement_time = if pause_itr > 0 {
            leg_time_accel_decel_ms(length, speed, accel)
        } else {
            leg_time_accel_ms(length, speed, accel)
        };
        leg_duration = leg_duration.saturating_add(movement_time);
        let delay_ms = path_points[pause_idx].delay_secs.saturating_mul(1_000);
        segments[pause_itr] = TransportPathSegment {
            segment_end_arrival_timestamp_ms: leg_duration.saturating_add(delay_sum),
            delay_ms,
            distance_from_leg_start_at_end: spline_len_to_curr,
        };
        delay_sum = delay_sum.saturating_add(delay_ms);
        spline_len_to_prev = spline_len_to_curr;
        pause_itr += 1;
    }

    while event_itr < events.len() {
        let ev_idx = events[event_itr];
        if spline.is_fake_trailing_control_point_like_cpp(ev_idx, path_points.len()) {
            break;
        }
        let length = (spline.length_at_waypoint_like_cpp(ev_idx) - spline_len_to_prev).max(0.0);
        let spline_time = if pause_itr > 0 {
            leg_time_accel_ms(length, speed, accel)
        } else {
            (length / speed * 1000.0) as u32
        };
        let ev_node = path_points[ev_idx];
        if ev_node.arrival_event_id != 0 {
            out_events.push(TransportPathEvent {
                timestamp_ms: (*total_time)
                    .saturating_add(spline_time)
                    .saturating_add(leg_duration)
                    .saturating_add(delay_sum),
                event_id: ev_node.arrival_event_id,
            });
        }
        if ev_node.departure_event_id != 0 {
            out_events.push(TransportPathEvent {
                timestamp_ms: (*total_time)
                    .saturating_add(spline_time)
                    .saturating_add(leg_duration)
                    .saturating_add(delay_sum),
                event_id: ev_node.departure_event_id,
            });
        }
        event_itr += 1;
    }

    let trailing_len = (spline.total_length_like_cpp() - spline_len_to_prev).max(0.0);
    let trailing_time = if pause_itr > 0 {
        leg_time_accel_ms(trailing_len, speed, accel)
    } else {
        (trailing_len / speed * 1000.0) as u32
    };
    let start_timestamp_ms = *total_time;
    let total_leg_duration = leg_duration
        .saturating_add(trailing_time)
        .saturating_add(delay_sum);
    segments[pause_itr] = TransportPathSegment {
        segment_end_arrival_timestamp_ms: total_leg_duration,
        delay_ms: 0,
        distance_from_leg_start_at_end: spline.total_length_like_cpp(),
    };
    *total_time = total_time.saturating_add(total_leg_duration);
    segments.truncate(pause_itr + 1);
    for seg in &mut segments {
        seg.segment_end_arrival_timestamp_ms = seg
            .segment_end_arrival_timestamp_ms
            .saturating_add(start_timestamp_ms);
    }

    Some((
        TransportPathLeg {
            map_id,
            start_timestamp_ms,
            duration_ms: total_leg_duration,
            segments,
        },
        spline,
    ))
}

impl TransportTemplate {
    /// Whether this template carries generated Catmull-Rom splines (`GeneratePath`).
    #[must_use]
    pub fn has_splines_like_cpp(&self) -> bool {
        !self.leg_splines.is_empty() && self.leg_splines.len() == self.path_legs.len()
    }

    /// C++ `TransportMgr::GeneratePath` (`TransportMgr.cpp:512-561`):
    /// builds a full multi-leg Catmull-Rom `TransportTemplate` from `TaxiPathNode.db2` rows.
    #[must_use]
    pub fn generate_path_like_cpp(
        waypoints: &[TransportPathWaypointLikeCpp],
        move_speed: u32,
        accel_rate: u32,
    ) -> Option<Self> {
        if waypoints.len() < 2 {
            return None;
        }
        let mut sorted = waypoints.to_vec();
        sorted.sort_by_key(|n| n.node_index);

        let speed = f64::from(move_speed.max(1));
        let accel = f64::from(accel_rate.max(1));
        let accel_time = speed / accel;
        let accel_dist = 0.5 * speed * speed / accel;

        let mut path_legs = Vec::new();
        let mut leg_splines = Vec::new();
        let mut events = Vec::new();
        let mut map_ids = BTreeSet::new();

        let mut cur_map_id = u32::from(sorted[0].continent_id);
        let mut path_points: Vec<TransportPathWaypointLikeCpp> = Vec::new();
        let mut pauses: Vec<usize> = Vec::new();
        let mut leg_events: Vec<usize> = Vec::new();
        let mut prev_was_teleport = false;
        let mut total_time = 0u32;

        for node in sorted {
            let node_map = u32::from(node.continent_id);
            if !path_points.is_empty() && (node_map != cur_map_id || prev_was_teleport) {
                if let Some((leg, spline)) = initialize_leg_like_cpp(
                    cur_map_id,
                    &path_points,
                    &pauses,
                    &leg_events,
                    speed,
                    accel,
                    &mut total_time,
                    &mut events,
                ) {
                    path_legs.push(leg);
                    leg_splines.push(spline);
                }
                cur_map_id = node_map;
                path_points.clear();
                pauses.clear();
                leg_events.clear();
            }
            prev_was_teleport = (node.flags & TAXI_PATH_NODE_FLAG_TELEPORT_LIKE_CPP) != 0;
            let idx = path_points.len();
            path_points.push(node);
            if (node.flags & TAXI_PATH_NODE_FLAG_STOP_LIKE_CPP) != 0 {
                pauses.push(idx);
            }
            if node.arrival_event_id != 0 || node.departure_event_id != 0 {
                leg_events.push(idx);
            }
            map_ids.insert(node_map);
        }

        if !path_points.is_empty()
            && let Some((leg, spline)) = initialize_leg_like_cpp(
                cur_map_id,
                &path_points,
                &pauses,
                &leg_events,
                speed,
                accel,
                &mut total_time,
                &mut events,
            )
        {
            path_legs.push(leg);
            leg_splines.push(spline);
        }

        if total_time == 0 || path_legs.is_empty() {
            return None;
        }
        events.sort_by_key(|ev| ev.timestamp_ms);

        Some(Self {
            total_path_time_ms: total_time,
            speed,
            acceleration_rate: accel,
            acceleration_time: accel_time,
            acceleration_distance: accel_dist,
            path_legs,
            leg_splines,
            events,
            map_ids,
        })
    }

    /// C++ `TransportTemplate::GetLegForTime(uint32 time)` (`TransportMgr.cpp:95-107`).
    #[must_use]
    pub fn get_leg_for_time_like_cpp(&self, time_ms: u32) -> Option<(usize, &TransportPathLeg)> {
        for (idx, leg) in self.path_legs.iter().enumerate() {
            if leg.start_timestamp_ms.saturating_add(leg.duration_ms) > time_ms {
                return Some((idx, leg));
            }
        }
        None
    }

    /// C++ `TransportTemplate::GetNextPauseWaypointTimestamp` (`TransportMgr.cpp:109-121`).
    #[must_use]
    pub fn get_next_pause_waypoint_timestamp_like_cpp(&self, time_ms: u32) -> u32 {
        let Some((_, leg)) = self.get_leg_for_time_like_cpp(time_ms) else {
            return time_ms;
        };
        if leg.segments.is_empty() {
            return time_ms;
        }
        let last_idx = leg.segments.len() - 1;
        for seg in &leg.segments[..last_idx] {
            let depart = seg
                .segment_end_arrival_timestamp_ms
                .saturating_add(seg.delay_ms);
            if time_ms < depart {
                return depart;
            }
        }
        let last = leg.segments[last_idx];
        last.segment_end_arrival_timestamp_ms
            .saturating_add(last.delay_ms)
    }

    /// C++ `TransportTemplate::CalculateDistanceMoved` (`TransportMgr.cpp:123-175`).
    #[must_use]
    pub fn calculate_distance_moved_like_cpp(
        &self,
        time_passed_in_segment: f64,
        segment_duration: f64,
        is_first_segment: bool,
        is_last_segment: bool,
    ) -> f64 {
        if is_first_segment {
            if !is_last_segment {
                let accel_time = self.acceleration_time.min(segment_duration);
                let seg_time_full = segment_duration - accel_time;
                if time_passed_in_segment <= seg_time_full {
                    return time_passed_in_segment * self.speed;
                }
                let seg_accel_time = time_passed_in_segment - seg_time_full;
                let seg_accel_dist = self.acceleration_rate * accel_time;
                let seg_dist_full = seg_time_full * self.speed;
                return (2.0 * seg_accel_dist - seg_accel_time * self.acceleration_rate)
                    * 0.5
                    * seg_accel_time
                    + seg_dist_full;
            }
            return time_passed_in_segment * self.speed;
        }

        if is_last_segment {
            if time_passed_in_segment <= self.acceleration_time.min(segment_duration) {
                return self.acceleration_rate
                    * time_passed_in_segment
                    * 0.5
                    * time_passed_in_segment;
            }
            return (time_passed_in_segment - self.acceleration_time) * self.speed
                + self.acceleration_distance;
        }

        let accel_time = (segment_duration * 0.5).min(self.acceleration_time);
        if time_passed_in_segment <= segment_duration - accel_time {
            if time_passed_in_segment <= accel_time {
                self.acceleration_rate * time_passed_in_segment * 0.5 * time_passed_in_segment
            } else {
                (time_passed_in_segment - self.acceleration_time) * self.speed
                    + self.acceleration_distance
            }
        } else {
            let seg_time_accel = time_passed_in_segment - (segment_duration - accel_time);
            (segment_duration - 2.0 * accel_time) * self.speed
                + self.acceleration_rate * accel_time * 0.5 * accel_time
                + (2.0 * self.acceleration_rate * accel_time
                    - seg_time_accel * self.acceleration_rate)
                    * 0.5
                    * seg_time_accel
        }
    }

    /// C++ `TransportTemplate::ComputePosition` (`TransportMgr.cpp:42-93`).
    #[must_use]
    pub fn compute_position_like_cpp(
        &self,
        raw_time_ms: u32,
    ) -> Option<ComputedTransportPositionLikeCpp> {
        if self.total_path_time_ms == 0 || !self.has_splines_like_cpp() {
            return None;
        }
        let time = raw_time_ms % self.total_path_time_ms;
        let (leg_index, leg) = self.get_leg_for_time_like_cpp(time)?;
        let spline = self.leg_splines.get(leg_index)?;
        if leg.segments.is_empty() {
            return None;
        }

        let mut prev_seg_time = leg.start_timestamp_ms;
        let mut seg_idx = 0usize;
        let mut distance_moved = 0.0f64;
        let mut is_on_pause = false;
        let last_idx = leg.segments.len() - 1;
        while seg_idx < last_idx {
            let seg = leg.segments[seg_idx];
            if time < seg.segment_end_arrival_timestamp_ms {
                break;
            }
            distance_moved = seg.distance_from_leg_start_at_end;
            let depart = seg
                .segment_end_arrival_timestamp_ms
                .saturating_add(seg.delay_ms);
            if time < depart {
                is_on_pause = true;
                break;
            }
            prev_seg_time = depart;
            seg_idx += 1;
        }

        if !is_on_pause {
            let seg = leg.segments[seg_idx];
            let seg_dur = seg
                .segment_end_arrival_timestamp_ms
                .saturating_sub(prev_seg_time);
            distance_moved += self.calculate_distance_moved_like_cpp(
                f64::from(time.saturating_sub(prev_seg_time)) * 0.001,
                f64::from(seg_dur) * 0.001,
                seg_idx == 0,
                seg_idx == last_idx,
            );
        }

        let total_len = spline.total_length_like_cpp();
        let t_frac = if total_len > 0.0 {
            (distance_moved / total_len).min(1.0)
        } else {
            0.0
        };
        let (spline_idx, spline_u) = spline.compute_index_like_cpp(t_frac);
        let pos = spline.evaluate_percent_like_cpp(spline_idx, spline_u);
        let dir = spline.evaluate_derivative_like_cpp(spline_idx, spline_u);
        let orientation = (dir[1] as f32).atan2(dir[0] as f32) + PI;
        let movement_state = if is_on_pause {
            TransportMovementState::WaitingOnPauseWaypoint
        } else {
            TransportMovementState::Moving
        };

        Some(ComputedTransportPositionLikeCpp {
            position: Position::new(pos[0] as f32, pos[1] as f32, pos[2] as f32, orientation),
            movement_state,
            leg_index,
            map_id: leg.map_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wp(
        idx: u16,
        map: u16,
        x: f32,
        y: f32,
        z: f32,
        flags: i32,
        delay: u32,
        arr: u32,
        dep: u32,
    ) -> TransportPathWaypointLikeCpp {
        TransportPathWaypointLikeCpp {
            node_index: idx,
            continent_id: map,
            x,
            y,
            z,
            flags,
            delay_secs: delay,
            arrival_event_id: arr,
            departure_event_id: dep,
        }
    }

    #[test]
    fn generate_path_builds_multi_map_legs_stops_and_events_like_cpp() {
        // Two continents (Map 0 -> Map 571): 4 points per leg (with fake start/end tangents),
        // one stop waypoint with 15s dwell and arrival/departure events.
        let waypoints = vec![
            wp(0, 0, -50.0, 0.0, 0.0, 0, 0, 0, 0),
            wp(1, 0, 0.0, 0.0, 0.0, 0, 0, 0, 0),
            wp(
                2,
                0,
                100.0,
                0.0,
                0.0,
                TAXI_PATH_NODE_FLAG_STOP_LIKE_CPP,
                15,
                1001,
                1002,
            ),
            wp(3, 0, 200.0, 0.0, 0.0, 0, 0, 0, 0),
            wp(4, 0, 250.0, 0.0, 0.0, 0, 0, 0, 0),
            // Continent switch to Map 571:
            wp(5, 571, -50.0, 100.0, 5.0, 0, 0, 0, 0),
            wp(6, 571, 0.0, 100.0, 5.0, 0, 0, 0, 0),
            wp(7, 571, 150.0, 100.0, 5.0, 0, 0, 2001, 0),
            wp(8, 571, 200.0, 100.0, 5.0, 0, 0, 0, 0),
        ];

        let tpl = TransportTemplate::generate_path_like_cpp(&waypoints, 20, 2)
            .expect("valid multi-map template");
        assert_eq!(tpl.path_legs.len(), 2);
        assert_eq!(tpl.path_legs[0].map_id, 0);
        assert_eq!(tpl.path_legs[1].map_id, 571);
        assert_eq!(tpl.map_ids.len(), 2);
        assert!(tpl.map_ids.contains(&0) && tpl.map_ids.contains(&571));
        assert_eq!(tpl.events.len(), 3);
        assert_eq!(tpl.events[0].event_id, 1001);
        assert_eq!(tpl.events[1].event_id, 1002);
        assert_eq!(
            tpl.events[1].timestamp_ms - tpl.events[0].timestamp_ms,
            15_000
        );
        assert_eq!(tpl.events[2].event_id, 2001);

        // Start of leg 0 at x ~ 0, Moving.
        let p_start = tpl.compute_position_like_cpp(0).unwrap();
        assert_eq!(p_start.map_id, 0);
        assert_eq!(p_start.leg_index, 0);
        assert_eq!(p_start.movement_state, TransportMovementState::Moving);
        assert!(p_start.position.x.abs() < 0.5);

        // During stop dwell at waypoint 2 (x ~ 100), WaitingOnPauseWaypoint.
        let seg0 = tpl.path_legs[0].segments[0];
        let p_pause = tpl
            .compute_position_like_cpp(seg0.segment_end_arrival_timestamp_ms + 5_000)
            .unwrap();
        assert_eq!(
            p_pause.movement_state,
            TransportMovementState::WaitingOnPauseWaypoint
        );
        assert!((p_pause.position.x - 100.0).abs() < 0.5);

        // After leg 0 ends -> leg 1 on Map 571 at y ~ 100, z ~ 5.
        let p_leg1 = tpl
            .compute_position_like_cpp(tpl.path_legs[1].start_timestamp_ms + 500)
            .unwrap();
        assert_eq!(p_leg1.map_id, 571);
        assert_eq!(p_leg1.leg_index, 1);
        assert!((p_leg1.position.y - 100.0).abs() < 0.5);
        assert!((p_leg1.position.z - 5.0).abs() < 0.5);
    }

    #[test]
    fn calculate_distance_moved_matches_cpp_kinematics_for_all_segment_positions() {
        let tpl = TransportTemplate {
            speed: 20.0,
            acceleration_rate: 2.0,
            acceleration_time: 10.0,
            acceleration_distance: 100.0,
            ..TransportTemplate::default()
        };
        // Single segment (first && last): constant speed.
        assert!(
            (tpl.calculate_distance_moved_like_cpp(5.0, 20.0, true, true) - 100.0).abs() < 1e-6
        );
        // First segment (decel at end): 10s full speed (200) + 10s decel (100) = 300 total.
        assert!(
            (tpl.calculate_distance_moved_like_cpp(20.0, 20.0, true, false) - 300.0).abs() < 1e-6
        );
        // Last segment (accel at start): 10s accel (100) + 5s full speed (100) = 200.
        assert!(
            (tpl.calculate_distance_moved_like_cpp(15.0, 20.0, false, true) - 200.0).abs() < 1e-6
        );
        // Middle segment (accel + cruise + decel): 30s = 10s accel (100) + 10s cruise (200) + 10s decel (100) = 400.
        assert!(
            (tpl.calculate_distance_moved_like_cpp(30.0, 30.0, false, false) - 400.0).abs() < 1e-6
        );
    }
}
