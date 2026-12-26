// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Full `TrinityCore` 3.4.3 C++ ports of all 8 `RegisterAreaTriggerAI` scripts
//! in `src/server/scripts/Spells/`:
//! - `spell_mage.cpp`: `areatrigger_mage_blizzard`
//! - `spell_paladin.cpp`: `areatrigger_pal_ashen_hallow`, `areatrigger_pal_consecration`
//! - `spell_priest.cpp`: `areatrigger_pri_angelic_feather`, `areatrigger_pri_divine_star`,
//!   `areatrigger_pri_halo`
//! - `spell_shaman.cpp`: `areatrigger_sha_earthquake`, `areatrigger_sha_wind_rush_totem`

use wow_core::{ObjectGuid, Position};

use super::actions::WorldScriptActionLikeCpp;
use super::helpers::{
    cleanup_world_script_state_like_cpp, distance_3d_like_cpp, with_world_script_state_mut_like_cpp,
};
use super::registry::WorldScriptRegistryLikeCpp;
use super::types::{
    AreaTriggerHookKindLikeCpp, AreaTriggerScriptCtxLikeCpp, AreaTriggerScriptHandlerLikeCpp,
    AreaTriggerSplineRequestLikeCpp,
};

/// Exact set of all 8 `RegisterAreaTriggerAI` script names in `TrinityCore` 3.4.3
/// `src/server/scripts/Spells/*.cpp`.
#[cfg_attr(not(test), allow(dead_code))]
pub const SCRIPT_NAMES: &[&str] = &[
    "areatrigger_mage_blizzard",
    "areatrigger_pal_ashen_hallow",
    "areatrigger_pal_consecration",
    "areatrigger_pri_angelic_feather",
    "areatrigger_pri_divine_star",
    "areatrigger_pri_halo",
    "areatrigger_sha_earthquake",
    "areatrigger_sha_wind_rush_totem",
];

// ---- Spell IDs & C++ constants ----
const SPELL_MAGE_BLIZZARD_DAMAGE: u32 = 190_357;
const BLIZZARD_TICK_PERIOD_MS: i32 = 1_000;

const SPELL_PALADIN_ASHEN_HALLOW_DAMAGE: u32 = 317_221;
const SPELL_PALADIN_ASHEN_HALLOW_HEAL: u32 = 317_223;
const SPELL_PALADIN_ASHEN_HALLOW_ALLOW_HAMMER: u32 = 330_382;
const ASHEN_HALLOW_DEFAULT_PERIOD_MS: i32 = 2_000;

const SPELL_PALADIN_CONSECRATION_PROTECTION_AURA: u32 = 188_370;
const SPELL_PALADIN_CONSECRATED_GROUND_PASSIVE: u32 = 204_054;
const SPELL_PALADIN_CONSECRATED_GROUND_SLOW: u32 = 204_242;
const CHR_SPEC_PALADIN_PROTECTION: u32 = 66;

const SPELL_PRIEST_ANGELIC_FEATHER_AURA: u32 = 121_557;
const ANGELIC_FEATHER_MAX_ACTIVE: usize = 3;

const SPELL_PRIEST_DIVINE_STAR_SHADOW: u32 = 122_121;
const SPELL_PRIEST_DIVINE_STAR_HOLY_DAMAGE: u32 = 122_128;
const SPELL_PRIEST_DIVINE_STAR_HOLY_HEAL: u32 = 110_745;
const SPELL_PRIEST_DIVINE_STAR_SHADOW_DAMAGE: u32 = 390_845;
const SPELL_PRIEST_DIVINE_STAR_SHADOW_HEAL: u32 = 390_981;
const DIVINE_STAR_DEFAULT_RANGE_YARDS: f32 = 24.0;
const DIVINE_STAR_RETURN_REPEAT_MS: i32 = 250;
const DIVINE_STAR_RETURN_EPSILON: f32 = 0.05;

const SPELL_PRIEST_HALO_SHADOW: u32 = 120_644;
const SPELL_PRIEST_HALO_HOLY_DAMAGE: u32 = 120_696;
const SPELL_PRIEST_HALO_HOLY_HEAL: u32 = 120_692;
const SPELL_PRIEST_HALO_SHADOW_DAMAGE: u32 = 390_964;
const SPELL_PRIEST_HALO_SHADOW_HEAL: u32 = 390_971;

const SPELL_SHAMAN_EARTHQUAKE_TICK: u32 = 77_478;
const EARTHQUAKE_DEFAULT_PERIOD_MS: i32 = 1_000;
const EARTHQUAKE_SP_COEFF: f64 = 0.213;

const SPELL_SHAMAN_WIND_RUSH: u32 = 192_082;
const WIND_RUSH_REFRESH_TIME_MS: i32 = 4_500;

fn clamp_u32_to_i32(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// C++ `areatrigger_mage_blizzard` (`spell_mage.cpp:305-326`):
/// Every 1000ms, caster casts `SPELL_MAGE_BLIZZARD_DAMAGE` (`190357`) at the
/// `AreaTrigger`'s current position.
fn areatrigger_mage_blizzard(
    ctx: &mut AreaTriggerScriptCtxLikeCpp,
    hook: AreaTriggerHookKindLikeCpp,
) {
    match hook {
        AreaTriggerHookKindLikeCpp::OnCreate => {
            with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
                st.set_flag(0, true);
                st.i32_slots[0] = BLIZZARD_TICK_PERIOD_MS;
            });
        }
        AreaTriggerHookKindLikeCpp::OnUpdate => {
            let ticks = with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
                if !st.has_flag(0) {
                    st.set_flag(0, true);
                    st.i32_slots[0] = BLIZZARD_TICK_PERIOD_MS;
                }
                st.i32_slots[0] = st.i32_slots[0].saturating_sub(clamp_u32_to_i32(ctx.diff_ms));
                let mut count = 0usize;
                while st.i32_slots[0] <= 0 {
                    count += 1;
                    st.i32_slots[0] += BLIZZARD_TICK_PERIOD_MS;
                }
                count
            });
            if let Some(caster) = &ctx.caster {
                let caster_guid = caster.guid;
                let pos = ctx.position;
                for _ in 0..ticks {
                    ctx.push_action(WorldScriptActionLikeCpp::cast_spell_at(
                        caster_guid,
                        pos,
                        SPELL_MAGE_BLIZZARD_DAMAGE,
                        false,
                    ));
                }
            }
        }
        AreaTriggerHookKindLikeCpp::OnRemove => {
            let _ = cleanup_world_script_state_like_cpp(ctx.trigger_guid);
        }
        _ => {}
    }
}

/// C++ `areatrigger_pal_ashen_hallow` (`spell_paladin.cpp:177-229`):
/// Periodic Heal (`317223`) + Damage (`317221`) at AT position using the
/// caster's aura effect 1 period; grants/removes `ALLOW_HAMMER` (`330382`)
/// when the caster enters/exits.
fn areatrigger_pal_ashen_hallow(
    ctx: &mut AreaTriggerScriptCtxLikeCpp,
    hook: AreaTriggerHookKindLikeCpp,
) {
    let resolved_period = ctx
        .period_ms
        .filter(|&p| p > 0)
        .map_or(ASHEN_HALLOW_DEFAULT_PERIOD_MS, |p| {
            clamp_u32_to_i32(p).max(1)
        });
    match hook {
        AreaTriggerHookKindLikeCpp::OnCreate => {
            with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
                st.set_flag(0, true);
                st.i32_slots[1] = resolved_period;
                st.i32_slots[0] = resolved_period;
            });
        }
        AreaTriggerHookKindLikeCpp::OnUpdate => {
            let ticks = with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
                if !st.has_flag(0) {
                    st.set_flag(0, true);
                    st.i32_slots[1] = resolved_period;
                    st.i32_slots[0] = resolved_period;
                } else if ctx.period_ms.is_some_and(|p| p > 0) {
                    st.i32_slots[1] = resolved_period;
                }
                let period = st.i32_slots[1].max(1);
                st.i32_slots[0] = st.i32_slots[0].saturating_sub(clamp_u32_to_i32(ctx.diff_ms));
                let mut count = 0usize;
                while st.i32_slots[0] <= 0 {
                    count += 1;
                    st.i32_slots[0] += period;
                }
                count
            });
            if let Some(caster) = &ctx.caster {
                let caster_guid = caster.guid;
                let pos = ctx.position;
                for _ in 0..ticks {
                    ctx.push_action(WorldScriptActionLikeCpp::cast_spell_at(
                        caster_guid,
                        pos,
                        SPELL_PALADIN_ASHEN_HALLOW_HEAL,
                        false,
                    ));
                    ctx.push_action(WorldScriptActionLikeCpp::cast_spell_at(
                        caster_guid,
                        pos,
                        SPELL_PALADIN_ASHEN_HALLOW_DAMAGE,
                        false,
                    ));
                }
            }
        }
        AreaTriggerHookKindLikeCpp::OnUnitEnter => {
            if let (Some(caster), Some(unit)) = (&ctx.caster, &ctx.unit)
                && unit.guid == caster.guid
            {
                ctx.push_action(WorldScriptActionLikeCpp::cast_spell(
                    unit.guid,
                    unit.guid,
                    SPELL_PALADIN_ASHEN_HALLOW_ALLOW_HAMMER,
                    true,
                ));
            }
        }
        AreaTriggerHookKindLikeCpp::OnUnitExit => {
            if let (Some(caster), Some(unit)) = (&ctx.caster, &ctx.unit)
                && unit.guid == caster.guid
            {
                ctx.push_action(WorldScriptActionLikeCpp::remove_aura(
                    unit.guid,
                    SPELL_PALADIN_ASHEN_HALLOW_ALLOW_HAMMER,
                    None,
                ));
            }
        }
        AreaTriggerHookKindLikeCpp::OnRemove => {
            let _ = cleanup_world_script_state_like_cpp(ctx.trigger_guid);
        }
        _ => {}
    }
}

/// C++ `areatrigger_pal_consecration` (`spell_paladin.cpp:298-323`):
/// Protection Paladins entering their own Consecration gain `188370`; hostile
/// targets entering while caster has `CONSECRATED_GROUND_PASSIVE` (`204054`)
/// receive `CONSECRATED_GROUND_SLOW` (`204242`); both are removed on exit.
fn areatrigger_pal_consecration(
    ctx: &mut AreaTriggerScriptCtxLikeCpp,
    hook: AreaTriggerHookKindLikeCpp,
) {
    match hook {
        AreaTriggerHookKindLikeCpp::OnUnitEnter => {
            let (Some(caster), Some(unit)) = (&ctx.caster, &ctx.unit) else {
                return;
            };
            let caster_guid = caster.guid;
            let unit_guid = unit.guid;
            let grant_prot = unit_guid == caster_guid
                && caster.is_player
                && caster.primary_specialization_id == CHR_SPEC_PALADIN_PROTECTION;
            let grant_slow = caster.is_hostile_to(unit)
                && unit.is_alive
                && caster.has_aura(SPELL_PALADIN_CONSECRATED_GROUND_PASSIVE);
            if grant_prot {
                ctx.push_action(WorldScriptActionLikeCpp::cast_spell(
                    caster_guid,
                    caster_guid,
                    SPELL_PALADIN_CONSECRATION_PROTECTION_AURA,
                    false,
                ));
            }
            if grant_slow {
                ctx.push_action(WorldScriptActionLikeCpp::cast_spell(
                    caster_guid,
                    unit_guid,
                    SPELL_PALADIN_CONSECRATED_GROUND_SLOW,
                    false,
                ));
            }
        }
        AreaTriggerHookKindLikeCpp::OnUnitExit => {
            let Some(unit) = &ctx.unit else {
                return;
            };
            let unit_guid = unit.guid;
            let caster_guid = ctx.caster.as_ref().map(|c| c.guid);
            if caster_guid == Some(unit_guid) {
                ctx.push_action(WorldScriptActionLikeCpp::remove_aura(
                    unit_guid,
                    SPELL_PALADIN_CONSECRATION_PROTECTION_AURA,
                    caster_guid,
                ));
            }
            ctx.push_action(WorldScriptActionLikeCpp::remove_aura(
                unit_guid,
                SPELL_PALADIN_CONSECRATED_GROUND_SLOW,
                caster_guid,
            ));
        }
        _ => {}
    }
}

/// C++ `areatrigger_pri_angelic_feather` (`spell_priest.cpp:244-272`):
/// Caps active feathers at 3 per caster on `OnInitialize` (expiring oldest),
/// and on friendly unit enter applies `121557` and expires self (`SetDuration(0)`).
fn areatrigger_pri_angelic_feather(
    ctx: &mut AreaTriggerScriptCtxLikeCpp,
    hook: AreaTriggerHookKindLikeCpp,
) {
    match hook {
        AreaTriggerHookKindLikeCpp::OnInitialize => {
            if ctx.caster.is_some()
                && ctx.existing_same_spell_at_guids.len() >= ANGELIC_FEATHER_MAX_ACTIVE
            {
                let oldest = ctx.existing_same_spell_at_guids[0];
                ctx.push_action(WorldScriptActionLikeCpp::DespawnTarget {
                    target: oldest,
                    delay_ms: 0,
                });
            }
        }
        AreaTriggerHookKindLikeCpp::OnUnitEnter => {
            let (Some(caster), Some(unit)) = (&ctx.caster, &ctx.unit) else {
                return;
            };
            if caster.is_friendly_to(unit) {
                let (caster_guid, unit_guid) = (caster.guid, unit.guid);
                ctx.push_action(WorldScriptActionLikeCpp::cast_spell(
                    caster_guid,
                    unit_guid,
                    SPELL_PRIEST_ANGELIC_FEATHER_AURA,
                    true,
                ));
                ctx.set_duration_ms = Some(0);
                ctx.remove_trigger = true;
                ctx.push_action(WorldScriptActionLikeCpp::DespawnSelf { delay_ms: 0 });
            }
        }
        _ => {}
    }
}

fn divine_star_return_spline(
    at_pos: Position,
    caster_pos: Position,
    max_dist: f32,
) -> AreaTriggerSplineRequestLikeCpp {
    let dist = distance_3d_like_cpp(at_pos, caster_pos);
    let safe_max = max_dist.max(1.0);
    let duration_ms = ((dist / safe_max) * 1000.0).round().max(1.0) as u32;
    AreaTriggerSplineRequestLikeCpp {
        points: vec![at_pos, at_pos, caster_pos, caster_pos],
        duration_ms,
    }
}

fn handle_divine_star_unit_hit(ctx: &mut AreaTriggerScriptCtxLikeCpp) {
    let (Some(caster), Some(unit)) = (&ctx.caster, &ctx.unit) else {
        return;
    };
    if !unit.is_alive {
        return;
    }
    let newly_hit =
        with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| st.track_guid_once(unit.guid));
    if !newly_hit {
        return;
    }
    let is_shadow = ctx.spell_id == SPELL_PRIEST_DIVINE_STAR_SHADOW;
    let spell_id = if caster.is_hostile_to(unit) {
        if is_shadow {
            SPELL_PRIEST_DIVINE_STAR_SHADOW_DAMAGE
        } else {
            SPELL_PRIEST_DIVINE_STAR_HOLY_DAMAGE
        }
    } else if caster.is_friendly_to(unit) {
        if is_shadow {
            SPELL_PRIEST_DIVINE_STAR_SHADOW_HEAL
        } else {
            SPELL_PRIEST_DIVINE_STAR_HOLY_HEAL
        }
    } else {
        return;
    };
    let (caster_guid, unit_guid) = (caster.guid, unit.guid);
    ctx.push_action(WorldScriptActionLikeCpp::cast_spell(
        caster_guid,
        unit_guid,
        spell_id,
        true,
    ));
}

fn divine_star_on_init(ctx: &mut AreaTriggerScriptCtxLikeCpp) {
    let Some(caster) = &ctx.caster else {
        return;
    };
    let caster_pos = caster.position;
    let max_dist = if ctx.effect1_value > 0.0 {
        ctx.effect1_value
    } else {
        DIVINE_STAR_DEFAULT_RANGE_YARDS
    };
    with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
        st.f32_slots = [caster_pos.x, caster_pos.y, caster_pos.z, max_dist];
        st.clear_tracked_guids();
        st.set_flag(0, false);
        st.i32_slots[0] = 0;
    });
    let dest = caster_pos.point_at_distance(max_dist, 0.0);
    let travel = distance_3d_like_cpp(ctx.position, dest);
    let duration_ms = (travel * (1000.0 / max_dist)).round().max(1.0) as u32;
    ctx.spline_request = Some(AreaTriggerSplineRequestLikeCpp {
        points: vec![ctx.position, dest],
        duration_ms,
    });
}

fn divine_star_on_dest_reached(ctx: &mut AreaTriggerScriptCtxLikeCpp) {
    let Some(caster) = &ctx.caster else {
        return;
    };
    let caster_pos = caster.position;
    let (saved_pos, max_dist) = with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
        let p = Position::xyz(st.f32_slots[0], st.f32_slots[1], st.f32_slots[2]);
        let d = if st.f32_slots[3] > 0.0 {
            st.f32_slots[3]
        } else {
            DIVINE_STAR_DEFAULT_RANGE_YARDS
        };
        (p, d)
    });
    if distance_3d_like_cpp(ctx.position, saved_pos) > DIVINE_STAR_RETURN_EPSILON {
        with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
            st.clear_tracked_guids();
            st.set_flag(0, true);
            st.i32_slots[0] = DIVINE_STAR_RETURN_REPEAT_MS;
            st.f32_slots[0] = caster_pos.x;
            st.f32_slots[1] = caster_pos.y;
            st.f32_slots[2] = caster_pos.z;
        });
        ctx.spline_request = Some(divine_star_return_spline(
            ctx.position,
            caster_pos,
            max_dist,
        ));
    } else {
        ctx.remove_trigger = true;
        ctx.push_action(WorldScriptActionLikeCpp::DespawnSelf { delay_ms: 0 });
        let _ = cleanup_world_script_state_like_cpp(ctx.trigger_guid);
    }
}

fn divine_star_on_update(ctx: &mut AreaTriggerScriptCtxLikeCpp) {
    let Some(caster) = &ctx.caster else {
        return;
    };
    let caster_pos = caster.position;
    let refresh_max = with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
        if !st.has_flag(0) {
            return None;
        }
        st.i32_slots[0] = st.i32_slots[0].saturating_sub(clamp_u32_to_i32(ctx.diff_ms));
        if st.i32_slots[0] > 0 {
            return None;
        }
        while st.i32_slots[0] <= 0 {
            st.i32_slots[0] += DIVINE_STAR_RETURN_REPEAT_MS;
        }
        st.f32_slots[0] = caster_pos.x;
        st.f32_slots[1] = caster_pos.y;
        st.f32_slots[2] = caster_pos.z;
        Some(if st.f32_slots[3] > 0.0 {
            st.f32_slots[3]
        } else {
            DIVINE_STAR_DEFAULT_RANGE_YARDS
        })
    });
    if let Some(max_dist) = refresh_max {
        ctx.spline_request = Some(divine_star_return_spline(
            ctx.position,
            caster_pos,
            max_dist,
        ));
    }
}

/// C++ `areatrigger_pri_divine_star` (`spell_priest.cpp:834-949`):
/// Travels forward `EFFECT_1` yards in 1000ms, hits each enemy/ally once on the
/// outbound leg, clears `_affectedUnits` and repeats return-to-caster splines
/// every 250ms at the apex, then removes itself on return within 0.05 yards.
fn areatrigger_pri_divine_star(
    ctx: &mut AreaTriggerScriptCtxLikeCpp,
    hook: AreaTriggerHookKindLikeCpp,
) {
    match hook {
        AreaTriggerHookKindLikeCpp::OnInitialize => divine_star_on_init(ctx),
        AreaTriggerHookKindLikeCpp::OnUnitEnter | AreaTriggerHookKindLikeCpp::OnUnitExit => {
            handle_divine_star_unit_hit(ctx);
        }
        AreaTriggerHookKindLikeCpp::OnDestinationReached => divine_star_on_dest_reached(ctx),
        AreaTriggerHookKindLikeCpp::OnUpdate => divine_star_on_update(ctx),
        AreaTriggerHookKindLikeCpp::OnRemove => {
            let _ = cleanup_world_script_state_like_cpp(ctx.trigger_guid);
        }
        _ => {}
    }
}

/// C++ `areatrigger_pri_halo` (`spell_priest.cpp:1148-1164`):
/// On unit enter, casts Holy or Shadow Halo Damage on hostile targets and
/// Holy or Shadow Halo Heal on friendly targets.
fn areatrigger_pri_halo(ctx: &mut AreaTriggerScriptCtxLikeCpp, hook: AreaTriggerHookKindLikeCpp) {
    if hook != AreaTriggerHookKindLikeCpp::OnUnitEnter {
        return;
    }
    let (Some(caster), Some(unit)) = (&ctx.caster, &ctx.unit) else {
        return;
    };
    if !unit.is_alive {
        return;
    }
    let is_shadow = ctx.spell_id == SPELL_PRIEST_HALO_SHADOW;
    let spell_id = if caster.is_hostile_to(unit) {
        if is_shadow {
            SPELL_PRIEST_HALO_SHADOW_DAMAGE
        } else {
            SPELL_PRIEST_HALO_HOLY_DAMAGE
        }
    } else if caster.is_friendly_to(unit) {
        if is_shadow {
            SPELL_PRIEST_HALO_SHADOW_HEAL
        } else {
            SPELL_PRIEST_HALO_HOLY_HEAL
        }
    } else {
        return;
    };
    let (caster_guid, unit_guid) = (caster.guid, unit.guid);
    ctx.push_action(WorldScriptActionLikeCpp::cast_spell(
        caster_guid,
        unit_guid,
        spell_id,
        true,
    ));
}

/// C++ `areatrigger_sha_earthquake::AddStunnedTarget` (`spell_shaman.cpp:213-216`):
/// Each target can only be stunned once per Earthquake `AreaTrigger` instance.
#[must_use]
pub fn earthquake_add_stunned_target_like_cpp(
    at_guid: ObjectGuid,
    target_guid: ObjectGuid,
) -> bool {
    with_world_script_state_mut_like_cpp(at_guid, |st| st.track_guid_once(target_guid))
}

/// C++ `areatrigger_sha_earthquake` (`spell_shaman.cpp:183-223`):
/// Immediate first tick (`_refreshTimer = 0`) and periodic `77478` ticks with
/// `BP0 = spell_power * 0.213 * damage_multiplier` and `original_caster = at_guid`.
fn areatrigger_sha_earthquake(
    ctx: &mut AreaTriggerScriptCtxLikeCpp,
    hook: AreaTriggerHookKindLikeCpp,
) {
    let resolved_period = ctx
        .period_ms
        .filter(|&p| p > 0)
        .map_or(EARTHQUAKE_DEFAULT_PERIOD_MS, |p| clamp_u32_to_i32(p).max(1));
    let resolved_mult = if ctx.damage_multiplier > 0.0 {
        ctx.damage_multiplier
    } else {
        1.0
    };
    match hook {
        AreaTriggerHookKindLikeCpp::OnCreate => {
            with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
                st.set_flag(0, true);
                st.i32_slots[0] = 0;
                st.i32_slots[1] = resolved_period;
                st.f32_slots[0] = resolved_mult;
                st.clear_tracked_guids();
            });
        }
        AreaTriggerHookKindLikeCpp::OnUpdate => {
            let (ticks, mult) = with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
                if !st.has_flag(0) {
                    st.set_flag(0, true);
                    st.i32_slots[0] = 0;
                    st.i32_slots[1] = resolved_period;
                    st.f32_slots[0] = resolved_mult;
                }
                let period = st.i32_slots[1].max(1);
                let damage_mult = if st.f32_slots[0] > 0.0 {
                    st.f32_slots[0]
                } else {
                    1.0
                };
                st.i32_slots[0] = st.i32_slots[0].saturating_sub(clamp_u32_to_i32(ctx.diff_ms));
                let mut count = 0usize;
                while st.i32_slots[0] <= 0 {
                    count += 1;
                    st.i32_slots[0] += period;
                }
                (count, damage_mult)
            });
            if let Some(caster) = &ctx.caster {
                let caster_guid = caster.guid;
                let bp0 =
                    (f64::from(caster.spell_power) * EARTHQUAKE_SP_COEFF * f64::from(mult)) as i32;
                let pos = ctx.position;
                let at_guid = ctx.trigger_guid;
                for _ in 0..ticks {
                    ctx.push_action(WorldScriptActionLikeCpp::cast_spell_at_with_bp0(
                        caster_guid,
                        pos,
                        SPELL_SHAMAN_EARTHQUAKE_TICK,
                        bp0,
                        Some(at_guid),
                    ));
                }
            }
        }
        AreaTriggerHookKindLikeCpp::OnRemove => {
            let _ = cleanup_world_script_state_like_cpp(ctx.trigger_guid);
        }
        _ => {}
    }
}

/// C++ `areatrigger_sha_wind_rush_totem` (`spell_shaman.cpp:978-1018`):
/// Grants `SPELL_SHAMAN_WIND_RUSH` (`192082`) to friendly units on enter and
/// refreshes every 4500ms for all friendly units inside the `AreaTrigger`.
fn areatrigger_sha_wind_rush_totem(
    ctx: &mut AreaTriggerScriptCtxLikeCpp,
    hook: AreaTriggerHookKindLikeCpp,
) {
    match hook {
        AreaTriggerHookKindLikeCpp::OnCreate => {
            with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
                st.set_flag(0, true);
                st.i32_slots[0] = WIND_RUSH_REFRESH_TIME_MS;
            });
        }
        AreaTriggerHookKindLikeCpp::OnUpdate => {
            let due = with_world_script_state_mut_like_cpp(ctx.trigger_guid, |st| {
                if !st.has_flag(0) {
                    st.set_flag(0, true);
                    st.i32_slots[0] = WIND_RUSH_REFRESH_TIME_MS;
                }
                st.i32_slots[0] = st.i32_slots[0].saturating_sub(clamp_u32_to_i32(ctx.diff_ms));
                if st.i32_slots[0] <= 0 {
                    st.i32_slots[0] += WIND_RUSH_REFRESH_TIME_MS;
                    true
                } else {
                    false
                }
            });
            if due && let Some(caster) = &ctx.caster {
                let caster_guid = caster.guid;
                let friendly_targets: Vec<ObjectGuid> = ctx
                    .inside_units
                    .iter()
                    .filter(|u| caster.is_friendly_to(u))
                    .map(|u| u.guid)
                    .collect();
                for target_guid in friendly_targets {
                    ctx.push_action(WorldScriptActionLikeCpp::cast_spell(
                        caster_guid,
                        target_guid,
                        SPELL_SHAMAN_WIND_RUSH,
                        true,
                    ));
                }
            }
        }
        AreaTriggerHookKindLikeCpp::OnUnitEnter => {
            if let (Some(caster), Some(unit)) = (&ctx.caster, &ctx.unit)
                && caster.is_friendly_to(unit)
            {
                let (caster_guid, unit_guid) = (caster.guid, unit.guid);
                ctx.push_action(WorldScriptActionLikeCpp::cast_spell(
                    caster_guid,
                    unit_guid,
                    SPELL_SHAMAN_WIND_RUSH,
                    true,
                ));
            }
        }
        AreaTriggerHookKindLikeCpp::OnRemove => {
            let _ = cleanup_world_script_state_like_cpp(ctx.trigger_guid);
        }
        _ => {}
    }
}

/// Register all 8 `Spells/*.cpp` `AreaTriggerAI` scripts in `reg`.
pub(crate) fn register(reg: &mut WorldScriptRegistryLikeCpp) {
    use AreaTriggerHookKindLikeCpp as H;
    reg.register_areatrigger_script(
        "areatrigger_mage_blizzard",
        AreaTriggerScriptHandlerLikeCpp::new(
            &[H::OnCreate, H::OnUpdate, H::OnRemove],
            areatrigger_mage_blizzard,
        ),
    );
    reg.register_areatrigger_script(
        "areatrigger_pal_ashen_hallow",
        AreaTriggerScriptHandlerLikeCpp::new(
            &[
                H::OnCreate,
                H::OnUpdate,
                H::OnUnitEnter,
                H::OnUnitExit,
                H::OnRemove,
            ],
            areatrigger_pal_ashen_hallow,
        ),
    );
    reg.register_areatrigger_script(
        "areatrigger_pal_consecration",
        AreaTriggerScriptHandlerLikeCpp::new(
            &[H::OnUnitEnter, H::OnUnitExit],
            areatrigger_pal_consecration,
        ),
    );
    reg.register_areatrigger_script(
        "areatrigger_pri_angelic_feather",
        AreaTriggerScriptHandlerLikeCpp::new(
            &[H::OnInitialize, H::OnUnitEnter],
            areatrigger_pri_angelic_feather,
        ),
    );
    reg.register_areatrigger_script(
        "areatrigger_pri_divine_star",
        AreaTriggerScriptHandlerLikeCpp::new(
            &[
                H::OnInitialize,
                H::OnUpdate,
                H::OnUnitEnter,
                H::OnUnitExit,
                H::OnDestinationReached,
                H::OnRemove,
            ],
            areatrigger_pri_divine_star,
        ),
    );
    reg.register_areatrigger_script(
        "areatrigger_pri_halo",
        AreaTriggerScriptHandlerLikeCpp::new(&[H::OnUnitEnter], areatrigger_pri_halo),
    );
    reg.register_areatrigger_script(
        "areatrigger_sha_earthquake",
        AreaTriggerScriptHandlerLikeCpp::new(
            &[H::OnCreate, H::OnUpdate, H::OnRemove],
            areatrigger_sha_earthquake,
        ),
    );
    reg.register_areatrigger_script(
        "areatrigger_sha_wind_rush_totem",
        AreaTriggerScriptHandlerLikeCpp::new(
            &[H::OnCreate, H::OnUpdate, H::OnUnitEnter, H::OnRemove],
            areatrigger_sha_wind_rush_totem,
        ),
    );
}
