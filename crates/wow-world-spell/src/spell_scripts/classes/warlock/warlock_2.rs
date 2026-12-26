// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Warlock `SpellScript` + `AuraScript` ports part 2 (`spell_warlock.cpp:557-1041`):
//! `seed_of_corruption` through `rain_of_fire` (`16` `ScriptName`s, `15` C++ classes).

use rand::Rng;
use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEFAULT, SPELL_WARLOCK_FLAMESHADOW, SPELL_WARLOCK_GLYPH_OF_SOUL_SWAP,
    SPELL_WARLOCK_IMMOLATE_PERIODIC, SPELL_WARLOCK_INCUBUS_PACT, SPELL_WARLOCK_RAIN_OF_FIRE,
    SPELL_WARLOCK_RAIN_OF_FIRE_DAMAGE, SPELL_WARLOCK_SEED_OF_CORRUPTION_DAMAGE,
    SPELL_WARLOCK_SEED_OF_CORRUPTION_GENERIC, SPELL_WARLOCK_SHADOW_BOLT_ENERGIZE,
    SPELL_WARLOCK_SHADOWFLAME, SPELL_WARLOCK_SOUL_SWAP_CD_MARKER,
    SPELL_WARLOCK_SOUL_SWAP_DOT_MARKER, SPELL_WARLOCK_SOUL_SWAP_MOD_COST,
    SPELL_WARLOCK_SOUL_SWAP_OVERRIDE, SPELL_WARLOCK_SOULSHATTER_EFFECT,
    SPELL_WARLOCK_SUCCUBUS_PACT, SPELL_WARLOCK_SUMMON_INCUBUS, SPELL_WARLOCK_SUMMON_SUCCUBUS,
    SPELL_WARLOCK_UNSTABLE_AFFLICTION, SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL,
    emit_aura_triggered_cast,
};

/// Flag bit indicating a Seed of Corruption aura runtime buffer has been initialized.
const SEED_BUFFER_INITIALIZED_FLAG: u32 = 0x1;
/// Flag bit indicating a Rain of Fire `AreaTrigger` center is stored in runtime state.
const RAIN_OF_FIRE_DEST_FLAG: u32 = 0x1;
/// C++ `spell_warl_unstable_affliction`: `bp *= 9` (`spell_warlock.cpp:962`).
const UNSTABLE_AFFLICTION_DISPEL_DAMAGE_MULT: i32 = 9;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as AHk;
    use AuraScriptHandlerLikeCpp as AuraH;
    use SpellHookKindLikeCpp as SHk;
    use SpellScriptHandlerLikeCpp as SpellH;

    reg.register_spell_script(
        "spell_warl_seed_of_corruption",
        SpellH::new(&[SHk::ObjectAreaTargetSelect], seed_of_corruption_spell),
    );
    reg.register_aura_script(
        "spell_warl_seed_of_corruption_dummy",
        AuraH::new(
            &[AHk::DoEffectCalcAmount, AHk::OnEffectProc],
            seed_of_corruption_dummy_aura,
        ),
    );
    reg.register_aura_script(
        "spell_warl_seed_of_corruption_generic",
        AuraH::new(&[AHk::OnEffectProc], seed_of_corruption_generic_aura),
    );
    reg.register_spell_script(
        "spell_warl_shadow_bolt",
        SpellH::new(&[SHk::AfterCast], shadow_bolt_spell),
    );
    reg.register_spell_script(
        "spell_warl_soul_swap",
        SpellH::new(&[SHk::EffectHitTarget], soul_swap_spell),
    );
    reg.register_spell_script(
        "spell_warl_soul_swap_dot_marker",
        SpellH::new(&[SHk::EffectHitTarget], soul_swap_dot_marker_spell),
    );
    reg.register_spell_script(
        "spell_warl_soul_swap_exhale",
        SpellH::new(
            &[SHk::CheckCast, SHk::EffectHitTarget],
            soul_swap_exhale_spell,
        ),
    );
    reg.register_aura_script(
        "spell_warl_soul_swap_override",
        AuraH::new(
            &[AHk::OnEffectApply, AHk::AfterEffectRemove],
            soul_swap_override_aura,
        ),
    );
    reg.register_spell_script(
        "spell_warl_soulshatter",
        SpellH::new(&[SHk::EffectHitTarget], soulshatter_spell),
    );
    reg.register_spell_script(
        "spell_warl_strengthen_pact_succubus",
        SpellH::new(&[SHk::EffectHit], strengthen_pact_succubus_spell),
    );
    reg.register_spell_script(
        "spell_warl_strengthen_pact_incubus",
        SpellH::new(&[SHk::EffectHit], strengthen_pact_incubus_spell),
    );
    reg.register_spell_script(
        "spell_warl_summon_sayaad",
        SpellH::new(&[SHk::EffectHit], summon_sayaad_spell),
    );
    reg.register_aura_script_with_args(
        "spell_warl_t4_2p_bonus_shadow",
        AuraH::new(&[AHk::OnEffectProc], t4_2p_bonus_aura),
        ScriptArgsLikeCpp::SpellId(SPELL_WARLOCK_FLAMESHADOW),
    );
    reg.register_aura_script_with_args(
        "spell_warl_t4_2p_bonus_fire",
        AuraH::new(&[AHk::OnEffectProc], t4_2p_bonus_aura),
        ScriptArgsLikeCpp::SpellId(SPELL_WARLOCK_SHADOWFLAME),
    );
    reg.register_aura_script(
        "spell_warl_unstable_affliction",
        AuraH::new(&[AHk::AfterDispel], unstable_affliction_aura),
    );
    reg.register_aura_script(
        "spell_warl_rain_of_fire",
        AuraH::new(
            &[
                AHk::OnEffectApply,
                AHk::OnEffectPeriodic,
                AHk::AfterEffectRemove,
            ],
            rain_of_fire_aura,
        ),
    );
}

/// C++ `Unit::HealthBelowPctDamaged(pct, damage)`.
fn health_below_pct_damaged(health: u64, max_health: u64, pct: i32, damage: u32) -> bool {
    if max_health == 0 {
        return false;
    }
    let after_damage = i128::from(health) - i128::from(damage);
    let threshold = i128::from(max_health) * i128::from(pct) / 100;
    after_damage < threshold
}

/// `27_285` — Seed of Corruption explosion (`spell_warl_seed_of_corruption`, `spell_warlock.cpp:557-570`).
/// Excludes the explicit seed carrier from the explosion target list.
fn seed_of_corruption_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    let Some(expl_target) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .or(ctx.state.guid_slot)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    ctx.target_list.retain(|&guid| guid != expl_target);
}

/// Shared proc-threshold handler for player (`27_243`) and monster (`32_863` etc.) Seed of Corruption.
fn handle_seed_of_corruption_proc(
    ctx: &mut AuraScriptCtxLikeCpp,
    effect_index: u8,
    detonate_spell_id: u32,
    detonate_on_low_health: bool,
) {
    if ctx.effect_index != effect_index {
        return;
    }
    ctx.prevent_default_action();
    if ctx.proc_damage == 0 {
        return;
    }

    let current_buffer =
        get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
            .filter(|st| (st.flag_bits & SEED_BUFFER_INITIALIZED_FLAG) != 0)
            .map_or(ctx.amount, |st| st.i32_slots[0]);
    let dmg_i32 = i32::try_from(ctx.proc_damage).unwrap_or(i32::MAX);
    let remaining = current_buffer.saturating_sub(dmg_i32);

    if remaining > 0 {
        ctx.amount = remaining;
        ctx.with_runtime_state_mut(|st| {
            st.i32_slots[0] = remaining;
            st.flag_bits |= SEED_BUFFER_INITIALIZED_FLAG;
        });
        ctx.push_action(ScriptActionLikeCpp::ChangeAuraEffectAmount {
            target: ctx.owner.guid,
            spell_id: ctx.spell_id,
            effect_index,
            new_amount: remaining,
        });
        if !detonate_on_low_health
            || !health_below_pct_damaged(ctx.owner.health, ctx.owner.max_health, 1, ctx.proc_damage)
        {
            return;
        }
    }

    let _ = cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: ctx.owner.guid,
        spell_id: ctx.spell_id,
        caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
    if ctx.caster_guid.is_empty() {
        return;
    }
    let action_target = ctx.target.as_ref().map_or(ctx.owner.guid, |t| t.guid);
    emit_aura_triggered_cast(
        ctx,
        ctx.caster_guid,
        action_target,
        detonate_spell_id,
        None,
        None,
        Some(ctx.spell_id),
    );
}

/// `27_243` — Seed of Corruption debuff (`spell_warl_seed_of_corruption_dummy`, `spell_warlock.cpp:572-618`).
fn seed_of_corruption_dummy_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoEffectCalcAmount => {
            if ctx.effect_index != 2 || ctx.caster_guid.is_empty() {
                return;
            }
            let spell_power = ctx
                .target
                .as_ref()
                .map_or(ctx.owner.spell_power, |c| c.spell_power)
                .max(0);
            if spell_power > 0 {
                let eff0_pct = if ctx.amount > 0 { ctx.amount } else { 100 };
                ctx.amount = spell_power.saturating_mul(eff0_pct) / 100;
            }
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = ctx.amount;
                st.flag_bits |= SEED_BUFFER_INITIALIZED_FLAG;
            });
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            handle_seed_of_corruption_proc(ctx, 2, SPELL_WARLOCK_SEED_OF_CORRUPTION_DAMAGE, true);
        }
        _ => {}
    }
}

/// `32_863`, `36_123`, `38_252`, `39_367`, `44_141`, `70_388` — Monster Seed of Corruption
/// (`spell_warl_seed_of_corruption_generic`, `spell_warlock.cpp:620-661`).
/// Triggers strictly when the damage threshold drops to `<= 0` (never on death).
fn seed_of_corruption_generic_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc {
        return;
    }
    handle_seed_of_corruption_proc(ctx, 1, SPELL_WARLOCK_SEED_OF_CORRUPTION_GENERIC, false);
}

/// `686` — Shadow Bolt (`spell_warl_shadow_bolt`, `spell_warlock.cpp:663-680`).
fn shadow_bolt_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterCast {
        return;
    }
    ctx.cast_triggered(
        ctx.caster.guid,
        ctx.caster.guid,
        SPELL_WARLOCK_SHADOW_BOLT_ENERGIZE,
    );
}

/// Canonical Warlock damage-over-time spell IDs copyable by Soul Swap (`SPELLFAMILY_WARLOCK`).
const fn is_warlock_soul_swap_dot_like_cpp(spell_id: u32) -> bool {
    matches!(
        spell_id,
        // Corruption (base + classic/WotLK ranks + periodic variant)
        172 | 6222 | 6223 | 7648 | 11_671 | 11_672 | 25_311 | 27_216 | 47_812 | 47_813 | 146_739
            // Agony / Curse of Agony (base + classic/WotLK ranks)
            | 980 | 1014 | 6217 | 11_711 | 11_712 | 11_713 | 27_218 | 47_863 | 47_864
            // Bane of Doom / Curse of Doom
            | 603 | 30_910 | 47_867
            // Unstable Affliction (base + ranks)
            | SPELL_WARLOCK_UNSTABLE_AFFLICTION | 30_404 | 30_405 | 47_841 | 47_843
            // Immolate (base + classic/WotLK ranks + periodic)
            | 348 | 707 | 1094 | 2941 | 11_665 | 11_667 | 11_668 | 25_309 | 27_215 | 47_810 | 47_811
            | SPELL_WARLOCK_IMMOLATE_PERIODIC
            // Siphon Life, Haunt, Seed of Corruption
            | 63_106 | 48_181 | 27_243
    )
}

/// `86_121` — Soul Swap (`spell_warl_soul_swap`, `spell_warlock.cpp:682-705`).
fn soul_swap_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target) = &ctx.target else {
        return;
    };
    let target_guid = target.guid;
    ctx.cast_triggered(
        ctx.caster.guid,
        ctx.caster.guid,
        SPELL_WARLOCK_SOUL_SWAP_OVERRIDE,
    );
    ctx.cast_triggered(
        target_guid,
        ctx.caster.guid,
        SPELL_WARLOCK_SOUL_SWAP_DOT_MARKER,
    );
}

/// `86_211` — Soul Swap Override aura container (`spell_warl_soul_swap_override`, `spell_warlock.cpp:707-722`).
fn soul_swap_override_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            with_aura_script_state_mut_like_cpp(
                ctx.owner.guid,
                SPELL_WARLOCK_SOUL_SWAP_OVERRIDE,
                ctx.owner.guid,
                |st| {
                    st.ring_i32.clear();
                    st.guid_slots[0] = None;
                },
            );
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let _ = cleanup_aura_state_like_cpp(
                ctx.owner.guid,
                SPELL_WARLOCK_SOUL_SWAP_OVERRIDE,
                ctx.owner.guid,
            );
        }
        _ => {}
    }
}

/// `92_795` — Soul Swap Copy Spells (`spell_warl_soul_swap_dot_marker`, `spell_warlock.cpp:724-759`).
fn soul_swap_dot_marker_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(warlock) = &ctx.target else {
        return;
    };
    if !warlock.has_aura(SPELL_WARLOCK_SOUL_SWAP_OVERRIDE) {
        return;
    }
    let swap_victim = &ctx.caster;
    let mut copied_dots: Vec<i32> = Vec::new();
    for &aura_id in &swap_victim.active_aura_spell_ids {
        if is_warlock_soul_swap_dot_like_cpp(aura_id)
            && let Ok(aura_i32) = i32::try_from(aura_id)
            && !copied_dots.contains(&aura_i32)
        {
            copied_dots.push(aura_i32);
        }
    }
    with_aura_script_state_mut_like_cpp(
        warlock.guid,
        SPELL_WARLOCK_SOUL_SWAP_OVERRIDE,
        warlock.guid,
        |st| {
            st.ring_i32 = copied_dots;
            st.guid_slots[0] = Some(swap_victim.guid);
        },
    );
}

fn soul_swap_exhale_check_cast(ctx: &mut SpellScriptCtxLikeCpp<'_>) {
    if !ctx.caster.has_aura(SPELL_WARLOCK_SOUL_SWAP_OVERRIDE) {
        return;
    }
    let Some(current_target) = &ctx.target else {
        return;
    };
    let swap_source = get_aura_script_state_like_cpp(
        ctx.caster.guid,
        SPELL_WARLOCK_SOUL_SWAP_OVERRIDE,
        ctx.caster.guid,
    )
    .and_then(|st| st.guid_slots[0]);
    if swap_source == Some(current_target.guid) {
        ctx.reject_cast(SpellCastResult::BadTargets as u8);
    }
}

fn soul_swap_exhale_on_hit(ctx: &mut SpellScriptCtxLikeCpp<'_>) {
    if ctx.effect_index != 0 {
        return;
    }
    ctx.cast_triggered(
        ctx.caster.guid,
        ctx.caster.guid,
        SPELL_WARLOCK_SOUL_SWAP_MOD_COST,
    );
    let has_glyph = ctx.caster.has_aura(SPELL_WARLOCK_GLYPH_OF_SOUL_SWAP);
    if !ctx.caster.has_aura(SPELL_WARLOCK_SOUL_SWAP_OVERRIDE) {
        return;
    }
    let Some(swap_state) = get_aura_script_state_like_cpp(
        ctx.caster.guid,
        SPELL_WARLOCK_SOUL_SWAP_OVERRIDE,
        ctx.caster.guid,
    ) else {
        return;
    };
    if swap_state.ring_i32.is_empty() {
        return;
    }
    let Some(hit_unit) = &ctx.target else {
        return;
    };
    let hit_guid = hit_unit.guid;
    let swap_source = swap_state.guid_slots[0];
    for &dot_i32 in &swap_state.ring_i32 {
        let Ok(dot_id) = u32::try_from(dot_i32) else {
            continue;
        };
        ctx.push_action(ScriptActionLikeCpp::AddAura {
            caster: ctx.caster.guid,
            target: hit_guid,
            spell_id: dot_id,
            duration_ms: None,
            stacks: None,
        });
        if !has_glyph && let Some(src_guid) = swap_source.filter(|g| !g.is_empty()) {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: src_guid,
                spell_id: dot_id,
                caster_filter: Some(ctx.caster.guid),
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
    }
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: ctx.caster.guid,
        spell_id: SPELL_WARLOCK_SOUL_SWAP_OVERRIDE,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
    let _ = cleanup_aura_state_like_cpp(
        ctx.caster.guid,
        SPELL_WARLOCK_SOUL_SWAP_OVERRIDE,
        ctx.caster.guid,
    );
    if has_glyph {
        // Non-triggered (`false`) to apply the glyph cooldown marker on Soul Swap.
        ctx.push_action(ScriptActionLikeCpp::CastSpell {
            caster: ctx.caster.guid,
            target: ctx.caster.guid,
            spell_id: SPELL_WARLOCK_SOUL_SWAP_CD_MARKER,
            dest: None,
            triggered_flags: 0,
            bp: [None; 3],
            original_caster: None,
            triggering_aura_spell_id: None,
            cast_item_guid: None,
        });
    }
}

/// `86_213` — Soul Swap Exhale (`spell_warl_soul_swap_exhale`, `spell_warlock.cpp:761-822`).
fn soul_swap_exhale_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => soul_swap_exhale_check_cast(ctx),
        SpellHookKindLikeCpp::EffectHitTarget => soul_swap_exhale_on_hit(ctx),
        _ => {}
    }
}

/// `29_858` — Soulshatter (`spell_warl_soulshatter`, `spell_warlock.cpp:824-844`).
/// Triggers `32_835` threat reduction on every hit enemy currently in combat with the caster.
fn soulshatter_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target) = &ctx.target else {
        return;
    };
    if target.is_in_combat && target.is_alive && target.guid != ctx.caster.guid {
        ctx.cast_triggered(
            ctx.caster.guid,
            target.guid,
            SPELL_WARLOCK_SOULSHATTER_EFFECT,
        );
    }
}

/// `366_323` — Strengthen Pact - Succubus (`spell_warl_strengthen_pact_succubus`, `spell_warlock.cpp:846-870`).
fn strengthen_pact_succubus_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    ctx.cast_triggered(
        ctx.caster.guid,
        ObjectGuid::EMPTY,
        SPELL_WARLOCK_SUCCUBUS_PACT,
    );
    ctx.cast_triggered(
        ctx.caster.guid,
        ObjectGuid::EMPTY,
        SPELL_WARLOCK_SUMMON_SUCCUBUS,
    );
}

/// `366_325` — Strengthen Pact - Incubus (`spell_warl_strengthen_pact_incubus`, `spell_warlock.cpp:872-896`).
fn strengthen_pact_incubus_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    ctx.cast_triggered(
        ctx.caster.guid,
        ObjectGuid::EMPTY,
        SPELL_WARLOCK_INCUBUS_PACT,
    );
    ctx.cast_triggered(
        ctx.caster.guid,
        ObjectGuid::EMPTY,
        SPELL_WARLOCK_SUMMON_INCUBUS,
    );
}

/// `366_222` — Summon Sayaad (`spell_warl_summon_sayaad`, `spell_warlock.cpp:898-919`).
fn summon_sayaad_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let summon_spell = if rand::thread_rng().gen_bool(0.5) {
        SPELL_WARLOCK_SUMMON_SUCCUBUS
    } else {
        SPELL_WARLOCK_SUMMON_INCUBUS
    };
    ctx.cast_triggered(ctx.caster.guid, ObjectGuid::EMPTY, summon_spell);
}

/// `37_377` / `39_437` — Warlock T4 2P bonus (`spell_warl_t4_2p_bonus<Trigger>`, `spell_warlock.cpp:921-942`).
/// Parameterized via `ScriptArgsLikeCpp::SpellId`: shadow triggers `37_379`, fire triggers `37_378`.
fn t4_2p_bonus_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let Some(trigger_spell_id) = ctx.args.spell_id() else {
        return;
    };
    emit_aura_triggered_cast(
        ctx,
        ctx.owner.guid,
        ctx.owner.guid,
        trigger_spell_id,
        None,
        None,
        Some(ctx.spell_id),
    );
}

/// `30_108`, `34_438`, `34_439`, `35_183` — Unstable Affliction
/// (`spell_warl_unstable_affliction`, `spell_warlock.cpp:944-977`).
/// `AfterDispel` triggers backlash `31_117` (damage `bp0 = amount * 9` + silence) onto dispeller.
fn unstable_affliction_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterDispel || ctx.caster_guid.is_empty() {
        return;
    }
    let Some(dispeller) = ctx.dispeller_guid.filter(|g| !g.is_empty()) else {
        return;
    };
    let bp0 = ctx
        .amount
        .max(0)
        .saturating_mul(UNSTABLE_AFFLICTION_DISPEL_DAMAGE_MULT);
    emit_aura_triggered_cast(
        ctx,
        ctx.caster_guid,
        dispeller,
        SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL,
        Some(bp0),
        None,
        Some(ctx.spell_id),
    );
}

fn is_hostile_to_owner(
    owner: &UnitScriptSnapshotLikeCpp,
    target: &UnitScriptSnapshotLikeCpp,
) -> bool {
    if target.guid.is_empty() || target.guid == owner.guid {
        return false;
    }
    if target.is_player && owner.is_player {
        return target.team_is_horde != owner.team_is_horde;
    }
    true
}

/// `5_740` — Rain of Fire (`spell_warl_rain_of_fire`, `spell_warlock.cpp:979-1004`).
/// Periodic `EFFECT_3` ticks cast `42_223` onto non-friendly targets inside the `AreaTrigger`.
fn rain_of_fire_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            with_aura_script_state_mut_like_cpp(
                ctx.owner.guid,
                SPELL_WARLOCK_RAIN_OF_FIRE,
                ctx.owner.guid,
                |st| {
                    if (st.flag_bits & RAIN_OF_FIRE_DEST_FLAG) == 0 {
                        st.f32_slots[0] = ctx.owner.x;
                        st.f32_slots[1] = ctx.owner.y;
                        st.f32_slots[2] = ctx.owner.z;
                        st.flag_bits |= RAIN_OF_FIRE_DEST_FLAG;
                    }
                },
            );
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let _ = cleanup_aura_state_like_cpp(
                ctx.owner.guid,
                SPELL_WARLOCK_RAIN_OF_FIRE,
                ctx.owner.guid,
            );
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if ctx.effect_index != 3 {
                return;
            }
            if let Some(target) = &ctx.target {
                if is_hostile_to_owner(&ctx.owner, target) {
                    emit_aura_triggered_cast(
                        ctx,
                        ctx.owner.guid,
                        target.guid,
                        SPELL_WARLOCK_RAIN_OF_FIRE_DAMAGE,
                        None,
                        None,
                        None,
                    );
                }
                return;
            }
            let dest = get_aura_script_state_like_cpp(
                ctx.owner.guid,
                SPELL_WARLOCK_RAIN_OF_FIRE,
                ctx.owner.guid,
            )
            .filter(|st| (st.flag_bits & RAIN_OF_FIRE_DEST_FLAG) != 0)
            .map_or((ctx.owner.x, ctx.owner.y, ctx.owner.z), |st| {
                (st.f32_slots[0], st.f32_slots[1], st.f32_slots[2])
            });
            emit_aura_triggered_cast(
                ctx,
                ctx.owner.guid,
                ObjectGuid::EMPTY,
                SPELL_WARLOCK_RAIN_OF_FIRE_DAMAGE,
                None,
                Some(dest),
                None,
            );
        }
        _ => {}
    }
}
