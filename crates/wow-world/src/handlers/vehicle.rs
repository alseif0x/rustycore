//! Vehicle packet handler bodies.
//!
//! C++ refs:
//! - `WorldSession::HandleMoveDismissVehicle`
//! - `WorldSession::HandleRequestVehiclePrevSeat`
//! - `WorldSession::HandleRequestVehicleNextSeat`
//! - `WorldSession::HandleMoveChangeVehicleSeats`
//! - `WorldSession::HandleRequestVehicleSwitchSeat`
//! - `WorldSession::HandleRideVehicleInteract`
//! - `WorldSession::HandleEjectPassenger`
//! - `WorldSession::HandleRequestVehicleExit`
//!
//! `#1263 F5 remaining families`: all eight registrations now live in the
//! `ApplicationVehicle` area registrar (`wow-world-entities` since #1363 slice
//! A1). Slice 4b moved the four remaining bodies to `vehicle_session`.
//! Session-free unit tests moved to `wow-world-entities` under #1441 T1.

pub use wow_world_entities::{
    VehicleHandlerAction, eject_passenger_action_like_cpp,
    move_change_vehicle_seats_action_like_cpp, move_dismiss_vehicle_action_like_cpp,
    request_adjacent_vehicle_seat_action_like_cpp, request_vehicle_exit_action_like_cpp,
    request_vehicle_switch_seat_action_like_cpp, ride_vehicle_interact_action_like_cpp,
};

#[cfg(test)]
mod test_shims;
