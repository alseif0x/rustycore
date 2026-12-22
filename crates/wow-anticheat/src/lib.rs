// Copyright (c) 2026 alseif0x
// RustyCore - WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 - https://www.gnu.org/licenses/gpl-3.0.html

//! C++-anchored movement anticheat helpers.
//!
//! This crate starts with `Player::ValidateMovementInfo` from the legacy C++
//! tree. The function mutates the incoming movement flags in place like C++:
//! it strips impossible flags and never rejects the packet.

use wow_constants::movement::MovementFlag;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerState {
    pub mover_fixed_position_vehicle: bool,
    pub has_hover_aura: bool,
    pub has_water_walk_aura: bool,
    pub has_ghost_aura: bool,
    pub has_feather_fall_aura: bool,
    pub has_fly_aura: bool,
    pub has_mounted_flight_speed_aura: bool,
    pub is_player_security: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            mover_fixed_position_vehicle: false,
            has_hover_aura: false,
            has_water_walk_aura: false,
            has_ghost_aura: false,
            has_feather_fall_aura: false,
            has_fly_aura: false,
            has_mounted_flight_speed_aura: false,
            is_player_security: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovementSanitizerRule {
    RootWithoutFixedVehicle,
    RootWithMovingFlags,
    HoverWithoutAura,
    AscendingAndDescending,
    LeftAndRight,
    StrafeLeftAndRight,
    PitchUpAndDown,
    ForwardAndBackward,
    WaterWalkWithoutAuraOrGhost,
    FallingSlowWithoutAura,
    FlyWithoutAuraOrSecurity,
    FallingWithGravityDisabledOrCanFly,
    SplineElevationWithZeroStep,
    SplineElevationAddedForNonZeroStep,
}

impl MovementSanitizerRule {
    #[must_use]
    pub fn trace_rule_name_like_cpp(self) -> &'static str {
        match self {
            Self::RootWithoutFixedVehicle => "Player.ValidateMovementInfo.RootWithoutFixedVehicle",
            Self::RootWithMovingFlags => "Player.ValidateMovementInfo.RootWithMovingFlags",
            Self::HoverWithoutAura => "Player.ValidateMovementInfo.HoverWithoutAura",
            Self::AscendingAndDescending => "Player.ValidateMovementInfo.AscendingAndDescending",
            Self::LeftAndRight => "Player.ValidateMovementInfo.LeftAndRight",
            Self::StrafeLeftAndRight => "Player.ValidateMovementInfo.StrafeLeftAndRight",
            Self::PitchUpAndDown => "Player.ValidateMovementInfo.PitchUpAndDown",
            Self::ForwardAndBackward => "Player.ValidateMovementInfo.ForwardAndBackward",
            Self::WaterWalkWithoutAuraOrGhost => {
                "Player.ValidateMovementInfo.WaterWalkWithoutAuraOrGhost"
            }
            Self::FallingSlowWithoutAura => "Player.ValidateMovementInfo.FallingSlowWithoutAura",
            Self::FlyWithoutAuraOrSecurity => {
                "Player.ValidateMovementInfo.FlyWithoutAuraOrSecurity"
            }
            Self::FallingWithGravityDisabledOrCanFly => {
                "Player.ValidateMovementInfo.FallingWithGravityDisabledOrCanFly"
            }
            Self::SplineElevationWithZeroStep => {
                "Player.ValidateMovementInfo.SplineElevationWithZeroStep"
            }
            Self::SplineElevationAddedForNonZeroStep => {
                "Player.ValidateMovementInfo.SplineElevationAddedForNonZeroStep"
            }
        }
    }

    #[must_use]
    pub fn removes_flags_like_cpp(self) -> bool {
        !matches!(self, Self::SplineElevationAddedForNonZeroStep)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationResult {
    pub removed_flags: MovementFlag,
    pub added_flags: MovementFlag,
    pub stripped_rules: Vec<MovementSanitizerRule>,
}

impl ValidationResult {
    #[must_use]
    pub fn clean(&self) -> bool {
        self.removed_flags.is_empty() && self.added_flags.is_empty()
    }
}

pub fn validate_movement_flags(
    flags: &mut MovementFlag,
    step_up_start_elevation: f32,
    player_state: &PlayerState,
) -> ValidationResult {
    let mut result = ValidationResult {
        removed_flags: MovementFlag::empty(),
        added_flags: MovementFlag::empty(),
        stripped_rules: Vec::new(),
    };

    remove_if(
        flags,
        &mut result,
        flags.contains(MovementFlag::ROOT) && !player_state.mover_fixed_position_vehicle,
        MovementFlag::ROOT,
        MovementSanitizerRule::RootWithoutFixedVehicle,
    );

    remove_if(
        flags,
        &mut result,
        flags.contains(MovementFlag::ROOT) && flags.intersects(MovementFlag::MASK_MOVING),
        MovementFlag::MASK_MOVING,
        MovementSanitizerRule::RootWithMovingFlags,
    );

    remove_if(
        flags,
        &mut result,
        flags.contains(MovementFlag::HOVER) && !player_state.has_hover_aura,
        MovementFlag::HOVER,
        MovementSanitizerRule::HoverWithoutAura,
    );

    remove_if(
        flags,
        &mut result,
        flags.contains(MovementFlag::ASCENDING | MovementFlag::DESCENDING),
        MovementFlag::ASCENDING | MovementFlag::DESCENDING,
        MovementSanitizerRule::AscendingAndDescending,
    );

    remove_if(
        flags,
        &mut result,
        flags.contains(MovementFlag::LEFT | MovementFlag::RIGHT),
        MovementFlag::LEFT | MovementFlag::RIGHT,
        MovementSanitizerRule::LeftAndRight,
    );

    remove_if(
        flags,
        &mut result,
        flags.contains(MovementFlag::STRAFE_LEFT | MovementFlag::STRAFE_RIGHT),
        MovementFlag::STRAFE_LEFT | MovementFlag::STRAFE_RIGHT,
        MovementSanitizerRule::StrafeLeftAndRight,
    );

    remove_if(
        flags,
        &mut result,
        flags.contains(MovementFlag::PITCH_UP | MovementFlag::PITCH_DOWN),
        MovementFlag::PITCH_UP | MovementFlag::PITCH_DOWN,
        MovementSanitizerRule::PitchUpAndDown,
    );

    remove_if(
        flags,
        &mut result,
        flags.contains(MovementFlag::FORWARD | MovementFlag::BACKWARD),
        MovementFlag::FORWARD | MovementFlag::BACKWARD,
        MovementSanitizerRule::ForwardAndBackward,
    );

    remove_if(
        flags,
        &mut result,
        flags.contains(MovementFlag::WATER_WALK)
            && !player_state.has_water_walk_aura
            && !player_state.has_ghost_aura,
        MovementFlag::WATER_WALK,
        MovementSanitizerRule::WaterWalkWithoutAuraOrGhost,
    );

    remove_if(
        flags,
        &mut result,
        flags.contains(MovementFlag::FALLING_SLOW) && !player_state.has_feather_fall_aura,
        MovementFlag::FALLING_SLOW,
        MovementSanitizerRule::FallingSlowWithoutAura,
    );

    remove_if(
        flags,
        &mut result,
        flags.intersects(MovementFlag::FLYING | MovementFlag::CAN_FLY)
            && player_state.is_player_security
            && !player_state.has_fly_aura
            && !player_state.has_mounted_flight_speed_aura,
        MovementFlag::FLYING | MovementFlag::CAN_FLY,
        MovementSanitizerRule::FlyWithoutAuraOrSecurity,
    );

    remove_if(
        flags,
        &mut result,
        flags.intersects(MovementFlag::DISABLE_GRAVITY | MovementFlag::CAN_FLY)
            && flags.contains(MovementFlag::FALLING),
        MovementFlag::FALLING,
        MovementSanitizerRule::FallingWithGravityDisabledOrCanFly,
    );

    let has_step_up_elevation = step_up_start_elevation.abs() > f32::EPSILON;
    remove_if(
        flags,
        &mut result,
        flags.contains(MovementFlag::SPLINE_ELEVATION) && !has_step_up_elevation,
        MovementFlag::SPLINE_ELEVATION,
        MovementSanitizerRule::SplineElevationWithZeroStep,
    );

    if has_step_up_elevation && !flags.contains(MovementFlag::SPLINE_ELEVATION) {
        flags.insert(MovementFlag::SPLINE_ELEVATION);
        result.added_flags |= MovementFlag::SPLINE_ELEVATION;
        result
            .stripped_rules
            .push(MovementSanitizerRule::SplineElevationAddedForNonZeroStep);
    }

    result
}

fn remove_if(
    target_flags: &mut MovementFlag,
    result: &mut ValidationResult,
    condition: bool,
    flags: MovementFlag,
    rule: MovementSanitizerRule,
) {
    if condition {
        target_flags.remove(flags);
        result.removed_flags |= flags;
        result.stripped_rules.push(rule);
    }
}

/// C++ `WorldSession::HandleWardenData` (`Warden.cpp:268-274`) boundary state.
///
/// Tracks whether a Warden session is active (`_warden != nullptr` in C++) and
/// counts framed inbound payloads handled or silently dropped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WardenBoundaryStateLikeCpp {
    pub active: bool,
    pub packets_received: u64,
    pub bytes_received: u64,
    pub dropped_inactive: u64,
    pub dropped_empty: u64,
}

/// Outcome of `handle_warden_data_like_cpp` (`Warden.cpp:268-274`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WardenDataDispatchOutcomeLikeCpp {
    IgnoredInactive,
    IgnoredEmptyPayload,
    Dispatched { payload_len: usize },
}

/// Evaluate one decoded `CMSG_WARDEN3_DATA` payload against C++
/// `WorldSession::HandleWardenData` (`Warden.cpp:268-274`): silently ignores
/// packets when Warden is inactive or `Data.empty()`, otherwise dispatches the
/// payload without disconnecting the session.
pub fn handle_warden_data_like_cpp(
    state: &mut WardenBoundaryStateLikeCpp,
    payload: &[u8],
) -> WardenDataDispatchOutcomeLikeCpp {
    if !state.active {
        state.dropped_inactive = state.dropped_inactive.saturating_add(1);
        return WardenDataDispatchOutcomeLikeCpp::IgnoredInactive;
    }
    if payload.is_empty() {
        state.dropped_empty = state.dropped_empty.saturating_add(1);
        return WardenDataDispatchOutcomeLikeCpp::IgnoredEmptyPayload;
    }
    state.packets_received = state.packets_received.saturating_add(1);
    state.bytes_received = state.bytes_received.saturating_add(payload.len() as u64);
    WardenDataDispatchOutcomeLikeCpp::Dispatched {
        payload_len: payload.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_order_matches_cpp_for_non_fixed_vehicle() {
        let mut flags = MovementFlag::ROOT | MovementFlag::FORWARD;

        let result = validate_movement_flags(&mut flags, 0.0, &PlayerState::default());

        assert_eq!(flags, MovementFlag::FORWARD);
        assert!(result.removed_flags.contains(MovementFlag::ROOT));
        assert!(!result.removed_flags.contains(MovementFlag::FORWARD));
        assert_eq!(
            result.stripped_rules,
            vec![MovementSanitizerRule::RootWithoutFixedVehicle]
        );
    }

    #[test]
    fn root_on_fixed_vehicle_strips_moving_flags_like_cpp() {
        let mut flags = MovementFlag::ROOT | MovementFlag::FORWARD;
        let state = PlayerState {
            mover_fixed_position_vehicle: true,
            ..PlayerState::default()
        };

        let result = validate_movement_flags(&mut flags, 0.0, &state);

        assert_eq!(flags, MovementFlag::ROOT);
        assert!(result.removed_flags.contains(MovementFlag::FORWARD));
        assert!(!result.removed_flags.contains(MovementFlag::ROOT));
        assert_eq!(
            result.stripped_rules,
            vec![MovementSanitizerRule::RootWithMovingFlags]
        );
    }

    #[test]
    fn aura_gated_flags_match_cpp() {
        for (flag, rule) in [
            (MovementFlag::HOVER, MovementSanitizerRule::HoverWithoutAura),
            (
                MovementFlag::WATER_WALK,
                MovementSanitizerRule::WaterWalkWithoutAuraOrGhost,
            ),
            (
                MovementFlag::FALLING_SLOW,
                MovementSanitizerRule::FallingSlowWithoutAura,
            ),
        ] {
            let mut flags = flag;
            let result = validate_movement_flags(&mut flags, 0.0, &PlayerState::default());

            assert!(flags.is_empty(), "{flag:?}");
            assert_eq!(result.stripped_rules, vec![rule], "{flag:?}");
        }
    }

    #[test]
    fn aura_exceptions_keep_flags_like_cpp() {
        let state = PlayerState {
            has_hover_aura: true,
            has_water_walk_aura: true,
            has_feather_fall_aura: true,
            has_fly_aura: true,
            ..PlayerState::default()
        };
        let mut flags = MovementFlag::HOVER
            | MovementFlag::WATER_WALK
            | MovementFlag::FALLING_SLOW
            | MovementFlag::FLYING
            | MovementFlag::CAN_FLY;

        let result = validate_movement_flags(&mut flags, 0.0, &state);

        assert!(result.clean());
        assert!(
            flags.contains(
                MovementFlag::HOVER | MovementFlag::WATER_WALK | MovementFlag::FALLING_SLOW
            )
        );
        assert!(flags.contains(MovementFlag::FLYING | MovementFlag::CAN_FLY));
    }

    #[test]
    fn ghost_keeps_water_walk_like_cpp() {
        let state = PlayerState {
            has_ghost_aura: true,
            ..PlayerState::default()
        };
        let mut flags = MovementFlag::WATER_WALK;

        let result = validate_movement_flags(&mut flags, 0.0, &state);

        assert!(result.clean());
        assert_eq!(flags, MovementFlag::WATER_WALK);
    }

    #[test]
    fn gm_and_mounted_flight_speed_keep_flying_like_cpp() {
        let mut gm_flags = MovementFlag::FLYING | MovementFlag::CAN_FLY;
        let gm_state = PlayerState {
            is_player_security: false,
            ..PlayerState::default()
        };
        assert!(validate_movement_flags(&mut gm_flags, 0.0, &gm_state).clean());
        assert!(gm_flags.contains(MovementFlag::FLYING | MovementFlag::CAN_FLY));

        let mut mounted_flight_flags = MovementFlag::FLYING | MovementFlag::CAN_FLY;
        let mounted_flight_state = PlayerState {
            has_mounted_flight_speed_aura: true,
            ..PlayerState::default()
        };
        assert!(
            validate_movement_flags(&mut mounted_flight_flags, 0.0, &mounted_flight_state).clean()
        );
        assert!(mounted_flight_flags.contains(MovementFlag::FLYING | MovementFlag::CAN_FLY));
    }

    #[test]
    fn incompatible_pairs_strip_independently_like_cpp() {
        for (left, right, rule) in [
            (
                MovementFlag::ASCENDING,
                MovementFlag::DESCENDING,
                MovementSanitizerRule::AscendingAndDescending,
            ),
            (
                MovementFlag::LEFT,
                MovementFlag::RIGHT,
                MovementSanitizerRule::LeftAndRight,
            ),
            (
                MovementFlag::STRAFE_LEFT,
                MovementFlag::STRAFE_RIGHT,
                MovementSanitizerRule::StrafeLeftAndRight,
            ),
            (
                MovementFlag::PITCH_UP,
                MovementFlag::PITCH_DOWN,
                MovementSanitizerRule::PitchUpAndDown,
            ),
            (
                MovementFlag::FORWARD,
                MovementFlag::BACKWARD,
                MovementSanitizerRule::ForwardAndBackward,
            ),
        ] {
            let mut flags = left | right;

            let result = validate_movement_flags(&mut flags, 0.0, &PlayerState::default());

            assert!(flags.is_empty(), "{left:?} | {right:?}");
            assert!(
                result.removed_flags.contains(left | right),
                "{left:?} | {right:?}"
            );
            assert_eq!(result.stripped_rules, vec![rule], "{left:?} | {right:?}");
        }
    }

    #[test]
    fn flying_and_falling_rules_match_cpp() {
        let mut flying = MovementFlag::FLYING | MovementFlag::CAN_FLY;
        let flying_result = validate_movement_flags(&mut flying, 0.0, &PlayerState::default());
        assert!(flying.is_empty());
        assert_eq!(
            flying_result.stripped_rules,
            vec![MovementSanitizerRule::FlyWithoutAuraOrSecurity]
        );

        let mut falling = MovementFlag::DISABLE_GRAVITY | MovementFlag::FALLING;
        let falling_result = validate_movement_flags(&mut falling, 0.0, &PlayerState::default());
        assert_eq!(falling, MovementFlag::DISABLE_GRAVITY);
        assert_eq!(
            falling_result.stripped_rules,
            vec![MovementSanitizerRule::FallingWithGravityDisabledOrCanFly]
        );
    }

    #[test]
    fn spline_elevation_rules_match_cpp() {
        let mut zero = MovementFlag::SPLINE_ELEVATION;
        let zero_result = validate_movement_flags(&mut zero, 0.0, &PlayerState::default());
        assert!(zero.is_empty());
        assert_eq!(
            zero_result.stripped_rules,
            vec![MovementSanitizerRule::SplineElevationWithZeroStep]
        );

        let mut non_zero = MovementFlag::empty();
        let non_zero_result = validate_movement_flags(&mut non_zero, 1.0, &PlayerState::default());
        assert!(non_zero.contains(MovementFlag::SPLINE_ELEVATION));
        assert_eq!(non_zero_result.added_flags, MovementFlag::SPLINE_ELEVATION);
        assert_eq!(
            non_zero_result.stripped_rules,
            vec![MovementSanitizerRule::SplineElevationAddedForNonZeroStep]
        );
    }

    #[test]
    fn warden_boundary_matches_cpp_inactive_empty_and_active_dispatch() {
        let mut state = WardenBoundaryStateLikeCpp::default();
        assert_eq!(
            handle_warden_data_like_cpp(&mut state, &[0x01, 0x02]),
            WardenDataDispatchOutcomeLikeCpp::IgnoredInactive
        );
        assert_eq!(state.dropped_inactive, 1);
        assert_eq!(state.packets_received, 0);

        state.active = true;
        assert_eq!(
            handle_warden_data_like_cpp(&mut state, &[]),
            WardenDataDispatchOutcomeLikeCpp::IgnoredEmptyPayload
        );
        assert_eq!(state.dropped_empty, 1);
        assert_eq!(state.packets_received, 0);

        assert_eq!(
            handle_warden_data_like_cpp(&mut state, &[0xAA, 0xBB, 0xCC]),
            WardenDataDispatchOutcomeLikeCpp::Dispatched { payload_len: 3 }
        );
        assert_eq!(state.packets_received, 1);
        assert_eq!(state.bytes_received, 3);
    }
}
