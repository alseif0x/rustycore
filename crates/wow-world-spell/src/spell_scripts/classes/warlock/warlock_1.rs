// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Warlock `SpellScript` + `AuraScript` ports part 1 (`spell_warlock.cpp:81-555`):
//! `banish` through `seduction` (`17` `ScriptName`s, `18` C++ classes).

use rand::Rng;
use wow_data::spell::aura_types;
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
    AURA_REMOVE_BY_DEATH, AURA_REMOVE_BY_DEFAULT, PET_ENTRY_INCUBUS, PET_ENTRY_SUCCUBUS,
    PET_SUMMONING_DISORIENTATION, SPELL_CUSTOM_ERROR_YOU_DONT_HAVE_ENOUGH_HEALTH,
    SPELL_DISMISS_PET, SPELL_PRIEST_SHADOW_WORD_DEATH, SPELL_WARLOCK_CREATE_HEALTHSTONE,
    SPELL_WARLOCK_DEMONIC_CIRCLE_ALLOW_CAST, SPELL_WARLOCK_DEMONIC_CIRCLE_SUMMON,
    SPELL_WARLOCK_DEVOUR_MAGIC_HEAL, SPELL_WARLOCK_DRAIN_SOUL_ENERGIZE,
    SPELL_WARLOCK_GLYPH_OF_DEMON_TRAINING, SPELL_WARLOCK_GLYPH_OF_SUCCUBUS,
    SPELL_WARLOCK_IMMOLATE_PERIODIC, SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_BUFF_R1,
    SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_BUFF_R2, SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_R1,
    SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_R2, SPELL_WARLOCK_INCUBUS_PACT,
    SPELL_WARLOCK_SUCCUBUS_PACT, calculate_pct_i32, calculate_pct_u32, count_pct_from_u64_int,
    emit_aura_triggered_cast,
};

/// Default `EFFECT_1` periodic health cost (%) of Burning Rush (`111_400`).
const BURNING_RUSH_HEALTH_COST_PCT: f64 = 4.0;
/// Base player spell crit chance (%) used when Chaos Bolt `f32_slots[0]` is unset.
const BASE_WARLOCK_SPELL_CRIT_PCT: f64 = 5.0;
/// Dark Pact (`108_416`) `EFFECT_1`: sacrifices `20%` of current health.
const DARK_PACT_SACRIFICE_HEALTH_PCT: i32 = 20;
/// Dark Pact (`108_416`) `EFFECT_2`: shields for `250%` of sacrificed health.
const DARK_PACT_SHIELD_MULTIPLIER_PCT: f64 = 250.0;
/// Demonic Circle: Teleport (`48_020`) max range in yards.
const DEMONIC_CIRCLE_TELEPORT_MAX_RANGE: f32 = 40.0;
/// Runtime-state flag bit marking an active summoned Demonic Circle.
const DEMONIC_CIRCLE_ACTIVE_FLAG: u32 = 0x1;
/// `AuraRemoveMode` sentinel indicating an aura reapply (keeps `GameObject` alive).
const AURA_REMOVE_MODE_REAPPLY: u8 = 0x80;
/// Default `EFFECT_1` heal percentage for Haunt (`48_181`).
const HAUNT_HEAL_PCT_DEFAULT: f64 = 100.0;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as AHk;
    use AuraScriptHandlerLikeCpp as AuraH;
    use SpellHookKindLikeCpp as SHk;
    use SpellScriptHandlerLikeCpp as SpellH;

    reg.register_spell_script(
        "spell_warl_banish",
        SpellH::new(&[SHk::BeforeHit], banish_spell),
    );
    reg.register_spell_and_aura_script(
        "spell_warl_burning_rush",
        SpellH::new(&[SHk::CheckCast], burning_rush_spell),
        AuraH::new(&[AHk::OnEffectPeriodic], burning_rush_aura),
    );
    reg.register_spell_script(
        "spell_warl_chaos_bolt",
        SpellH::new(&[SHk::CalcDamage, SHk::CalcCritChance], chaos_bolt_spell),
    );
    reg.register_aura_script(
        "spell_warl_chaotic_energies",
        AuraH::new(&[AHk::OnEffectAbsorb], chaotic_energies_aura),
    );
    reg.register_spell_script(
        "spell_warl_create_healthstone",
        SpellH::new(&[SHk::EffectHitTarget], create_healthstone_spell),
    );
    reg.register_aura_script(
        "spell_warl_dark_pact",
        AuraH::new(&[AHk::DoEffectCalcAmount], dark_pact_aura),
    );
    reg.register_aura_script(
        "spell_warl_demonic_circle_summon",
        AuraH::new(
            &[
                AHk::OnEffectApply,
                AHk::OnEffectRemove,
                AHk::OnEffectPeriodic,
            ],
            demonic_circle_summon_aura,
        ),
    );
    reg.register_aura_script(
        "spell_warl_demonic_circle_teleport",
        AuraH::new(&[AHk::OnEffectApply], demonic_circle_teleport_aura),
    );
    reg.register_spell_script(
        "spell_warl_devour_magic",
        SpellH::new(&[SHk::EffectSuccessfulDispel], devour_magic_spell),
    );
    reg.register_aura_script(
        "spell_warl_drain_soul",
        AuraH::new(&[AHk::AfterEffectRemove], drain_soul_aura),
    );
    reg.register_spell_script(
        "spell_warl_haunt",
        SpellH::new(&[SHk::EffectHitTarget, SHk::AfterHit], haunt_spell),
    );
    reg.register_aura_script(
        "spell_warl_health_funnel",
        AuraH::new(
            &[
                AHk::OnEffectApply,
                AHk::OnEffectRemove,
                AHk::OnEffectPeriodic,
            ],
            health_funnel_aura,
        ),
    );
    reg.register_spell_script(
        "spell_warl_healthstone_heal",
        SpellH::new(&[SHk::CalcHealing, SHk::OnHit], healthstone_heal_spell),
    );
    reg.register_spell_script(
        "spell_warl_immolate",
        SpellH::new(&[SHk::EffectHitTarget], immolate_spell),
    );
    reg.register_spell_script(
        "spell_warl_random_sayaad",
        SpellH::new(&[SHk::EffectHit], random_sayaad_spell),
    );
    reg.register_spell_script(
        "spell_warl_sayaad_precast_disorientation",
        SpellH::new(&[SHk::BeforeCast], sayaad_precast_disorientation_spell),
    );
    reg.register_spell_script(
        "spell_warl_seduction",
        SpellH::new(&[SHk::EffectHitTarget], seduction_spell),
    );
}

/// `710` — Banish (`spell_warl_banish`, `spell_warlock.cpp:81-105`).
/// Re-casting Banish onto an already-banished target cancels the caster's aura.
fn banish_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::BeforeHit {
        return;
    }
    let Some(target) = &ctx.target else {
        return;
    };
    if !target.has_aura(ctx.spell_id) {
        return;
    }
    let target_guid = target.guid;
    ctx.prevent_hit_aura();
    ctx.prevent_hit_default_effect();
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: target_guid,
        spell_id: ctx.spell_id,
        caster_filter: Some(ctx.caster.guid),
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `111_400` — Burning Rush (`spell_warl_burning_rush`, `spell_warlock.cpp:107-132`).
fn burning_rush_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    let threshold_pct = if ctx.effect_value > 0 {
        f64::from(ctx.effect_value)
    } else {
        BURNING_RUSH_HEALTH_COST_PCT
    };
    if f64::from(ctx.caster.health_pct()) <= threshold_pct {
        ctx.set_custom_cast_result_message(SPELL_CUSTOM_ERROR_YOU_DONT_HAVE_ENOUGH_HEALTH);
    }
}

/// `111_400` — Burning Rush aura (`spell_warl_burning_rush_aura`, `spell_warlock.cpp:134-150`).
fn burning_rush_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 1 {
        return;
    }
    let threshold_pct = if ctx.amount > 0 {
        f64::from(ctx.amount)
    } else {
        BURNING_RUSH_HEALTH_COST_PCT
    };
    if f64::from(ctx.owner.health_pct()) <= threshold_pct {
        ctx.prevent_default_action();
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: ctx.owner.guid,
            spell_id: ctx.spell_id,
            caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// `116_858` — Chaos Bolt (`spell_warl_chaos_bolt`, `spell_warlock.cpp:152-175`).
/// Guaranteed `100%` critical strike; direct damage scales with caster's spell crit %.
fn chaos_bolt_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if !ctx.caster.is_player {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::CalcCritChance => {
            ctx.crit_chance_mod = 100.0;
        }
        SpellHookKindLikeCpp::CalcDamage => {
            if ctx.effect_index != 0 || ctx.hit_damage <= 0 {
                return;
            }
            let spell_crit_pct = if ctx.state.f32_slots[0] > 0.0 {
                f64::from(ctx.state.f32_slots[0])
            } else {
                BASE_WARLOCK_SPELL_CRIT_PCT
            };
            let bonus = calculate_pct_i32(ctx.hit_damage, spell_crit_pct);
            ctx.hit_damage = ctx.hit_damage.saturating_add(bonus);
        }
        _ => {}
    }
}

/// `77_220` — Mastery: Chaotic Energies (`spell_warl_chaotic_energies`, `spell_warlock.cpp:177-201`).
/// Reduces incoming damage by `s2/3%` plus a uniform random bonus up to `s2/3%`.
fn chaotic_energies_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectAbsorb || ctx.effect_index != 2 {
        return;
    }
    if ctx.amount <= 0 {
        ctx.prevent_default_action();
        return;
    }
    let base_reduction_pct = f64::from(ctx.amount) / 3.0;
    let extra_pct = rand::thread_rng().gen_range(0.0_f64..=base_reduction_pct);
    let total_pct = (base_reduction_pct + extra_pct).clamp(0.0, 100.0);
    ctx.absorbed_amount = calculate_pct_u32(ctx.absorb_damage, total_pct);
}

/// `6_201` — Create Healthstone (`spell_warl_create_healthstone`, `spell_warlock.cpp:203-225`).
fn create_healthstone_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || !ctx.caster.is_player
        || ctx.effect_index != 0
    {
        return;
    }
    ctx.cast_triggered(
        ctx.caster.guid,
        ctx.caster.guid,
        SPELL_WARLOCK_CREATE_HEALTHSTONE,
    );
}

/// `108_416` — Dark Pact (`spell_warl_dark_pact`, `spell_warlock.cpp:227-251`).
/// Sacrifices `20%` of current health to shield for `250%` of sacrificed health + `2.5 * SP`.
fn dark_pact_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 0 {
        return;
    }
    ctx.can_be_recalculated = false;
    if ctx.caster_guid.is_empty() {
        return;
    }
    let extra_amount = f64::from(ctx.owner.spell_power.max(0)) * 2.5;
    let sacrificed = count_pct_from_u64_int(ctx.owner.health, DARK_PACT_SACRIFICE_HEALTH_PCT);
    if sacrificed > 0 {
        ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
            target: ctx.caster_guid,
            delta: -i64::from(sacrificed),
        });
    }
    let shield_from_hp = calculate_pct_i32(sacrificed, DARK_PACT_SHIELD_MULTIPLIER_PCT);
    ctx.amount = shield_from_hp.saturating_add(extra_amount as i32);
}

/// `48_018` — Demonic Circle: Summon (`spell_warl_demonic_circle_summon`, `spell_warlock.cpp:253-290`).
fn demonic_circle_summon_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            with_aura_script_state_mut_like_cpp(
                ctx.owner.guid,
                SPELL_WARLOCK_DEMONIC_CIRCLE_SUMMON,
                ctx.owner.guid,
                |st| {
                    st.i32_slots[0] = i32::from(ctx.owner.map_id);
                    st.f32_slots = [ctx.owner.x, ctx.owner.y, ctx.owner.z, ctx.owner.o];
                    st.flag_bits = DEMONIC_CIRCLE_ACTIVE_FLAG;
                },
            );
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            if ctx.remove_mode != AURA_REMOVE_MODE_REAPPLY {
                let _ = cleanup_aura_state_like_cpp(
                    ctx.owner.guid,
                    SPELL_WARLOCK_DEMONIC_CIRCLE_SUMMON,
                    ctx.owner.guid,
                );
            }
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: ctx.owner.guid,
                spell_id: SPELL_WARLOCK_DEMONIC_CIRCLE_ALLOW_CAST,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            let Some(circle) = get_aura_script_state_like_cpp(
                ctx.owner.guid,
                SPELL_WARLOCK_DEMONIC_CIRCLE_SUMMON,
                ctx.owner.guid,
            ) else {
                return;
            };
            if (circle.flag_bits & DEMONIC_CIRCLE_ACTIVE_FLAG) == 0 {
                return;
            }
            let same_map = circle.i32_slots[0] == i32::from(ctx.owner.map_id);
            let in_range = same_map
                && ctx.owner.distance_3d(
                    circle.f32_slots[0],
                    circle.f32_slots[1],
                    circle.f32_slots[2],
                ) <= DEMONIC_CIRCLE_TELEPORT_MAX_RANGE;
            if in_range {
                if !ctx.owner.has_aura(SPELL_WARLOCK_DEMONIC_CIRCLE_ALLOW_CAST) {
                    emit_aura_triggered_cast(
                        ctx,
                        ctx.owner.guid,
                        ctx.owner.guid,
                        SPELL_WARLOCK_DEMONIC_CIRCLE_ALLOW_CAST,
                        None,
                        None,
                        None,
                    );
                }
            } else {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: ctx.owner.guid,
                    spell_id: SPELL_WARLOCK_DEMONIC_CIRCLE_ALLOW_CAST,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
        }
        _ => {}
    }
}

/// `48_020` — Demonic Circle: Teleport (`spell_warl_demonic_circle_teleport`, `spell_warlock.cpp:292-311`).
fn demonic_circle_teleport_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectApply || ctx.effect_index != 0 || !ctx.owner.is_player {
        return;
    }
    let Some(circle) = get_aura_script_state_like_cpp(
        ctx.owner.guid,
        SPELL_WARLOCK_DEMONIC_CIRCLE_SUMMON,
        ctx.owner.guid,
    ) else {
        return;
    };
    if (circle.flag_bits & DEMONIC_CIRCLE_ACTIVE_FLAG) == 0 {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::Teleport {
        target: ctx.owner.guid,
        map_id: circle.i32_slots[0] as u16,
        x: circle.f32_slots[0],
        y: circle.f32_slots[1],
        z: circle.f32_slots[2],
        o: circle.f32_slots[3],
    });
    for aura_type in [
        aura_types::SPELL_AURA_MOD_DECREASE_SPEED,
        aura_types::SPELL_AURA_MOD_ROOT,
        aura_types::SPELL_AURA_MOD_ROOT_2,
        aura_types::SPELL_AURA_MOD_ROOT_DISABLE_GRAVITY,
    ] {
        ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
            target: ctx.owner.guid,
            aura_type: aura_type as u16,
        });
    }
}

/// `67_518`, `19_505` — Devour Magic (`spell_warl_devour_magic`, `spell_warlock.cpp:313-341`).
/// Heals Felhunter (`19_658`) with `bp0 = EFFECT_1`, and heals owner if Glyph of Demon Training.
fn devour_magic_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectSuccessfulDispel || ctx.effect_index != 0 {
        return;
    }
    let bp0 = (ctx.effect_value > 0).then_some(ctx.effect_value);
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: ctx.caster.guid,
        target: ctx.caster.guid,
        spell_id: SPELL_WARLOCK_DEVOUR_MAGIC_HEAL,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [bp0, None, None],
        original_caster: ctx.original_caster_guid,
        triggering_aura_spell_id: None,
        cast_item_guid: ctx.cast_item_guid,
    });

    // Glyph of Felhunter (`SPELL_WARLOCK_GLYPH_OF_DEMON_TRAINING = 56_249`).
    let Some(owner_guid) = ctx
        .original_caster_guid
        .filter(|&g| !g.is_empty() && g != ctx.caster.guid)
    else {
        return;
    };
    if ctx.caster.has_aura(SPELL_WARLOCK_GLYPH_OF_DEMON_TRAINING) || (ctx.state.flag_bits & 1) != 0
    {
        ctx.push_action(ScriptActionLikeCpp::CastSpell {
            caster: owner_guid,
            target: owner_guid,
            spell_id: SPELL_WARLOCK_DEVOUR_MAGIC_HEAL,
            dest: None,
            triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
            bp: [bp0, None, None],
            original_caster: Some(owner_guid),
            triggering_aura_spell_id: None,
            cast_item_guid: None,
        });
    }
}

/// `198_590` — Drain Soul (`spell_warl_drain_soul`, `spell_warlock.cpp:343-364`).
/// Grants soul shard energize (`205_292`) to caster when target dies during Drain Soul.
fn drain_soul_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 0
        || ctx.remove_mode != AURA_REMOVE_BY_DEATH
        || ctx.caster_guid.is_empty()
    {
        return;
    }
    emit_aura_triggered_cast(
        ctx,
        ctx.caster_guid,
        ctx.caster_guid,
        SPELL_WARLOCK_DRAIN_SOUL_ENERGIZE,
        None,
        None,
        None,
    );
}

/// `48_181` — Haunt (`spell_warl_haunt`, `spell_warlock.cpp:366-380`).
/// Sets `EFFECT_1` heal-on-return amount to `CalculatePct(hit_damage, eff1_pct)`.
fn haunt_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index == 0 && ctx.hit_damage > 0 {
                ctx.state.i32_slots[0] = ctx.hit_damage;
            }
        }
        SpellHookKindLikeCpp::AfterHit => {
            let hit_damage = if ctx.hit_damage > 0 {
                ctx.hit_damage
            } else {
                ctx.state.i32_slots[0]
            };
            if hit_damage <= 0 {
                return;
            }
            let Some(target) = &ctx.target else {
                return;
            };
            let pct = if ctx.effect_value > 0 {
                f64::from(ctx.effect_value)
            } else {
                HAUNT_HEAL_PCT_DEFAULT
            };
            let heal_amount = calculate_pct_i32(hit_damage, pct);
            ctx.push_action(ScriptActionLikeCpp::ChangeAuraEffectAmount {
                target: target.guid,
                spell_id: ctx.spell_id,
                effect_index: 1,
                new_amount: heal_amount,
            });
        }
        _ => {}
    }
}

/// `755` — Health Funnel (`spell_warl_health_funnel`, `spell_warlock.cpp:382-429`).
fn health_funnel_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            if ctx.caster_guid.is_empty() {
                return;
            }
            let caster_snap = ctx.target.as_ref().unwrap_or(&ctx.owner);
            let buff_spell = if caster_snap.has_aura(SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_R2) {
                Some(SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_BUFF_R2)
            } else if caster_snap.has_aura(SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_R1) {
                Some(SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_BUFF_R1)
            } else {
                None
            };
            if let Some(buff_id) = buff_spell {
                emit_aura_triggered_cast(
                    ctx,
                    ctx.owner.guid,
                    ctx.owner.guid,
                    buff_id,
                    None,
                    None,
                    None,
                );
            }
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            for buff_id in [
                SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_BUFF_R1,
                SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_BUFF_R2,
            ] {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: ctx.owner.guid,
                    spell_id: buff_id,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if ctx.caster_guid.is_empty() || ctx.amount <= 0 {
                return;
            }
            let caster_max_hp = ctx
                .target
                .as_ref()
                .map_or(ctx.owner.max_health, |caster| caster.max_health);
            let self_damage = count_pct_from_u64_int(caster_max_hp, ctx.amount);
            if self_damage > 0 {
                ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
                    target: ctx.caster_guid,
                    delta: -i64::from(self_damage),
                });
            }
        }
        _ => {}
    }
}

/// `6_262` — Healthstone (`spell_warl_healthstone_heal`, `spell_warlock.cpp:431-444`).
fn healthstone_heal_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if !matches!(
        hook,
        SpellHookKindLikeCpp::CalcHealing | SpellHookKindLikeCpp::OnHit
    ) {
        return;
    }
    if ctx.hit_heal <= 0 || ctx.caster.max_health == 0 {
        return;
    }
    ctx.hit_heal = count_pct_from_u64_int(ctx.caster.max_health, ctx.hit_heal);
}

/// `348` — Immolate (`spell_warl_immolate`, `spell_warlock.cpp:446-463`).
fn immolate_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target) = &ctx.target else {
        return;
    };
    ctx.cast_triggered(
        ctx.caster.guid,
        target.guid,
        SPELL_WARLOCK_IMMOLATE_PERIODIC,
    );
}

const fn is_pet_sayaad_entry(entry: u32) -> bool {
    entry == PET_ENTRY_SUCCUBUS || entry == PET_ENTRY_INCUBUS
}

/// `366_330` — Random Sayaad (`spell_warl_random_sayaad`, `spell_warlock.cpp:465-499`).
fn random_sayaad_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    for pact_id in [SPELL_WARLOCK_SUCCUBUS_PACT, SPELL_WARLOCK_INCUBUS_PACT] {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: ctx.caster.guid,
            spell_id: pact_id,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
    if !ctx.caster.is_player {
        return;
    }
    let Some(pet_guid) = ctx.caster.pet_guid.filter(|g| !g.is_empty()) else {
        return;
    };
    let is_sayaad = is_pet_sayaad_entry(pet_guid.entry())
        || ctx
            .target
            .as_ref()
            .is_some_and(|t| t.guid == pet_guid && is_pet_sayaad_entry(t.entry));
    if is_sayaad {
        ctx.cast_triggered(ctx.caster.guid, pet_guid, SPELL_DISMISS_PET);
    }
}

/// `366_323`, `366_325`, `366_222` — Sayaad precast disorientation
/// (`spell_warl_sayaad_precast_disorientation`, `spell_warlock.cpp:501-527`).
fn sayaad_precast_disorientation_spell(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::BeforeCast || !ctx.caster.is_player {
        return;
    }
    let Some(pet_guid) = ctx.caster.pet_guid.filter(|g| !g.is_empty()) else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: pet_guid,
        target: pet_guid,
        spell_id: PET_SUMMONING_DISORIENTATION,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: Some(pet_guid),
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    });
}

/// `6_358` — Seduction (`spell_warl_seduction`, `spell_warlock.cpp:529-555`).
/// With Glyph of Succubus (`56_250`), clears periodic damage / leech DoTs except Shadow Word: Death.
fn seduction_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target) = &ctx.target else {
        return;
    };
    let has_glyph = ctx.caster.has_aura(SPELL_WARLOCK_GLYPH_OF_SUCCUBUS)
        || (ctx.original_caster_guid.is_some() && (ctx.state.flag_bits & 1) != 0);
    if !has_glyph {
        return;
    }
    let preserve_swd = target.has_aura(SPELL_PRIEST_SHADOW_WORD_DEATH);
    let target_guid = target.guid;
    for aura_type in [
        aura_types::SPELL_AURA_PERIODIC_DAMAGE,
        aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT,
        aura_types::SPELL_AURA_PERIODIC_LEECH,
    ] {
        ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
            target: target_guid,
            aura_type: aura_type as u16,
        });
    }
    if preserve_swd {
        ctx.push_action(ScriptActionLikeCpp::AddAura {
            caster: target_guid,
            target: target_guid,
            spell_id: SPELL_PRIEST_SHADOW_WORD_DEATH,
            duration_ms: None,
            stacks: None,
        });
    }
}
