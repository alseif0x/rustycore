// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Mixed explicit+generic multi-effect player aura side-effect synchronization
//! split out of `execution_auras.rs` to keep file size under budget.

use super::*;

/// Annotate the single canonical `AuraApplication` created for a mixed explicit+generic
/// multi-effect player spell and run its explicit movement-speed / flight / scale
/// side-effects without allocating a second aura slot or duplicate `AuraUpdate`.
pub(super) fn sync_mixed_explicit_player_aura_side_effects_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &mut H,
    spell_id: i32,
    aura_caster_guid: ObjectGuid,
    spell_info: &wow_data::SpellInfo,
) {
    use wow_data::spell::aura_types as at;
    use wow_entities::RepresentedAuraEffectLikeCpp as Eff;

    let mut primary_represented: Option<(Eff, i32)> = None;
    let mut recompute_run = false;
    let mut recompute_swim = false;
    let mut recompute_forward = false;
    let mut recompute_backward = false;
    let mut recompute_mounted = false;
    let mut recompute_flight = false;
    let mut enable_flight_flags = false;

    for effect in spell_info
        .effects()
        .iter()
        .filter(|e| e.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA)
    {
        let mapped = match effect.effect_aura {
            at::SPELL_AURA_MOD_DETECT_RANGE => Some(Eff::ModDetectRange),
            at::SPELL_AURA_MOD_DETECTED_RANGE => Some(Eff::ModDetectedRange),
            at::SPELL_AURA_MOD_RESTED_XP_CONSUMPTION => Some(Eff::ModRestedXpConsumption),
            at::SPELL_AURA_MOD_SCALE => Some(Eff::ModScale),
            at::SPELL_AURA_MOD_SPEED_NO_CONTROL => Some(Eff::ModSpeedNoControl),
            at::SPELL_AURA_MOD_INCREASE_SPEED => {
                recompute_run = true;
                Some(Eff::Speed)
            }
            at::SPELL_AURA_MOD_INCREASE_SWIM_SPEED => {
                recompute_swim = true;
                Some(Eff::SwimSpeed)
            }
            at::SPELL_AURA_MOD_DECREASE_SPEED => {
                recompute_forward = true;
                recompute_backward = true;
                Some(Eff::DecreaseSpeed)
            }
            at::SPELL_AURA_USE_NORMAL_MOVEMENT_SPEED => {
                recompute_forward = true;
                Some(Eff::UseNormalMovementSpeed)
            }
            at::SPELL_AURA_MOD_MINIMUM_SPEED => {
                recompute_run = true;
                Some(Eff::MinimumSpeed)
            }
            at::SPELL_AURA_MOD_MINIMUM_SPEED_RATE => {
                recompute_run = true;
                Some(Eff::MinimumSpeedRate)
            }
            at::SPELL_AURA_MOD_SPEED_ALWAYS => {
                recompute_run = true;
                Some(Eff::SpeedAlways)
            }
            at::SPELL_AURA_MOD_SPEED_NOT_STACK => {
                recompute_run = true;
                Some(Eff::SpeedNotStack)
            }
            at::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED => {
                recompute_mounted = true;
                Some(Eff::MountedSpeed)
            }
            at::SPELL_AURA_MOD_MOUNTED_SPEED_ALWAYS => {
                recompute_mounted = true;
                Some(Eff::MountedSpeedAlways)
            }
            at::SPELL_AURA_MOD_MOUNTED_SPEED_NOT_STACK => {
                recompute_mounted = true;
                Some(Eff::MountedSpeedNotStack)
            }
            at::SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED => {
                enable_flight_flags = true;
                recompute_mounted = true;
                Some(Eff::MountedFlightSpeed)
            }
            at::SPELL_AURA_FLY => {
                enable_flight_flags = true;
                Some(Eff::Fly)
            }
            at::SPELL_AURA_MOD_INCREASE_FLIGHT_SPEED => {
                recompute_flight = true;
                Some(Eff::FlightSpeed)
            }
            at::SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED => {
                recompute_flight = true;
                Some(Eff::VehicleFlightSpeed)
            }
            at::SPELL_AURA_MOD_MOUNTED_FLIGHT_SPEED_ALWAYS => {
                recompute_mounted = true;
                Some(Eff::MountedFlightSpeedAlways)
            }
            at::SPELL_AURA_MOD_FLIGHT_SPEED_NOT_STACK => {
                recompute_mounted = true;
                Some(Eff::FlightSpeedNotStack)
            }
            _ => None,
        };
        if primary_represented.is_none()
            && let Some(kind) = mapped
        {
            primary_represented = Some((kind, effect.effect_base_points));
        }
    }

    if let Some((kind, amount)) = primary_represented {
        let _ = host.core().with_owned_player_mut_like_cpp(|player| {
            let existing = player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .find(|a| a.spell_id == spell_id && a.caster_guid == aura_caster_guid)
                .cloned();
            if let Some(mut app) = existing {
                app.represented_effect = Some(kind);
                app.represented_amount = amount;
                player.insert_player_visible_aura_like_cpp(app);
            }
        });
    }

    if enable_flight_flags {
        update_represented_flight_flags_for_flight_aura_like_cpp(host, true);
    }
    if recompute_forward {
        host.hub_mut()
            .recompute_represented_forward_speed_rates_like_cpp();
    }
    if recompute_backward {
        host.hub_mut()
            .recompute_represented_backward_speed_rates_like_cpp();
    }
    if recompute_run {
        host.hub_mut()
            .recompute_represented_run_speed_rate_like_cpp();
    }
    if recompute_swim {
        host.hub_mut()
            .recompute_represented_swim_speed_rate_like_cpp();
    }
    if recompute_mounted {
        host.hub_mut()
            .recompute_represented_mounted_speed_rates_like_cpp();
    }
    if recompute_flight {
        host.hub_mut()
            .recompute_represented_flight_speed_rate_like_cpp();
    }
}
