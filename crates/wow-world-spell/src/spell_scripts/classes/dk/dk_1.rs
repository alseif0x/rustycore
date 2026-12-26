// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Death Knight `SpellScript` + `AuraScript` implementations (part 1 of 2):
//! `spell_dk_advantage_t10_4p` through `spell_dk_festering_strike`
//! (14 C++ classes / 13 `ScriptName` registrations from `spell_dk.cpp`).

use rand::Rng;
use wow_constants::SpellCastResult;
use wow_constants::character::CLASS_DEATH_KNIGHT_LIKE_CPP;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp, with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    SPELL_DK_BLOOD_PLAGUE, calculate_pct_i32, cast_triggered_simple, count_pct_from_max_health_i32,
    effective_self_caster,
};

// C++ `enum DeathKnightSpells` (`spell_dk.cpp:35-82`) & `enum Misc` (`spell_dk.cpp:84-87`).
const SPELL_DK_ARMY_FLESH_BEAST_TRANSFORM: u32 = 127_533;
const SPELL_DK_ARMY_GEIST_TRANSFORM: u32 = 127_534;
const SPELL_DK_ARMY_NORTHREND_SKELETON_TRANSFORM: u32 = 127_528;
const SPELL_DK_ARMY_SKELETON_TRANSFORM: u32 = 127_527;
const SPELL_DK_ARMY_SPIKED_GHOUL_TRANSFORM: u32 = 127_525;
const SPELL_DK_ARMY_SUPER_ZOMBIE_TRANSFORM: u32 = 127_526;
const SPELL_DK_BLOOD: u32 = 137_008;
const SPELL_DK_BLOOD_SHIELD_ABSORB: u32 = 77_535;
const SPELL_DK_BLOOD_SHIELD_MASTERY: u32 = 77_513;
const SPELL_DK_DEATH_AND_DECAY_DAMAGE: u32 = 52_212;
const SPELL_DK_DEATH_COIL_DAMAGE: u32 = 47_632;
const SPELL_DK_DEATH_GRIP_DUMMY: u32 = 243_912;
const SPELL_DK_DEATH_GRIP_JUMP: u32 = 49_575;
const SPELL_DK_DEATH_GRIP_TAUNT: u32 = 51_399;
const SPELL_DK_DEATH_STRIKE_ENABLER: u32 = 89_832;
const SPELL_DK_DEATH_STRIKE_HEAL: u32 = 45_470;
const SPELL_DK_DEATH_STRIKE_OFFHAND: u32 = 66_188;
const SPELL_DK_FESTERING_WOUND: u32 = 194_310;
const SPELL_DK_FROST: u32 = 137_006;
const SPELL_DK_GLYPH_OF_FOUL_MENAGERIE: u32 = 58_642;
const SPELL_DK_RECENTLY_USED_DEATH_STRIKE: u32 = 180_612;
const SPELL_DK_RUNIC_POWER_ENERGIZE: u32 = 49_088;
const SPELL_DK_TIGHTENING_GRASP: u32 = 206_970;
const SPELL_DK_TIGHTENING_GRASP_SLOW: u32 = 143_375;
const SPELL_DK_UNHOLY: u32 = 137_007;
const SPELL_DK_UNHOLY_VIGOR: u32 = 196_263;
const SPELL_DK_VOLATILE_SHIELDING: u32 = 207_188;
const SPELL_DK_VOLATILE_SHIELDING_DAMAGE: u32 = 207_194;

const NPC_DK_DANCING_RUNE_WEAPON: u32 = 27_893;

/// C++ `SPELL_CUSTOM_ERROR_MUST_BE_DEATH_KNIGHT` (`SharedDefines.h:1830`).
const SPELL_CUSTOM_ERROR_MUST_BE_DEATH_KNIGHT: u32 = 33;

/// 3.4.3 `48707` `EFFECT_1` max-health absorb cap percentage (`50%`).
const AMS_ABSORB_MAX_HEALTH_PCT: i32 = 50;
/// `207188` `EFFECT_1` Volatile Shielding detonation percentage (`100%`).
const VOLATILE_SHIELDING_DAMAGE_PCT: i32 = 100;
/// `48743` `EFFECT_2` Death Pact heal-absorb percentage fallback (`30%`).
const DEFAULT_DEATH_PACT_HEAL_ABSORB_PCT: i32 = 30;
/// `49998` `EFFECT_1` Death Strike damage-taken heal percentage (`25%`).
const DEATH_STRIKE_DAMAGE_HEAL_PCT: i32 = 25;
/// `49998` `EFFECT_2` Death Strike minimum max-health heal percentage (`7%`).
const DEATH_STRIKE_MIN_HEALTH_PCT: i32 = 7;
/// `77513` `EFFECT_0` Mastery: Blood Shield default absorb percentage (`50%`).
const DEFAULT_BLOOD_SHIELD_MASTERY_PCT: i32 = 50;
/// Rolling damage-taken window in seconds for `89832` (`LAST_SECONDS = 5`).
const DEATH_STRIKE_WINDOW_SECONDS: usize = 5;
/// Scratch guard bit preventing duplicate `EffectLaunch` execution in one cast.
const DEATH_STRIKE_LAUNCH_HANDLED_BIT: u32 = 0x0001;
/// Scratch flag bit denoting jumping/falling caster state for `Death Grip`.
const DEATH_GRIP_FALLING_OR_JUMPING_BIT: u32 = 0x0001;

const ARMY_TRANSFORMS: [u32; 6] = [
    SPELL_DK_ARMY_FLESH_BEAST_TRANSFORM,
    SPELL_DK_ARMY_GEIST_TRANSFORM,
    SPELL_DK_ARMY_NORTHREND_SKELETON_TRANSFORM,
    SPELL_DK_ARMY_SKELETON_TRANSFORM,
    SPELL_DK_ARMY_SPIKED_GHOUL_TRANSFORM,
    SPELL_DK_ARMY_SUPER_ZOMBIE_TRANSFORM,
];

fn cast_triggered_with_bp0(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    bp0: i32,
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [Some(bp0), None, None],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    register_auras_and_combat_a(reg);
    register_death_spells(reg);
}

fn register_auras_and_combat_a(reg: &mut SpellScriptRegistryLikeCpp) {
    reg.register_aura_script(
        "spell_dk_advantage_t10_4p",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::DoCheckProc], handle_advantage_t10_4p),
    );
    reg.register_aura_script(
        "spell_dk_anti_magic_shell",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::DoEffectCalcAmount,
                AuraHookKindLikeCpp::OnEffectAbsorb,
                AuraHookKindLikeCpp::AfterEffectAbsorb,
                AuraHookKindLikeCpp::AfterEffectRemove,
            ],
            handle_anti_magic_shell,
        ),
    );
    reg.register_spell_script(
        "spell_dk_army_transform",
        SpellScriptHandlerLikeCpp::new(
            &[
                SpellHookKindLikeCpp::CheckCast,
                SpellHookKindLikeCpp::EffectHitTarget,
            ],
            handle_army_transform,
        ),
    );
    reg.register_spell_script(
        "spell_dk_blood_boil",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnHit], handle_blood_boil),
    );
    reg.register_aura_script(
        "spell_dk_dancing_rune_weapon",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectProc],
            handle_dancing_rune_weapon,
        ),
    );
    reg.register_spell_and_aura_script(
        "spell_dk_death_and_decay",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnCast], handle_death_and_decay),
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectPeriodic],
            handle_death_and_decay_aura,
        ),
    );
}

fn register_death_spells(reg: &mut SpellScriptRegistryLikeCpp) {
    reg.register_spell_script(
        "spell_dk_death_coil",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::EffectHitTarget], handle_death_coil),
    );
    reg.register_spell_script(
        "spell_dk_death_gate",
        SpellScriptHandlerLikeCpp::new(
            &[
                SpellHookKindLikeCpp::CheckCast,
                SpellHookKindLikeCpp::EffectHitTarget,
            ],
            handle_death_gate,
        ),
    );
    reg.register_spell_script(
        "spell_dk_death_grip_initial",
        SpellScriptHandlerLikeCpp::new(
            &[
                SpellHookKindLikeCpp::CheckCast,
                SpellHookKindLikeCpp::EffectHitTarget,
            ],
            handle_death_grip_initial,
        ),
    );
    reg.register_aura_script(
        "spell_dk_death_pact",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::DoEffectCalcAmount],
            handle_death_pact,
        ),
    );
    reg.register_spell_script(
        "spell_dk_death_strike",
        SpellScriptHandlerLikeCpp::new(
            &[
                SpellHookKindLikeCpp::EffectLaunch,
                SpellHookKindLikeCpp::AfterCast,
            ],
            handle_death_strike,
        ),
    );
    reg.register_aura_script(
        "spell_dk_death_strike_enabler",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::DoCheckProc,
                AuraHookKindLikeCpp::OnEffectProc,
                AuraHookKindLikeCpp::DoEffectCalcAmount,
                AuraHookKindLikeCpp::OnEffectUpdatePeriodic,
                AuraHookKindLikeCpp::AfterEffectRemove,
            ],
            handle_death_strike_enabler,
        ),
    );
    reg.register_spell_script(
        "spell_dk_festering_strike",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_festering_strike,
        ),
    );
}

/// 70656 - Advantage (T10 4P Melee Bonus) (`spell_dk.cpp:90-116`).
fn handle_advantage_t10_4p(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckProc {
        return;
    }
    if !ctx.owner.is_player || ctx.owner.class_id != CLASS_DEATH_KNIGHT_LIKE_CPP {
        ctx.allow_proc = false;
    }
}

/// 48707 - Anti-Magic Shell (`spell_dk.cpp:119-181`).
///
/// Runtime state layout in `AuraScriptRuntimeStateLikeCpp::i32_slots`:
/// - `i32_slots[0]`: `absorbPct`
/// - `i32_slots[1]`: `maxHealth` captured on apply
/// - `i32_slots[2]`: cumulative `absorbedAmount`
fn handle_anti_magic_shell(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::DoEffectCalcAmount => {
            let max_health_i32 = i32::try_from(ctx.owner.max_health).unwrap_or(i32::MAX);
            ctx.amount =
                count_pct_from_max_health_i32(ctx.owner.max_health, AMS_ABSORB_MAX_HEALTH_PCT);
            with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
                st.i32_slots[0] = AMS_ABSORB_MAX_HEALTH_PCT;
                st.i32_slots[1] = max_health_i32;
                st.i32_slots[2] = 0;
            });
        }
        AuraHookKindLikeCpp::OnEffectAbsorb => {
            let available = u32::try_from(ctx.amount.max(0)).unwrap_or(0);
            ctx.absorbed_amount = ctx.absorb_damage.min(available);
        }
        AuraHookKindLikeCpp::AfterEffectAbsorb => {
            let absorbed = if ctx.absorbed_amount > 0 {
                ctx.absorbed_amount
            } else {
                ctx.absorb_damage
            };
            if absorbed == 0 {
                return;
            }
            let absorbed_i32 = i32::try_from(absorbed).unwrap_or(i32::MAX);
            let owner_max_hp = i32::try_from(ctx.owner.max_health).unwrap_or(i32::MAX);
            let max_health = with_aura_script_state_mut_like_cpp(
                ctx.owner.guid,
                ctx.spell_id,
                caster_key,
                |st| {
                    if st.i32_slots[1] <= 0 {
                        st.i32_slots[1] = owner_max_hp;
                    }
                    st.i32_slots[2] = st.i32_slots[2].saturating_add(absorbed_i32);
                    st.i32_slots[1]
                },
            );
            if !ctx.owner.has_aura(SPELL_DK_VOLATILE_SHIELDING) && max_health > 0 {
                // C++ `CalculatePct(absorbAmount, 2 * absorbAmount * 100 / maxHealth)`.
                let max_hp_u64 = u64::from(max_health.unsigned_abs());
                let absorbed_u64 = u64::from(absorbed);
                let rp_pct = 2u64.saturating_mul(absorbed_u64).saturating_mul(100) / max_hp_u64;
                let rp_bp0 =
                    i32::try_from(absorbed_u64.saturating_mul(rp_pct) / 100).unwrap_or(i32::MAX);
                ctx.push_action(cast_triggered_with_bp0(
                    ctx.owner.guid,
                    ctx.owner.guid,
                    SPELL_DK_RUNIC_POWER_ENERGIZE,
                    rp_bp0,
                    Some(ctx.spell_id),
                ));
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let absorbed_total =
                get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key)
                    .map_or(0, |st| st.i32_slots[2]);
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key);
            if ctx.owner.has_aura(SPELL_DK_VOLATILE_SHIELDING) && absorbed_total > 0 {
                let dmg = calculate_pct_i32(absorbed_total, VOLATILE_SHIELDING_DAMAGE_PCT);
                ctx.push_action(cast_triggered_with_bp0(
                    ctx.owner.guid,
                    ObjectGuid::EMPTY,
                    SPELL_DK_VOLATILE_SHIELDING_DAMAGE,
                    dmg,
                    Some(SPELL_DK_VOLATILE_SHIELDING),
                ));
            }
        }
        _ => {}
    }
}

/// 127517 - Army Transform (`spell_dk.cpp:195-226`).
fn handle_army_transform(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    // C++ `Load()` returns `GetCaster()->IsGuardian()`.
    if !ctx.caster.is_creature && !ctx.caster.guid.is_creature_or_pet() {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let owner_has_glyph = ctx
                .target
                .as_ref()
                .is_some_and(|owner| owner.has_aura(SPELL_DK_GLYPH_OF_FOUL_MENAGERIE))
                || ctx.caster.has_aura(SPELL_DK_GLYPH_OF_FOUL_MENAGERIE);
            if !owner_has_glyph {
                ctx.reject_cast(SpellCastResult::SpellUnavailable as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 0 => {
            let idx = rand::thread_rng().gen_range(0..ARMY_TRANSFORMS.len());
            let transform_spell = ARMY_TRANSFORMS[idx];
            ctx.cast_triggered(ctx.caster.guid, ctx.caster.guid, transform_spell);
        }
        _ => {}
    }
}

/// 50842 - Blood Boil (`spell_dk.cpp:229-245`).
fn handle_blood_boil(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnHit {
        return;
    }
    if let Some(target) = ctx.target.as_ref()
        && !target.guid.is_empty()
    {
        ctx.cast_triggered(ctx.caster.guid, target.guid, SPELL_DK_BLOOD_PLAGUE);
    }
}

/// 49028 - Dancing Rune Weapon (`spell_dk.cpp:249-298`).
fn handle_dancing_rune_weapon(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 1 {
        return;
    }
    ctx.prevent_default_action();
    if ctx.proc_spell_id == 0 || ctx.proc_damage == 0 {
        return;
    }
    let has_drw = ctx.owner.entry == NPC_DK_DANCING_RUNE_WEAPON
        || ctx.owner.pet_guid.is_some_and(|g| {
            !g.is_empty() && (g.entry() == 0 || g.entry() == NPC_DK_DANCING_RUNE_WEAPON)
        });
    if !has_drw {
        return;
    }
    let Some(victim_guid) = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let half_damage = i64::from(ctx.proc_damage / 2);
    if half_damage <= 0 {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
        target: victim_guid,
        delta: -half_damage,
    });
}

/// 43265 - Death and Decay `SpellScript` half (`spell_dk.cpp:301-319`).
fn handle_death_and_decay(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnCast {
        return;
    }
    if ctx.caster.has_aura(SPELL_DK_TIGHTENING_GRASP)
        && let Some(dest) = ctx.expl_dest.or(ctx.hit_dest)
    {
        ctx.push_action(cast_triggered_simple(
            ctx.caster.guid,
            ObjectGuid::EMPTY,
            SPELL_DK_TIGHTENING_GRASP_SLOW,
            Some(dest),
            TRIGGERED_FULL_MASK_LIKE_CPP,
            None,
        ));
    }
}

/// 43265 - Death and Decay `AuraScript` half (`spell_dk.cpp:322-334`).
fn handle_death_and_decay_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 2 {
        return;
    }
    if !ctx.caster_guid.is_empty() {
        ctx.push_action(cast_triggered_simple(
            ctx.caster_guid,
            ctx.owner.guid,
            SPELL_DK_DEATH_AND_DECAY_DAMAGE,
            None,
            TRIGGERED_FULL_MASK_LIKE_CPP,
            Some(ctx.spell_id),
        ));
    }
}

/// 47541 - Death Coil (`spell_dk.cpp:337-356`).
fn handle_death_coil(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if let Some(target) = ctx.target.as_ref()
        && !target.guid.is_empty()
    {
        ctx.cast_triggered(ctx.caster.guid, target.guid, SPELL_DK_DEATH_COIL_DAMAGE);
    }
    if ctx.caster.has_aura(SPELL_DK_UNHOLY) {
        ctx.push_action(cast_triggered_simple(
            ctx.caster.guid,
            ctx.caster.guid,
            SPELL_DK_UNHOLY_VIGOR,
            None,
            TRIGGERED_FULL_MASK_LIKE_CPP,
            Some(SPELL_DK_UNHOLY),
        ));
    }
}

/// 52751 - Death Gate (`spell_dk.cpp:359-384`).
fn handle_death_gate(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            if ctx.caster.class_id != CLASS_DEATH_KNIGHT_LIKE_CPP {
                ctx.set_custom_cast_result_message(SPELL_CUSTOM_ERROR_MUST_BE_DEATH_KNIGHT);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 0 => {
            ctx.prevent_hit_default_effect();
            if let Some(target) = ctx.target.as_ref()
                && !target.guid.is_empty()
                && let Ok(tele_spell_id) = u32::try_from(ctx.effect_value)
                && tele_spell_id != 0
            {
                ctx.push_action(cast_triggered_simple(
                    target.guid,
                    target.guid,
                    tele_spell_id,
                    None,
                    0,
                    None,
                ));
            }
        }
        _ => {}
    }
}

/// 49576 - Death Grip Initial (`spell_dk.cpp:387-423`).
fn handle_death_grip_initial(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            // `UnitScriptSnapshotLikeCpp` does not yet carry movement/jumping flags;
            // callers/tests that know the caster is jumping or falling signal it via
            // `DEATH_GRIP_FALLING_OR_JUMPING_BIT` in `ctx.state.flag_bits`.
            if (ctx.state.flag_bits & DEATH_GRIP_FALLING_OR_JUMPING_BIT) != 0 {
                ctx.reject_cast(SpellCastResult::Moving as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 0 => {
            if let Some(target) = ctx.target.as_ref()
                && !target.guid.is_empty()
            {
                let target_guid = target.guid;
                ctx.cast_triggered(ctx.caster.guid, target_guid, SPELL_DK_DEATH_GRIP_DUMMY);
                ctx.cast_triggered(target_guid, ctx.caster.guid, SPELL_DK_DEATH_GRIP_JUMP);
                if ctx.caster.has_aura(SPELL_DK_BLOOD) {
                    ctx.cast_triggered(ctx.caster.guid, target_guid, SPELL_DK_DEATH_GRIP_TAUNT);
                }
            }
        }
        _ => {}
    }
}

/// 48743 - Death Pact (`spell_dk.cpp:426-443`).
fn handle_death_pact(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 1 {
        return;
    }
    if ctx.caster_guid.is_empty() && ctx.owner.guid.is_empty() {
        return;
    }
    let pct = if ctx.amount > 0 && ctx.amount <= 100 {
        ctx.amount
    } else {
        DEFAULT_DEATH_PACT_HEAL_ABSORB_PCT
    };
    ctx.amount = count_pct_from_max_health_i32(ctx.owner.max_health, pct);
}

fn death_strike_enabler_damage_sum(owner_guid: ObjectGuid, caster_guid: ObjectGuid) -> i32 {
    get_aura_script_state_like_cpp(owner_guid, SPELL_DK_DEATH_STRIKE_ENABLER, caster_guid).map_or(
        0,
        |st| {
            st.i32_slots[..DEATH_STRIKE_WINDOW_SECONDS]
                .iter()
                .copied()
                .fold(0i32, i32::saturating_add)
        },
    )
}

/// 49998 - Death Strike (`spell_dk.cpp:446-494`).
fn handle_death_strike(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::EffectLaunch => {
            if ctx.effect_index > 1 || (ctx.state.flag_bits & DEATH_STRIKE_LAUNCH_HANDLED_BIT) != 0
            {
                return;
            }
            ctx.state.flag_bits |= DEATH_STRIKE_LAUNCH_HANDLED_BIT;
            let caster_guid = ctx.caster.guid;
            let enabler_state = get_aura_script_state_like_cpp(
                caster_guid,
                SPELL_DK_DEATH_STRIKE_ENABLER,
                caster_guid,
            );
            if !ctx.caster.has_aura(SPELL_DK_DEATH_STRIKE_ENABLER) && enabler_state.is_none() {
                return;
            }
            let damage_taken_5s = death_strike_enabler_damage_sum(caster_guid, caster_guid);
            let damage_heal_pct = if ctx.effect_value > 0 {
                ctx.effect_value
            } else {
                DEATH_STRIKE_DAMAGE_HEAL_PCT
            };
            let heal_from_damage = calculate_pct_i32(damage_taken_5s, damage_heal_pct);
            let min_heal =
                count_pct_from_max_health_i32(ctx.caster.max_health, DEATH_STRIKE_MIN_HEALTH_PCT);
            let heal = heal_from_damage.max(min_heal);

            ctx.push_action(cast_triggered_with_bp0(
                caster_guid,
                caster_guid,
                SPELL_DK_DEATH_STRIKE_HEAL,
                heal,
                None,
            ));

            if ctx.caster.has_aura(SPELL_DK_BLOOD_SHIELD_MASTERY) {
                let shield_amount = calculate_pct_i32(heal, DEFAULT_BLOOD_SHIELD_MASTERY_PCT);
                ctx.push_action(cast_triggered_with_bp0(
                    caster_guid,
                    caster_guid,
                    SPELL_DK_BLOOD_SHIELD_ABSORB,
                    shield_amount,
                    Some(SPELL_DK_BLOOD_SHIELD_MASTERY),
                ));
            }

            if ctx.caster.has_aura(SPELL_DK_FROST)
                && let Some(target) = ctx.target.as_ref()
                && !target.guid.is_empty()
            {
                ctx.cast_triggered(caster_guid, target.guid, SPELL_DK_DEATH_STRIKE_OFFHAND);
            }
        }
        SpellHookKindLikeCpp::AfterCast => {
            ctx.cast_triggered(
                ctx.caster.guid,
                ctx.caster.guid,
                SPELL_DK_RECENTLY_USED_DEATH_STRIKE,
            );
        }
        _ => {}
    }
}

/// 89832 - Death Strike Enabler (`spell_dk.cpp:497-535`).
///
/// Stores the 5-second rolling damage-taken ring in
/// `AuraScriptRuntimeStateLikeCpp::i32_slots[0..5]`.
fn handle_death_strike_enabler(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_damage == 0 {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            let dmg = i32::try_from(ctx.proc_damage).unwrap_or(i32::MAX);
            with_aura_script_state_mut_like_cpp(
                ctx.owner.guid,
                SPELL_DK_DEATH_STRIKE_ENABLER,
                caster_key,
                |st| {
                    st.i32_slots[0] = st.i32_slots[0].saturating_add(dmg);
                },
            );
        }
        AuraHookKindLikeCpp::OnEffectUpdatePeriodic if ctx.effect_index == 0 => {
            with_aura_script_state_mut_like_cpp(
                ctx.owner.guid,
                SPELL_DK_DEATH_STRIKE_ENABLER,
                caster_key,
                |st| {
                    for idx in (1..DEATH_STRIKE_WINDOW_SECONDS).rev() {
                        st.i32_slots[idx] = st.i32_slots[idx - 1];
                    }
                    st.i32_slots[0] = 0;
                },
            );
        }
        AuraHookKindLikeCpp::DoEffectCalcAmount if ctx.effect_index == 0 => {
            ctx.can_be_recalculated = true;
            ctx.amount = death_strike_enabler_damage_sum(ctx.owner.guid, caster_key);
        }
        AuraHookKindLikeCpp::AfterEffectRemove if ctx.effect_index == 0 => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, SPELL_DK_DEATH_STRIKE_ENABLER, caster_key);
        }
        _ => {}
    }
}

/// 85948 - Festering Strike (`spell_dk.cpp:538-554`).
fn handle_festering_strike(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let Some(target) = ctx.target.as_ref() else {
        return;
    };
    if target.guid.is_empty() {
        return;
    }
    let target_guid = target.guid;
    let stacks = ctx.effect_value.max(1);
    ctx.cast_triggered(ctx.caster.guid, target_guid, SPELL_DK_FESTERING_WOUND);
    if stacks > 1 {
        ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
            target: target_guid,
            spell_id: SPELL_DK_FESTERING_WOUND,
            caster_filter: Some(ctx.caster.guid),
            delta: stacks - 1,
        });
    }
}
