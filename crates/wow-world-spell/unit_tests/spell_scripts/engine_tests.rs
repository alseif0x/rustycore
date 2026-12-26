// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Focused unit tests for the unified `SpellScript` + `AuraScript` engine (`P2.245`).

use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_data::spell::spell_effect_types;

use super::*;

fn player_snap(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.health = health;
    snap.max_health = max_health;
    snap
}

#[test]
fn all_spell_and_aura_hook_bits_are_unique_and_complete() {
    let spell_hooks = [
        SpellHookKindLikeCpp::CheckCast,
        SpellHookKindLikeCpp::BeforeCast,
        SpellHookKindLikeCpp::OnCast,
        SpellHookKindLikeCpp::AfterCast,
        SpellHookKindLikeCpp::EffectLaunch,
        SpellHookKindLikeCpp::EffectLaunchTarget,
        SpellHookKindLikeCpp::BeforeHit,
        SpellHookKindLikeCpp::OnHit,
        SpellHookKindLikeCpp::AfterHit,
        SpellHookKindLikeCpp::EffectHit,
        SpellHookKindLikeCpp::EffectHitTarget,
        SpellHookKindLikeCpp::EffectSuccessfulDispel,
        SpellHookKindLikeCpp::ObjectAreaTargetSelect,
        SpellHookKindLikeCpp::ObjectTargetSelect,
        SpellHookKindLikeCpp::DestinationTargetSelect,
        SpellHookKindLikeCpp::CalcDamage,
        SpellHookKindLikeCpp::CalcHealing,
        SpellHookKindLikeCpp::CalcCritChance,
    ];
    let mut seen_spell = 0u64;
    for hk in spell_hooks {
        assert_eq!(
            seen_spell & hk.bit(),
            0,
            "duplicate SpellHook bit for {hk:?}"
        );
        seen_spell |= hk.bit();
    }
    assert_eq!(seen_spell.count_ones(), 18);

    let aura_hooks = [
        AuraHookKindLikeCpp::DoEffectCalcAmount,
        AuraHookKindLikeCpp::DoEffectCalcPeriodic,
        AuraHookKindLikeCpp::DoEffectCalcCritChance,
        AuraHookKindLikeCpp::DoEffectCalcDamageAndHealing,
        AuraHookKindLikeCpp::OnEffectApply,
        AuraHookKindLikeCpp::AfterEffectApply,
        AuraHookKindLikeCpp::OnEffectRemove,
        AuraHookKindLikeCpp::AfterEffectRemove,
        AuraHookKindLikeCpp::OnEffectPeriodic,
        AuraHookKindLikeCpp::OnEffectUpdatePeriodic,
        AuraHookKindLikeCpp::DoCheckAreaTarget,
        AuraHookKindLikeCpp::OnEnterLeaveCombat,
        AuraHookKindLikeCpp::DoCheckProc,
        AuraHookKindLikeCpp::DoCheckEffectProc,
        AuraHookKindLikeCpp::OnProc,
        AuraHookKindLikeCpp::OnEffectProc,
        AuraHookKindLikeCpp::AfterEffectProc,
        AuraHookKindLikeCpp::AfterProc,
        AuraHookKindLikeCpp::OnEffectAbsorb,
        AuraHookKindLikeCpp::OnEffectAbsorbOverkill,
        AuraHookKindLikeCpp::AfterEffectAbsorb,
        AuraHookKindLikeCpp::OnEffectSplit,
        AuraHookKindLikeCpp::AfterDispel,
    ];
    let mut seen_aura = 0u64;
    for hk in aura_hooks {
        assert_eq!(seen_aura & hk.bit(), 0, "duplicate AuraHook bit for {hk:?}");
        seen_aura |= hk.bit();
    }
    assert_eq!(seen_aura.count_ones(), 23);
}

#[test]
fn registration_forms_and_typed_with_args_payloads() {
    fn spell_with_args(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
        if let ScriptArgsLikeCpp::SpellPair(a, b) = ctx.args {
            ctx.hit_damage = (a + b) as i32;
        }
    }
    fn aura_with_args(ctx: &mut AuraScriptCtxLikeCpp, _hook: AuraHookKindLikeCpp) {
        if let ScriptArgsLikeCpp::Custom(vals) = ctx.args {
            ctx.amount = vals.iter().sum();
        }
    }
    fn pair_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
        ctx.state.i32_slots[0] += 10;
    }
    fn pair_aura(ctx: &mut AuraScriptCtxLikeCpp, _hook: AuraHookKindLikeCpp) {
        ctx.amount += 25;
    }

    static CUSTOM_ARGS: [i32; 3] = [10, 20, 30];
    let mut reg = SpellScriptRegistryLikeCpp::new();
    reg.register_spell_script_with_args(
        "spell_test_args",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::CalcDamage], spell_with_args),
        ScriptArgsLikeCpp::SpellPair(100, 250),
    );
    reg.register_aura_script_with_args(
        "aura_test_args",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::DoEffectCalcAmount], aura_with_args),
        ScriptArgsLikeCpp::Custom(&CUSTOM_ARGS),
    );
    reg.register_spell_and_aura_script_with_args(
        "pair_test",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnHit], pair_spell),
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::DoEffectCalcAmount], pair_aura),
        ScriptArgsLikeCpp::Bool(true),
    );

    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (1001, "spell_test_args"),
        (1002, "aura_test_args"),
        (1003, "pair_test"),
    ]);

    assert!(reg.has_registered_spell_script(Some(&store), 1001));
    assert!(!reg.has_registered_aura_script(Some(&store), 1001));
    assert!(!reg.has_registered_spell_script(Some(&store), 1002));
    assert!(reg.has_registered_aura_script(Some(&store), 1002));
    assert!(reg.has_registered_spell_script(Some(&store), 1003));
    assert!(reg.has_registered_aura_script(Some(&store), 1003));
    assert!(!reg.has_registered_spell_script(Some(&store), 9999));

    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut sctx = SpellScriptCtxLikeCpp::new(1001, player_snap(1, 100, 100), None, &mut state);
    assert_eq!(
        dispatch_spell_hook_with_registry_like_cpp(
            &reg,
            Some(&store),
            SpellHookKindLikeCpp::CalcDamage,
            &mut sctx
        ),
        1
    );
    assert_eq!(sctx.hit_damage, 350);

    let mut actx = AuraScriptCtxLikeCpp::new(1002, 0, ObjectGuid::EMPTY, player_snap(1, 100, 100));
    assert_eq!(
        dispatch_aura_hook_with_registry_like_cpp(
            &reg,
            Some(&store),
            AuraHookKindLikeCpp::DoEffectCalcAmount,
            &mut actx
        ),
        1
    );
    assert_eq!(actx.amount, 60);

    let mut pair_state = SpellCastScriptStateLikeCpp::default();
    let mut psctx =
        SpellScriptCtxLikeCpp::new(1003, player_snap(1, 100, 100), None, &mut pair_state);
    assert_eq!(
        dispatch_spell_hook_with_registry_like_cpp(
            &reg,
            Some(&store),
            SpellHookKindLikeCpp::OnHit,
            &mut psctx
        ),
        1
    );
    assert_eq!(pair_state.i32_slots[0], 10);

    let mut pactx = AuraScriptCtxLikeCpp::new(1003, 0, ObjectGuid::EMPTY, player_snap(1, 100, 100));
    pactx.amount = 5;
    assert_eq!(
        dispatch_aura_hook_with_registry_like_cpp(
            &reg,
            Some(&store),
            AuraHookKindLikeCpp::DoEffectCalcAmount,
            &mut pactx
        ),
        1
    );
    assert_eq!(pactx.amount, 30);
}

#[test]
fn multimap_dispatch_preserves_exact_script_order() {
    fn first(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
        ctx.state.i32_slots[0] = ctx.state.i32_slots[0] * 10 + 1;
    }
    fn second(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
        ctx.state.i32_slots[0] = ctx.state.i32_slots[0] * 10 + 2;
    }

    let mut reg = SpellScriptRegistryLikeCpp::new();
    reg.register_spell_script(
        "spell_order_first",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnCast], first),
    );
    reg.register_spell_script(
        "spell_order_second",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnCast], second),
    );
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (2001, "spell_order_first"),
        (2001, "spell_order_second"),
    ]);

    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ctx = SpellScriptCtxLikeCpp::new(2001, player_snap(1, 100, 100), None, &mut state);
    let ran = dispatch_spell_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        SpellHookKindLikeCpp::OnCast,
        &mut ctx,
    );
    assert_eq!(ran, 2);
    assert_eq!(state.i32_slots[0], 12);
}

#[test]
fn check_cast_rejection_custom_error_and_early_stop() {
    fn reject_custom(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
        ctx.set_custom_cast_result_message(777);
    }
    fn should_not_run(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
        ctx.state.flag_bits |= 1;
    }

    let mut reg = SpellScriptRegistryLikeCpp::new();
    reg.register_spell_script(
        "spell_reject",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::CheckCast], reject_custom),
    );
    reg.register_spell_script(
        "spell_after_reject",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::CheckCast], should_not_run),
    );
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (3001, "spell_reject"),
        (3001, "spell_after_reject"),
    ]);

    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ctx = SpellScriptCtxLikeCpp::new(3001, player_snap(1, 100, 100), None, &mut state);
    let ran = dispatch_spell_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        SpellHookKindLikeCpp::CheckCast,
        &mut ctx,
    );
    assert_eq!(ran, 1);
    assert_eq!(
        ctx.custom_cast_result,
        Some(SpellCastResult::CustomError as u8)
    );
    assert_eq!(ctx.custom_cast_error, Some(777));
    assert_eq!(state.flag_bits, 0);
}

#[test]
fn prevent_default_effect_and_calc_value_overrides() {
    fn handler(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
        match hook {
            SpellHookKindLikeCpp::EffectHitTarget => {
                ctx.prevent_hit_default_effect();
                ctx.prevent_hit_aura();
                ctx.effect_value = 999;
                ctx.cast_triggered(ctx.caster.guid, ctx.caster.guid, 4242);
            }
            SpellHookKindLikeCpp::CalcDamage => ctx.hit_damage = ctx.hit_damage.saturating_mul(2),
            SpellHookKindLikeCpp::CalcHealing => ctx.hit_heal += 150,
            SpellHookKindLikeCpp::CalcCritChance => ctx.crit_chance_mod += 15.5,
            _ => {}
        }
    }

    let mask = SpellHookKindLikeCpp::mask(&[
        SpellHookKindLikeCpp::EffectHitTarget,
        SpellHookKindLikeCpp::CalcDamage,
        SpellHookKindLikeCpp::CalcHealing,
        SpellHookKindLikeCpp::CalcCritChance,
    ]);
    let mut reg = SpellScriptRegistryLikeCpp::new();
    reg.register_spell_script(
        "spell_overrides",
        SpellScriptHandlerLikeCpp::with_mask(mask, handler),
    );
    let store =
        SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([(4001, "spell_overrides")]);

    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ctx = SpellScriptCtxLikeCpp::new(4001, player_snap(1, 100, 100), None, &mut state);
    ctx.hit_damage = 120;
    ctx.hit_heal = 80;
    dispatch_spell_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        SpellHookKindLikeCpp::EffectHitTarget,
        &mut ctx,
    );
    dispatch_spell_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        SpellHookKindLikeCpp::CalcDamage,
        &mut ctx,
    );
    dispatch_spell_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        SpellHookKindLikeCpp::CalcHealing,
        &mut ctx,
    );
    dispatch_spell_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        SpellHookKindLikeCpp::CalcCritChance,
        &mut ctx,
    );

    assert!(ctx.prevent_default_effect);
    assert!(ctx.prevent_hit_aura);
    assert_eq!(ctx.effect_value, 999);
    assert_eq!(ctx.hit_damage, 240);
    assert_eq!(ctx.hit_heal, 230);
    assert!((ctx.crit_chance_mod - 15.5).abs() < 1e-4);
    assert_eq!(ctx.actions.len(), 1);
}

#[test]
fn aura_absorb_overkill_proc_dispel_and_periodic_hooks() {
    fn aura_handler(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
        match hook {
            AuraHookKindLikeCpp::DoEffectCalcAmount => {
                ctx.amount = 500;
                ctx.can_be_recalculated = false;
            }
            AuraHookKindLikeCpp::DoEffectCalcPeriodic => {
                ctx.is_periodic = true;
                ctx.amplitude_ms = 1500;
            }
            AuraHookKindLikeCpp::OnEffectAbsorb => ctx.absorbed_amount = ctx.absorb_damage.min(200),
            AuraHookKindLikeCpp::OnEffectAbsorbOverkill => {
                ctx.absorbed_amount = ctx.absorb_damage;
                ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
                    target: ctx.owner.guid,
                    delta: 50,
                });
            }
            AuraHookKindLikeCpp::OnEffectSplit => ctx.split_damage = ctx.absorb_damage / 4,
            AuraHookKindLikeCpp::DoCheckProc => ctx.allow_proc = ctx.proc_damage >= 100,
            AuraHookKindLikeCpp::OnEffectProc => {
                ctx.prevent_default_action();
                ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
                    target: ctx.owner.guid,
                    spell_id: 7777,
                });
            }
            AuraHookKindLikeCpp::AfterDispel => {
                ctx.push_action(ScriptActionLikeCpp::ModifyPower {
                    target: ctx.dispeller_guid.unwrap_or(ctx.owner.guid),
                    power_type: 0,
                    delta: -100,
                });
            }
            _ => {}
        }
    }

    let mask = AuraHookKindLikeCpp::mask(&[
        AuraHookKindLikeCpp::DoEffectCalcAmount,
        AuraHookKindLikeCpp::DoEffectCalcPeriodic,
        AuraHookKindLikeCpp::OnEffectAbsorb,
        AuraHookKindLikeCpp::OnEffectAbsorbOverkill,
        AuraHookKindLikeCpp::OnEffectSplit,
        AuraHookKindLikeCpp::DoCheckProc,
        AuraHookKindLikeCpp::OnEffectProc,
        AuraHookKindLikeCpp::AfterDispel,
    ]);
    let mut reg = SpellScriptRegistryLikeCpp::new();
    reg.register_aura_script(
        "aura_full",
        AuraScriptHandlerLikeCpp::with_mask(mask, aura_handler),
    );
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([(5001, "aura_full")]);

    let owner = player_snap(10, 100, 1000);
    let mut ctx = AuraScriptCtxLikeCpp::new(5001, 0, owner.guid, owner.clone());
    dispatch_aura_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        AuraHookKindLikeCpp::DoEffectCalcAmount,
        &mut ctx,
    );
    assert_eq!(ctx.amount, 500);
    assert!(!ctx.can_be_recalculated);

    dispatch_aura_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        AuraHookKindLikeCpp::DoEffectCalcPeriodic,
        &mut ctx,
    );
    assert!(ctx.is_periodic);
    assert_eq!(ctx.amplitude_ms, 1500);

    ctx.absorb_damage = 400;
    dispatch_aura_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        AuraHookKindLikeCpp::OnEffectAbsorb,
        &mut ctx,
    );
    assert_eq!(ctx.absorbed_amount, 200);
    dispatch_aura_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        AuraHookKindLikeCpp::OnEffectSplit,
        &mut ctx,
    );
    assert_eq!(ctx.split_damage, 100);
    dispatch_aura_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        AuraHookKindLikeCpp::OnEffectAbsorbOverkill,
        &mut ctx,
    );
    assert_eq!(ctx.absorbed_amount, 400);
    assert_eq!(ctx.actions.len(), 1);

    ctx.proc_damage = 50;
    dispatch_aura_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        AuraHookKindLikeCpp::DoCheckProc,
        &mut ctx,
    );
    assert!(!ctx.allow_proc);
    ctx.allow_proc = true;
    ctx.proc_damage = 150;
    dispatch_aura_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        AuraHookKindLikeCpp::DoCheckProc,
        &mut ctx,
    );
    assert!(ctx.allow_proc);

    dispatch_aura_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        AuraHookKindLikeCpp::OnEffectProc,
        &mut ctx,
    );
    assert!(ctx.prevent_default_action);
    assert_eq!(ctx.actions.len(), 2);

    ctx.dispeller_guid = Some(ObjectGuid::create_player(1, 20));
    dispatch_aura_hook_with_registry_like_cpp(
        &reg,
        Some(&store),
        AuraHookKindLikeCpp::AfterDispel,
        &mut ctx,
    );
    assert_eq!(ctx.actions.len(), 3);
}

#[test]
fn aura_runtime_state_persists_and_cleans_up_on_remove() {
    let table = AuraScriptStateTableLikeCpp::new();
    let unit = ObjectGuid::create_player(1, 42);
    let caster = ObjectGuid::create_player(1, 99);

    table.with_state_mut(unit, 108_978, caster, |st| {
        st.i32_slots[0] = 12_345;
        st.ring_i32.push(500);
    });
    let snap = table
        .get_cloned(unit, 108_978, caster)
        .expect("state must exist");
    assert_eq!(snap.i32_slots[0], 12_345);
    assert_eq!(snap.ring_i32, vec![500]);

    assert!(table.cleanup_aura(unit, 108_978, caster));
    assert!(table.get_cloned(unit, 108_978, caster).is_none());

    table.with_state_mut(unit, 111, caster, |st| st.flag_bits = 1);
    table.with_state_mut(unit, 222, caster, |st| st.flag_bits = 2);
    assert_eq!(table.cleanup_unit(unit), 2);
    assert!(table.get_cloned(unit, 111, caster).is_none());
}

#[test]
fn delayed_script_event_queue_fires_due_timers_and_isolates_owners() {
    let queue = DelayedScriptEventQueueLikeCpp::new();
    let owner_a = ObjectGuid::create_player(1, 1);
    let owner_b = ObjectGuid::create_player(1, 2);

    queue.schedule(
        owner_a,
        500,
        DelayedScriptEventLikeCpp::InitializeEclipseCounters {
            caster_guid: owner_a,
            spell_id: 79577,
        },
    );
    queue.schedule(
        owner_a,
        1000,
        DelayedScriptEventLikeCpp::Flurry {
            caster_guid: owner_a,
            target_guid: owner_b,
            remaining_bolts: 3,
            interval_ms: 200,
            spell_id: 44614,
        },
    );
    queue.schedule(
        owner_b,
        300,
        DelayedScriptEventLikeCpp::PartyTimeEmote {
            target_guid: owner_b,
            emote_id: 10,
            remaining_ticks: 2,
            interval_ms: 1000,
        },
    );

    assert!(queue.drain_due(owner_a, 400).is_empty());
    let due_1 = queue.drain_due(owner_a, 150);
    assert_eq!(due_1.len(), 1);
    assert!(matches!(
        due_1[0],
        DelayedScriptEventLikeCpp::InitializeEclipseCounters {
            spell_id: 79577,
            ..
        }
    ));
    assert_eq!(queue.pending_count_for_owner(owner_a), 1);
    assert_eq!(queue.pending_count_for_owner(owner_b), 1);

    let due_2 = queue.drain_due(owner_a, 500);
    assert_eq!(due_2.len(), 1);
    assert!(matches!(
        due_2[0],
        DelayedScriptEventLikeCpp::Flurry {
            remaining_bolts: 3,
            ..
        }
    ));
    assert_eq!(queue.clear_for_owner(owner_b), 1);
    assert_eq!(queue.pending_count_for_owner(owner_b), 0);
}

#[test]
fn dummy_and_script_effect_admitted_only_when_spell_script_registered() {
    let make_info = |spell_id: i32, effect: u32| wow_data::SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: effect,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![wow_data::SpellEffectInfo {
            effect,
            effect_index: 0,
            ..Default::default()
        }],
    };
    let dummy_info = make_info(90_001, spell_effect_types::SPELL_EFFECT_DUMMY);
    let script_info = make_info(90_002, spell_effect_types::SPELL_EFFECT_SCRIPT_EFFECT);

    assert!(
        crate::execution_session::validate_spell_effect_routes_with_script_like_cpp(
            &dummy_info,
            spell_effect_types::SPELL_EFFECT_DUMMY,
            ObjectGuid::EMPTY,
            ObjectGuid::EMPTY,
            false,
            false,
            false,
        )
        .is_err()
    );
    assert!(
        crate::execution_session::validate_spell_effect_routes_with_script_like_cpp(
            &dummy_info,
            spell_effect_types::SPELL_EFFECT_DUMMY,
            ObjectGuid::EMPTY,
            ObjectGuid::EMPTY,
            false,
            false,
            true,
        )
        .is_ok()
    );
    assert!(
        crate::execution_session::validate_spell_effect_routes_with_script_like_cpp(
            &script_info,
            spell_effect_types::SPELL_EFFECT_SCRIPT_EFFECT,
            ObjectGuid::EMPTY,
            ObjectGuid::EMPTY,
            false,
            false,
            false,
        )
        .is_err()
    );
    assert!(
        crate::execution_session::validate_spell_effect_routes_with_script_like_cpp(
            &script_info,
            spell_effect_types::SPELL_EFFECT_SCRIPT_EFFECT,
            ObjectGuid::EMPTY,
            ObjectGuid::EMPTY,
            false,
            false,
            true,
        )
        .is_ok()
    );
}
