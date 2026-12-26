// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical `CinematicMgr` location timer & flyby interpolation state
//! (`CinematicMgr.h:24-25`, `CinematicMgr.cpp:102-178`, `Player.cpp:925-930`).

use wow_core::Position;

/// C++ `CINEMATIC_LOOKAHEAD` (`CinematicMgr.h:24`): 2 seconds in milliseconds.
pub const CINEMATIC_LOOKAHEAD_MS_LIKE_CPP: i32 = 2_000;
/// C++ `CINEMATIC_UPDATEDIFF` (`CinematicMgr.h:25`): 500 ms minimum check spacing.
pub const CINEMATIC_UPDATE_DIFF_MS_LIKE_CPP: u32 = 500;
/// C++ `CinematicMgr::UpdateCinematicLocation` (`CinematicMgr.cpp:176`): 10s grace after end.
pub const CINEMATIC_END_GRACE_MS_LIKE_CPP: u32 = 10_000;

/// Single keyframe from C++ `FlyByCamera` (`M2Stores.h`, `CinematicMgr.cpp:113`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CinematicFlyByFrameLikeCpp {
    pub timestamp_ms: u32,
    pub position: Position,
}

/// Canonical `CinematicMgr` timer cursor owned by [`crate::PlayerGameplayState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerCinematicLocationStateLikeCpp {
    pub cinematic_diff_ms: u32,
    pub last_check_elapsed_ms: u32,
    pub cinematic_length_ms: u32,
}

/// Result of one `Player::Update` cinematic-location step (`Player.cpp:925-930`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CinematicLocationStepOutcomeLikeCpp {
    Idle,
    MoveTo(Position),
    ForceEnd,
}

fn normalize_angle_like_cpp(angle: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let n = angle.rem_euclid(tau);
    if n.is_finite() && n < tau { n } else { 0.0 }
}

fn bracket_frames_like_cpp(
    frames: &[CinematicFlyByFrameLikeCpp],
    target_ms: u32,
    strict_gt: bool,
) -> (CinematicFlyByFrameLikeCpp, CinematicFlyByFrameLikeCpp) {
    let (mut last, mut next) = (frames[0], frames[frames.len() - 1]);
    for &f in frames {
        if (strict_gt && f.timestamp_ms > target_ms) || (!strict_gt && f.timestamp_ms >= target_ms)
        {
            next = f;
            break;
        }
        last = f;
    }
    (last, next)
}

impl PlayerCinematicLocationStateLikeCpp {
    /// Zero all cinematic location timer fields (`CinematicMgr::EndCinematic`).
    pub fn reset_like_cpp(&mut self) {
        *self = Self::default();
    }

    /// Initialize location timers when a camera starts (`CinematicMgr::NextCinematicCamera`).
    pub fn begin_with_length_like_cpp(&mut self, length_ms: u32) {
        self.cinematic_diff_ms = 0;
        self.last_check_elapsed_ms = 0;
        self.cinematic_length_ms = length_ms;
    }

    /// Evaluate `CinematicMgr::UpdateCinematicLocation` (`Player.cpp:925-930`, `CinematicMgr.cpp:102-178`).
    pub fn advance_cinematic_location_like_cpp(
        &mut self,
        diff_ms: u32,
        active: bool,
        frames: &[CinematicFlyByFrameLikeCpp],
    ) -> CinematicLocationStepOutcomeLikeCpp {
        use CinematicLocationStepOutcomeLikeCpp as Step;
        if !active {
            self.reset_like_cpp();
            return Step::Idle;
        }

        self.cinematic_diff_ms = self.cinematic_diff_ms.saturating_add(diff_ms);
        self.last_check_elapsed_ms = self.last_check_elapsed_ms.saturating_add(diff_ms);
        if self.last_check_elapsed_ms <= CINEMATIC_UPDATE_DIFF_MS_LIKE_CPP {
            return Step::Idle;
        }
        self.last_check_elapsed_ms = 0;

        let tail_ts = frames.last().map_or(0, |f| f.timestamp_ms);
        let len = self.cinematic_length_ms;
        let length = if len > 0 { len } else { tail_ts };
        let end_deadline = length.saturating_add(CINEMATIC_END_GRACE_MS_LIKE_CPP);
        if frames.is_empty() {
            if length > 0 && self.cinematic_diff_ms > end_deadline {
                self.reset_like_cpp();
                return Step::ForceEnd;
            }
            return Step::Idle;
        }

        let (dir_last, dir_next) = bracket_frames_like_cpp(frames, self.cinematic_diff_ms, true);
        let angle = normalize_angle_like_cpp(
            (dir_next.position.y - dir_last.position.y)
                .atan2(dir_next.position.x - dir_last.position.x)
                - dir_last.position.orientation,
        );
        let diff_i32 = i32::try_from(self.cinematic_diff_ms).unwrap_or(i32::MAX);
        let lookahead = (CINEMATIC_LOOKAHEAD_MS_LIKE_CPP as f32 * angle.cos()) as i32;
        let max_ts = i32::try_from(tail_ts).unwrap_or(i32::MAX);
        let work_diff = diff_i32.saturating_add(lookahead).min(max_ts);
        let work_u32 = if work_diff < 0 { diff_i32 } else { work_diff } as u32;

        let (inter_last, inter_next) = bracket_frames_like_cpp(frames, work_u32, false);
        let clamped = work_u32.min(inter_next.timestamp_ms);
        let inter_pos = if inter_next.timestamp_ms <= inter_last.timestamp_ms {
            inter_next.position
        } else {
            let r = clamped.saturating_sub(inter_last.timestamp_ms) as f32
                / (inter_next.timestamp_ms - inter_last.timestamp_ms) as f32;
            let (a, b) = (inter_last.position, inter_next.position);
            let l = |u: f32, v: f32| u + (v - u) * r;
            let p = Position::xyz(l(a.x, b.x), l(a.y, b.y), l(a.z, b.z));
            if p.x.is_finite() && p.y.is_finite() && p.z.is_finite() {
                p
            } else {
                inter_next.position
            }
        };

        if self.cinematic_diff_ms > end_deadline {
            self.reset_like_cpp();
            return Step::ForceEnd;
        }
        if inter_pos.x.is_finite() && inter_pos.y.is_finite() && inter_pos.z.is_finite() {
            Step::MoveTo(inter_pos)
        } else {
            Step::Idle
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CinematicFlyByFrameLikeCpp as Frame, CinematicLocationStepOutcomeLikeCpp as Step,
        PlayerCinematicLocationStateLikeCpp as State, *,
    };

    fn kf(timestamp_ms: u32, x: f32, z: f32, o: f32) -> Frame {
        Frame {
            timestamp_ms,
            position: Position::new(x, 0.0, z, o),
        }
    }

    fn step(s: &mut State, dt: u32, active: bool, frames: &[Frame]) -> Step {
        s.advance_cinematic_location_like_cpp(dt, active, frames)
    }

    fn move_pos(s: &mut State, dt: u32, frames: &[Frame]) -> Position {
        match step(s, dt, true, frames) {
            Step::MoveTo(pos) => pos,
            other => panic!("expected MoveTo, got {other:?}"),
        }
    }

    #[test]
    fn gates_500ms_and_interpolates_with_forward_lookahead() {
        let frames = [kf(0, 0.0, 10.0, 0.0), kf(10_000, 100.0, 20.0, 0.0)];
        let mut s = State::default();
        assert_eq!(step(&mut s, 500, true, &frames), Step::Idle);
        let pos = move_pos(&mut s, 1, &frames);
        assert!((pos.x - 25.01).abs() < 1e-3 && (pos.z - 12.501).abs() < 1e-3);
        assert_eq!(s.last_check_elapsed_ms, 0);
    }

    #[test]
    fn backward_camera_uses_cos_pi_lookbehind_and_clamps_negative() {
        let pi = std::f32::consts::PI;
        let frames = [kf(0, 0.0, 0.0, pi), kf(10_000, 100.0, 0.0, pi)];
        let mut s = State::default();
        assert!((move_pos(&mut s, 1_000, &frames).x - 10.0).abs() < 1e-3);
        assert!((move_pos(&mut s, 2_000, &frames).x - 10.0).abs() < 1e-3);
        assert_eq!(step(&mut s, 600, false, &frames), Step::Idle);
        assert_eq!(s, State::default());
    }

    #[test]
    fn force_ends_strictly_after_length_plus_10s_grace() {
        let frames = [kf(0, 0.0, 0.0, 0.0), kf(4_000, 40.0, 0.0, 0.0)];
        let mut s = State::default();
        assert!((move_pos(&mut s, 14_000, &frames).x - 40.0).abs() < 1e-3);
        assert_eq!(step(&mut s, 501, true, &frames), Step::ForceEnd);
        assert_eq!(s, State::default());
        s.begin_with_length_like_cpp(2_000);
        assert_eq!(step(&mut s, 12_000, true, &[]), Step::Idle);
        assert_eq!(step(&mut s, 501, true, &[]), Step::ForceEnd);
        assert_eq!(s, State::default());
    }
}
