// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Mage `SpellScript` + `AuraScript` implementations (part 1 of 3):
//! `spell_mage_alter_time_aura` through `spell_mage_ethereal_blink`
//! (16 C++ classes / 15 `ScriptName` registrations from `spell_mage.cpp`).

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp, with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::delayed_events::DelayedScriptEventLikeCpp;
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEFAULT, AURA_REMOVE_BY_EXPIRE, ETHEREAL_BLINK_SRC_SET_FLAG,
    SPELL_MAGE_ALTER_TIME_AURA, SPELL_MAGE_ALTER_TIME_VISUAL, SPELL_MAGE_ARCANE_ALTER_TIME_AURA,
    SPELL_MAGE_ARCANE_CHARGE, SPELL_MAGE_ARCANE_MAGE, SPELL_MAGE_BLAZING_BARRIER_TRIGGER,
    SPELL_MAGE_BLINK, SPELL_MAGE_BLIZZARD_SLOW, SPELL_MAGE_CAUTERIZE_DOT, SPELL_MAGE_CAUTERIZED,
    SPELL_MAGE_COMET_STORM_DAMAGE, SPELL_MAGE_COMET_STORM_VISUAL, SPELL_MAGE_CONE_OF_COLD,
    SPELL_MAGE_CONE_OF_COLD_SLOW, SPELL_MAGE_CONJURE_REFRESHMENT,
    SPELL_MAGE_CONJURE_REFRESHMENT_TABLE, SPELL_MAGE_ETHEREAL_BLINK, SPELL_MAGE_FROST_NOVA,
    SPELL_MAGE_ICE_BARRIER, SPELL_MAGE_ICE_BLOCK, SPELL_MAGE_MASTER_OF_TIME,
    SPELL_MAGE_REVERBERATE, TRIGGERED_IGNORE_CAST_IN_PROGRESS, calculate_pct_i32, cast_triggered,
    cast_with_dest_flags, count_pct_from_max_health_u64, effective_self_caster,
    non_empty_target_guid, roll_chance_i32,
};

/// `Alter Time` (`110_909` / `342_246`) maximum return distance in yards.
const ALTER_TIME_MAX_DISTANCE: f32 = 100.0;
/// Runtime-state flag bit marking a snapshot captured on `OnEffectApply`.
const ALTER_TIME_SAVED_FLAG: u32 = 1 << 0;

/// Default secondary-target damage percentage (`EFFECT_1`) for `Arcane Barrage` (`44_425`).
const ARCANE_BARRAGE_SECONDARY_PCT: i32 = 40;

/// Default `Reverberate` (`281_482`) trigger chance (`EFFECT_0`, `50%`) and
/// required target count (`EFFECT_1`, `3` targets).
const REVERBERATE_DEFAULT_PROC_CHANCE: i32 = 50;
const REVERBERATE_DEFAULT_REQUIRED_TARGETS: usize = 3;

/// C++ `(1 << MECHANIC_INTERRUPT) | (1 << MECHANIC_SILENCE)` (`SharedDefines.h:2549,2566`).
const MECHANIC_MASK_INTERRUPT_OR_SILENCE: u32 = (1u32 << 26) | (1u32 << 9);

/// `Cauterize` (`86_949`) `EFFECT_1` health restoration percentage (`35%`) and
/// `EFFECT_2` triggered speed buff (`194_329`).
const CAUTERIZE_DEFAULT_HEAL_PCT: i32 = 35;
const SPELL_MAGE_CAUTERIZE_SPEED: u32 = 194_329;

/// Exact C++ `spell_mage_cold_snap::SpellsToReset` (`spell_mage.cpp:419-424`).
const COLD_SNAP_SPELLS_TO_RESET: [u32; 3] = [
    SPELL_MAGE_CONE_OF_COLD,
    SPELL_MAGE_ICE_BARRIER,
    SPELL_MAGE_ICE_BLOCK,
];

/// `Comet Storm` (`153_595`) total comet count (`7`) and delay range (`100..=275` ms).
const COMET_STORM_TOTAL_COMETS: u8 = 7;
const COMET_STORM_MIN_DELAY_MS: u32 = 100;
const COMET_STORM_MAX_DELAY_MS: u32 = 275;

/// `Conjure Refreshment` (`190_336`) scratch bit indicating the caster is in a
/// party/raid (`Group* group = caster->GetGroup()`).
pub(crate) const CONJURE_REFRESHMENT_IN_GROUP_FLAG: u32 = 1 << 0;

/// `Ethereal Blink` (`410_939`) `EFFECT_1` triggered area-slow spell (`410_941`).
const SPELL_MAGE_ETHEREAL_BLINK_TRIGGERED: u32 = 410_941;

fn pack_u64_to_i32_pair(val: u64) -> (i32, i32) {
    let lo = i32::from_le_bytes((val as u32).to_le_bytes());
    let hi = i32::from_le_bytes(((val >> 32) as u32).to_le_bytes());
    (lo, hi)
}

fn unpack_u64_from_i32_pair(lo: i32, hi: i32) -> u64 {
    let lo_u = u64::from(u32::from_le_bytes(lo.to_le_bytes()));
    let hi_u = u64::from(u32::from_le_bytes(hi.to_le_bytes()));
    lo_u | (hi_u << 32)
}

/// Known 3.4.3 interrupt and silence spell IDs used as fallback when
/// `DoCheckProc` runs without a caller-populated mechanic mask in `ctx.amount`.
const fn is_known_interrupt_or_silence_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        72 | 1330
            | 1766
            | 2139
            | 6552
            | 15_487
            | 16_979
            | 18_498
            | 19_647
            | 25_046
            | 28_730
            | 31_935
            | 34_490
            | 47_476
            | 47_528
            | 50_613
            | 57_994
            | 78_675
            | 80_964
            | 80_965
            | 96_231
    )
}

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use AuraScriptHandlerLikeCpp as AuraH;
    use SpellHookKindLikeCpp as Sh;
    use SpellScriptHandlerLikeCpp as SpellH;

    reg.register_aura_script(
        "spell_mage_alter_time_aura",
        AuraH::new(
            &[Ah::OnEffectApply, Ah::AfterEffectRemove],
            handle_alter_time_aura,
        ),
    );
    reg.register_spell_script(
        "spell_mage_alter_time_active",
        SpellH::new(&[Sh::EffectHit], handle_alter_time_active),
    );
    reg.register_spell_script(
        "spell_mage_arcane_barrage",
        SpellH::new(
            &[Sh::EffectLaunchTarget, Sh::EffectHitTarget],
            handle_arcane_barrage,
        ),
    );
    reg.register_spell_script(
        "spell_mage_arcane_charge_clear",
        SpellH::new(&[Sh::EffectHitTarget], handle_arcane_charge_clear),
    );
    reg.register_spell_script(
        "spell_mage_arcane_explosion",
        SpellH::new(&[Sh::EffectHitTarget], handle_arcane_explosion),
    );
    reg.register_aura_script(
        "spell_mage_blazing_barrier",
        AuraH::new(
            &[Ah::DoEffectCalcAmount, Ah::OnEffectProc],
            handle_blazing_barrier,
        ),
    );
    reg.register_spell_script(
        "spell_mage_blizzard_damage",
        SpellH::new(&[Sh::EffectHitTarget], handle_blizzard_damage),
    );
    reg.register_aura_script(
        "spell_mage_burning_determination",
        AuraH::new(&[Ah::DoCheckProc], handle_burning_determination),
    );
    reg.register_spell_and_aura_script(
        "spell_mage_cauterize",
        SpellH::new(&[Sh::EffectLaunch], handle_cauterize),
        AuraH::new(&[Ah::OnEffectAbsorb], handle_cauterize_aura),
    );
    reg.register_spell_script(
        "spell_mage_cold_snap",
        SpellH::new(&[Sh::EffectHit], handle_cold_snap),
    );
    reg.register_spell_script(
        "spell_mage_comet_storm",
        SpellH::new(&[Sh::EffectHit], handle_comet_storm),
    );
    reg.register_spell_script(
        "spell_mage_comet_storm_damage",
        SpellH::new(&[Sh::EffectHit], handle_comet_storm_damage),
    );
    reg.register_spell_script(
        "spell_mage_cone_of_cold",
        SpellH::new(&[Sh::EffectHitTarget], handle_cone_of_cold),
    );
    reg.register_spell_script(
        "spell_mage_conjure_refreshment",
        SpellH::new(&[Sh::EffectHitTarget], handle_conjure_refreshment),
    );
    reg.register_aura_script(
        "spell_mage_ethereal_blink",
        AuraH::new(
            &[Ah::OnEffectProc, Ah::AfterEffectRemove],
            handle_ethereal_blink,
        ),
    );
}

/// `110_909`, `342_246` - Alter Time Aura (`spell_mage.cpp:101-148`).
///
/// Runtime state layout in `AuraScriptRuntimeStateLikeCpp`:
/// - `i32_slots[0..2]`: saved `u64` health (little-endian pair)
/// - `i32_slots[2]`: saved `map_id`
/// - `f32_slots`: `[x, y, z, o]`
/// - `flag_bits`: `ALTER_TIME_SAVED_FLAG`
fn handle_alter_time_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            let (hp_lo, hp_hi) = pack_u64_to_i32_pair(ctx.owner.health);
            let map_id = i32::from(ctx.owner.map_id);
            let pos = [ctx.owner.x, ctx.owner.y, ctx.owner.z, ctx.owner.o];
            with_aura_script_state_mut_like_cpp(owner_guid, ctx.spell_id, caster_key, |st| {
                st.i32_slots[0] = hp_lo;
                st.i32_slots[1] = hp_hi;
                st.i32_slots[2] = map_id;
                st.f32_slots = pos;
                st.flag_bits = ALTER_TIME_SAVED_FLAG;
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let saved = get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, caster_key);
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, caster_key);
            let Some(st) = saved else {
                return;
            };
            if (st.flag_bits & ALTER_TIME_SAVED_FLAG) == 0
                || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE
            {
                return;
            }
            let saved_map = u16::try_from(st.i32_slots[2]).unwrap_or(ctx.owner.map_id);
            let [sx, sy, sz, so] = st.f32_slots;
            if ctx.owner.map_id != saved_map
                || ctx.owner.distance_3d(sx, sy, sz) > ALTER_TIME_MAX_DISTANCE
            {
                return;
            }
            let saved_health = unpack_u64_from_i32_pair(st.i32_slots[0], st.i32_slots[1]);
            let health_delta =
                i64::try_from(i128::from(saved_health) - i128::from(ctx.owner.health)).unwrap_or(0);
            if health_delta != 0 {
                ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
                    target: owner_guid,
                    delta: health_delta,
                });
            }
            ctx.push_action(ScriptActionLikeCpp::Teleport {
                target: owner_guid,
                map_id: saved_map,
                x: sx,
                y: sy,
                z: sz,
                o: so,
            });
            if ctx.owner.has_aura(SPELL_MAGE_MASTER_OF_TIME) {
                ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
                    target: owner_guid,
                    spell_id: SPELL_MAGE_BLINK,
                });
            }
            ctx.push_action(cast_with_dest_flags(
                owner_guid,
                owner_guid,
                SPELL_MAGE_ALTER_TIME_VISUAL,
                None,
                0,
                None,
            ));
        }
        _ => {}
    }
}

/// `127_140`, `342_247` - Alter Time Active (`spell_mage.cpp:150-174`).
fn handle_alter_time_active(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    for aura_id in [
        SPELL_MAGE_ALTER_TIME_AURA,
        SPELL_MAGE_ARCANE_ALTER_TIME_AURA,
    ] {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: caster_guid,
            spell_id: aura_id,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_EXPIRE,
        });
    }
}

/// `44_425` - Arcane Barrage (`spell_mage.cpp:176-203`).
fn handle_arcane_barrage(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
        return;
    };
    match hook {
        SpellHookKindLikeCpp::EffectLaunchTarget if ctx.effect_index == 1 => {
            ctx.state.guid_slot = Some(target_guid);
            if ctx.effect_value > 0 {
                ctx.state.i32_slots[0] = ctx.effect_value;
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 0 => {
            if ctx
                .state
                .guid_slot
                .is_some_and(|primary| target_guid != primary)
            {
                let pct = if ctx.state.i32_slots[0] > 0 {
                    ctx.state.i32_slots[0]
                } else if ctx.effect_value > 0 {
                    ctx.effect_value
                } else {
                    ARCANE_BARRAGE_SECONDARY_PCT
                };
                ctx.hit_damage = calculate_pct_i32(ctx.hit_damage, pct);
            }
        }
        _ => {}
    }
}

/// `195_302` - Arcane Charge Clear (`spell_mage.cpp:205-222`).
fn handle_arcane_charge_clear(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: target_guid,
        spell_id: SPELL_MAGE_ARCANE_CHARGE,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `1449` - Arcane Explosion (`spell_mage.cpp:224-269`).
fn handle_arcane_explosion(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget {
        return;
    }
    match ctx.effect_index {
        1 => {
            ctx.state.i32_slots[2] = ctx.state.i32_slots[2].saturating_add(1);
        }
        0 => {
            let target_count = if ctx.target_list.is_empty() {
                usize::try_from(ctx.state.i32_slots[2].max(0)).unwrap_or(0)
            } else {
                ctx.target_list.len()
            };
            if target_count == 0 || !ctx.caster.has_aura(SPELL_MAGE_ARCANE_MAGE) {
                ctx.prevent_hit_default_effect();
            }
        }
        2 => {
            if !ctx.caster.has_aura(SPELL_MAGE_REVERBERATE) {
                ctx.prevent_hit_default_effect();
                return;
            }
            let target_count = if ctx.target_list.is_empty() {
                usize::try_from(ctx.state.i32_slots[2].max(0)).unwrap_or(0)
            } else {
                ctx.target_list.len()
            };
            let required_targets = if ctx.state.i32_slots[1] > 0 {
                usize::try_from(ctx.state.i32_slots[1])
                    .unwrap_or(REVERBERATE_DEFAULT_REQUIRED_TARGETS)
            } else {
                REVERBERATE_DEFAULT_REQUIRED_TARGETS
            };
            let trigger_chance = if ctx.state.i32_slots[0] > 0 {
                ctx.state.i32_slots[0]
            } else if ctx.effect_value > 0 {
                ctx.effect_value
            } else {
                REVERBERATE_DEFAULT_PROC_CHANCE
            };
            if target_count < required_targets || !roll_chance_i32(trigger_chance) {
                ctx.prevent_hit_default_effect();
            }
        }
        _ => {}
    }
}

/// `235_313` - Blazing Barrier (`spell_mage.cpp:271-301`).
fn handle_blazing_barrier(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoEffectCalcAmount if ctx.effect_index == 0 => {
            ctx.can_be_recalculated = false;
            if !ctx.caster_guid.is_empty() {
                ctx.amount = (f64::from(ctx.owner.spell_power.max(0)) * 7.0) as i32;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 1 => {
            ctx.prevent_default_action();
            let owner_guid = ctx.owner.guid;
            let Some(attacker_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
                return;
            };
            if !owner_guid.is_empty() {
                ctx.push_action(cast_triggered(
                    owner_guid,
                    attacker_guid,
                    SPELL_MAGE_BLAZING_BARRIER_TRIGGER,
                ));
            }
        }
        _ => {}
    }
}

/// `190_357` - Blizzard (Damage) (`spell_mage.cpp:328-345`).
fn handle_blizzard_damage(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
        return;
    };
    ctx.push_action(cast_with_dest_flags(
        ctx.caster.guid,
        target_guid,
        SPELL_MAGE_BLIZZARD_SLOW,
        None,
        TRIGGERED_IGNORE_CAST_IN_PROGRESS,
        None,
    ));
}

/// `198_063` - Burning Determination (`spell_mage.cpp:347-363`).
fn handle_burning_determination(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckProc {
        return;
    }
    if ctx.proc_spell_id == 0 {
        ctx.allow_proc = false;
        return;
    }
    let matched = if ctx.amount > 0 {
        (ctx.amount.unsigned_abs() & MECHANIC_MASK_INTERRUPT_OR_SILENCE) != 0
    } else {
        is_known_interrupt_or_silence_spell(ctx.proc_spell_id)
    };
    if !matched {
        ctx.allow_proc = false;
    }
}

/// `86_949` - Cauterize `SpellScript` half (`spell_mage.cpp:365-377`).
fn handle_cauterize(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook == SpellHookKindLikeCpp::EffectLaunch && ctx.effect_index == 2 {
        ctx.prevent_hit_default_effect();
    }
}

/// `86_949` - Cauterize `AuraScript` half (`spell_mage.cpp:379-414`).
fn handle_cauterize_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectAbsorb || ctx.effect_index != 0 {
        return;
    }
    let damage_u64 = u64::from(ctx.absorb_damage);
    let overkill_limit = ctx.owner.max_health.saturating_mul(2);
    if ctx.absorb_damage == 0
        || damage_u64 < ctx.owner.health
        || damage_u64 > overkill_limit
        || ctx.owner.has_aura(SPELL_MAGE_CAUTERIZED)
    {
        ctx.prevent_default_action();
        return;
    }
    ctx.absorbed_amount = ctx.absorb_damage;
    let owner_guid = ctx.owner.guid;
    let heal_pct = if (1..=100).contains(&ctx.amount) {
        ctx.amount
    } else {
        CAUTERIZE_DEFAULT_HEAL_PCT
    };
    let target_hp = count_pct_from_max_health_u64(ctx.owner.max_health, heal_pct);
    let delta = i64::try_from(i128::from(target_hp) - i128::from(ctx.owner.health)).unwrap_or(0);
    if delta != 0 {
        ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
            target: owner_guid,
            delta,
        });
    }
    for triggered_spell in [
        SPELL_MAGE_CAUTERIZE_SPEED,
        SPELL_MAGE_CAUTERIZE_DOT,
        SPELL_MAGE_CAUTERIZED,
    ] {
        ctx.push_action(cast_triggered(owner_guid, owner_guid, triggered_spell));
    }
}

/// `235_219` - Cold Snap (`spell_mage.cpp:416-443`).
fn handle_cold_snap(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    for spell_id in COLD_SNAP_SPELLS_TO_RESET {
        ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
            target: caster_guid,
            spell_id,
        });
    }
    // Restores charge / clears cooldown on `SPELL_MAGE_FROST_NOVA` (`122`).
    ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
        target: caster_guid,
        spell_id: SPELL_MAGE_FROST_NOVA,
    });
}

/// `153_595` - Comet Storm (launch) (`spell_mage.cpp:445-488`).
fn handle_comet_storm(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let Some(dest) = ctx
        .hit_dest
        .or(ctx.expl_dest)
        .or_else(|| ctx.target.as_ref().map(|t| (t.x, t.y, t.z)))
    else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    let delay_ms =
        rand::thread_rng().gen_range(COMET_STORM_MIN_DELAY_MS..=COMET_STORM_MAX_DELAY_MS);
    ctx.schedule_delayed(
        caster_guid,
        delay_ms,
        DelayedScriptEventLikeCpp::CometStorm {
            caster_guid,
            target_guid: ObjectGuid::EMPTY,
            dest,
            remaining_comets: COMET_STORM_TOTAL_COMETS,
            interval_ms: delay_ms,
            spell_id: SPELL_MAGE_COMET_STORM_VISUAL,
        },
    );
}

/// `228_601` - Comet Storm (damage) (`spell_mage.cpp:490-508`).
fn handle_comet_storm_damage(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let Some(dest) = ctx.hit_dest.or(ctx.expl_dest) else {
        return;
    };
    ctx.push_action(cast_with_dest_flags(
        ctx.caster.guid,
        ObjectGuid::EMPTY,
        SPELL_MAGE_COMET_STORM_DAMAGE,
        Some(dest),
        TRIGGERED_IGNORE_CAST_IN_PROGRESS,
        None,
    ));
}

/// `120` - Cone of Cold (`spell_mage.cpp:510-527`).
fn handle_cone_of_cold(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
        return;
    };
    ctx.cast_triggered(ctx.caster.guid, target_guid, SPELL_MAGE_CONE_OF_COLD_SLOW);
}

/// `190_336` - Conjure Refreshment (`spell_mage.cpp:529-557`).
fn handle_conjure_refreshment(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    let in_group =
        (ctx.state.flag_bits & CONJURE_REFRESHMENT_IN_GROUP_FLAG) != 0 || ctx.target_list.len() > 1;
    let spell_id = if in_group {
        SPELL_MAGE_CONJURE_REFRESHMENT_TABLE
    } else {
        SPELL_MAGE_CONJURE_REFRESHMENT
    };
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

/// `410_939` - Ethereal Blink (`spell_mage.cpp:559-581`).
///
/// Stores the pre-blink origin position in `AuraScriptRuntimeStateLikeCpp` so
/// `spell_mage_ethereal_blink_triggered` (`410_941`) can validate the path.
fn handle_ethereal_blink(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let owner_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 1 => {
            ctx.prevent_default_action();
            let src_pos = [ctx.owner.x, ctx.owner.y, ctx.owner.z, ctx.owner.o];
            let dst = ctx
                .target
                .as_ref()
                .map_or((ctx.owner.x, ctx.owner.y, ctx.owner.z), |t| (t.x, t.y, t.z));
            with_aura_script_state_mut_like_cpp(
                owner_guid,
                SPELL_MAGE_ETHEREAL_BLINK,
                owner_guid,
                |st| {
                    st.f32_slots = src_pos;
                    st.flag_bits = ETHEREAL_BLINK_SRC_SET_FLAG;
                },
            );
            ctx.push_action(cast_with_dest_flags(
                owner_guid,
                ObjectGuid::EMPTY,
                SPELL_MAGE_ETHEREAL_BLINK_TRIGGERED,
                Some(dst),
                TRIGGERED_FULL_MASK_LIKE_CPP,
                Some(ctx.spell_id),
            ));
        }
        AuraHookKindLikeCpp::AfterEffectRemove if ctx.effect_index == 1 => {
            cleanup_aura_state_like_cpp(owner_guid, SPELL_MAGE_ETHEREAL_BLINK, owner_guid);
        }
        _ => {}
    }
}
