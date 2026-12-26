// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Generic `SpellScript` + `AuraScript` implementations (Shard A3 of A1..A4):
//! `spell_gen_default_count_pct_from_max_hp` through `spell_steal_essence_visual`
//! (`17` `ScriptName`s, `spell_generic.cpp:1032-1521`).

use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::generic_a1::{AURA_REMOVE_BY_DEFAULT, aura_cast_action, count_pct_from_max_health_i32};

// `spell_gen_create_lance` (`spell_generic.cpp:1071-1075`).
const SPELL_CREATE_LANCE_ALLIANCE: u32 = 63_914;
const SPELL_CREATE_LANCE_HORDE: u32 = 63_919;

// `spell_gen_dalaran_disguise` (`spell_generic.cpp:1107-1116`).
const SPELL_SUNREAVER_DISGUISE_TRIGGER: u32 = 69_672;
const SPELL_SUNREAVER_DISGUISE_FEMALE: u32 = 70_973;
const SPELL_SUNREAVER_DISGUISE_MALE: u32 = 70_974;
const SPELL_SILVER_COVENANT_DISGUISE_TRIGGER: u32 = 69_673;
const SPELL_SILVER_COVENANT_DISGUISE_FEMALE: u32 = 70_971;
const SPELL_SILVER_COVENANT_DISGUISE_MALE: u32 = 70_972;

// `spell_gen_decay_over_time_*` (`spell_generic.cpp:1210-1240`).
const SPELL_FUNGAL_DECAY: u32 = 32_065;
const SPELL_TAIL_STING: u32 = 36_659;
const FUNGAL_DECAY_AURA_DURATION_MS: i32 = 12_600;
const FUNGAL_DECAY_DEFAULT_MAX_STACKS: i32 = 9;
const TAIL_STING_DEFAULT_MAX_STACKS: i32 = 10;

// `spell_gen_defend` (`spell_generic.cpp:1241-1246`).
const SPELL_VISUAL_SHIELD_1: u32 = 63_130;
const DEFEND_MAX_VISUAL_SHIELDS: u32 = 3;

// `spell_gen_despawn_*` marker bit recorded in cast/aura runtime scratch.
const DESPAWN_REQUESTED_BIT: u32 = 1;

// `spell_gen_divine_storm_cd_reset` (`spell_generic.cpp:1366-1369`).
const SPELL_DIVINE_STORM: u32 = 53_385;

// `spell_ethereal_pet_*` / `spell_steal_essence_visual` (`spell_generic.cpp:1420-1431`).
const SAY_STEAL_ESSENCE: i32 = 1;
const SAY_CREATE_TOKEN: i32 = 2;
const SPELL_PROC_TRIGGER_ON_KILL_AURA: u32 = 50_051;
const SPELL_ETHEREAL_PET_AURA: u32 = 50_055;
const SPELL_CREATE_TOKEN: u32 = 50_063;
const SPELL_STEAL_ESSENCE_VISUAL: u32 = 50_101;

/// Register all `17` Shard-A3 generic `ScriptName` bindings into `reg`.
pub(super) fn register_a3(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script_with_args(
        "spell_gen_default_count_pct_from_max_hp",
        SpellScriptHandlerLikeCpp::new(&[Sh::OnHit], handle_count_pct_from_max_hp),
        ScriptArgsLikeCpp::I32(0),
    );
    reg.register_spell_script_with_args(
        "spell_gen_50pct_count_pct_from_max_hp",
        SpellScriptHandlerLikeCpp::new(&[Sh::OnHit], handle_count_pct_from_max_hp),
        ScriptArgsLikeCpp::I32(50),
    );
    reg.register_spell_script(
        "spell_gen_create_lance",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_create_lance),
    );
    reg.register_spell_script_with_args(
        "spell_gen_sunreaver_disguise",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_dalaran_disguise),
        ScriptArgsLikeCpp::SpellPair(
            SPELL_SUNREAVER_DISGUISE_FEMALE,
            SPELL_SUNREAVER_DISGUISE_MALE,
        ),
    );
    reg.register_spell_script_with_args(
        "spell_gen_silver_covenant_disguise",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_dalaran_disguise),
        ScriptArgsLikeCpp::SpellPair(
            SPELL_SILVER_COVENANT_DISGUISE_FEMALE,
            SPELL_SILVER_COVENANT_DISGUISE_MALE,
        ),
    );
    reg.register_spell_and_aura_script(
        "spell_gen_decay_over_time_fungal_decay",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterHit], handle_decay_over_time_spell),
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnProc, Ah::OnEffectApply],
            handle_decay_over_time_fungal_decay,
        ),
    );
    reg.register_spell_and_aura_script(
        "spell_gen_decay_over_time_tail_sting",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterHit], handle_decay_over_time_spell),
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnProc],
            handle_decay_over_time_tail_sting,
        ),
    );
    reg.register_aura_script(
        "spell_gen_defend",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectApply, Ah::OnEffectRemove], handle_defend),
    );
    register_a3_tail(reg);
}

fn register_a3_tail(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_gen_despawn_aura",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_despawn_aura),
    );
    reg.register_spell_script(
        "spell_gen_despawn_self",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_despawn_self),
    );
    reg.register_spell_script(
        "spell_gen_despawn_target",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_despawn_target),
    );
    reg.register_spell_script(
        "spell_gen_divine_storm_cd_reset",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_divine_storm_cd_reset),
    );
    reg.register_spell_script(
        "spell_gen_ds_flush_knockback",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_ds_flush_knockback),
    );
    reg.register_aura_script(
        "spell_ethereal_pet_aura",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc],
            handle_ethereal_pet_aura,
        ),
    );
    reg.register_spell_script(
        "spell_ethereal_pet_onsummon",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_ethereal_pet_onsummon),
    );
    reg.register_spell_script(
        "spell_ethereal_pet_aura_remove",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_ethereal_pet_aura_remove),
    );
    reg.register_aura_script(
        "spell_steal_essence_visual",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_steal_essence_visual),
    );
}

/// `spell_gen_default_count_pct_from_max_hp` / `spell_gen_50pct_count_pct_from_max_hp`
/// (`spell_generic.cpp:1032-1052`).
fn handle_count_pct_from_max_hp(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnHit {
        return;
    }
    let Some(max_health) = ctx.target.as_ref().map(|target| target.max_health) else {
        return;
    };
    let arg_pct = ctx.args.as_i32().unwrap_or(0);
    let pct = if arg_pct != 0 {
        arg_pct
    } else {
        ctx.hit_damage
    };
    ctx.hit_damage = count_pct_from_max_health_i32(max_health, pct);
}

/// `63845` - Create Lance (`spell_generic.cpp:1077-1105`).
fn handle_create_lance(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some((target_guid, is_horde)) = ctx.target.as_ref().and_then(|target| {
        (target.is_player && !target.guid.is_empty()).then_some((target.guid, target.team_is_horde))
    }) else {
        return;
    };
    let spell_id = if is_horde {
        SPELL_CREATE_LANCE_HORDE
    } else {
        SPELL_CREATE_LANCE_ALLIANCE
    };
    ctx.cast_triggered(ctx.caster.guid, target_guid, spell_id);
}

/// `spell_gen_sunreaver_disguise` / `spell_gen_silver_covenant_disguise`
/// (`spell_generic.cpp:1118-1171`).
fn handle_dalaran_disguise(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .and_then(|target| (target.is_player && !target.guid.is_empty()).then_some(target.guid))
    else {
        return;
    };
    let is_female = (ctx.state.flag_bits & 1) != 0 || ctx.effect_value == 1;
    let spell_id = match ctx.spell_id {
        SPELL_SUNREAVER_DISGUISE_TRIGGER => {
            if is_female {
                SPELL_SUNREAVER_DISGUISE_FEMALE
            } else {
                SPELL_SUNREAVER_DISGUISE_MALE
            }
        }
        SPELL_SILVER_COVENANT_DISGUISE_TRIGGER => {
            if is_female {
                SPELL_SILVER_COVENANT_DISGUISE_FEMALE
            } else {
                SPELL_SILVER_COVENANT_DISGUISE_MALE
            }
        }
        _ => match ctx.args.spell_pair() {
            Some((female_id, male_id)) => {
                if is_female {
                    female_id
                } else {
                    male_id
                }
            }
            None => ctx.spell_id,
        },
    };
    ctx.cast_triggered(ctx.caster.guid, target_guid, spell_id);
}

/// `spell_gen_decay_over_time_spell` (`spell_generic.cpp:1173-1185`).
fn handle_decay_over_time_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let Some((target_guid, current_stacks)) = ctx.target.as_ref().and_then(|target| {
        (!target.guid.is_empty()).then(|| (target.guid, target.aura_stacks(ctx.spell_id).max(1)))
    }) else {
        return;
    };
    let max_stacks = if ctx.effect_value > 1 {
        ctx.effect_value
    } else {
        match ctx.spell_id {
            SPELL_FUNGAL_DECAY => FUNGAL_DECAY_DEFAULT_MAX_STACKS,
            SPELL_TAIL_STING => TAIL_STING_DEFAULT_MAX_STACKS,
            _ => 1,
        }
    };
    let delta = max_stacks.saturating_sub(i32::from(current_stacks));
    if delta != 0 {
        ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
            target: target_guid,
            spell_id: ctx.spell_id,
            caster_filter: Some(ctx.caster.guid),
            delta,
        });
    }
}

fn handle_decay_over_time_common(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_spell_id != ctx.spell_id {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnProc => {
            ctx.prevent_default_action();
            ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                target: ctx.owner.guid,
                spell_id: ctx.spell_id,
                caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                delta: -1,
            });
        }
        _ => {}
    }
}

/// `32065` - Fungal Decay (`spell_generic.cpp:1217-1234`).
fn handle_decay_over_time_fungal_decay(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook == AuraHookKindLikeCpp::OnEffectApply && ctx.effect_index == 0 {
        if ctx.duration_ms == ctx.max_duration_ms {
            ctx.duration_ms = FUNGAL_DECAY_AURA_DURATION_MS;
            ctx.max_duration_ms = FUNGAL_DECAY_AURA_DURATION_MS;
            ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
                target: ctx.owner.guid,
                spell_id: ctx.spell_id,
                caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                duration_ms: FUNGAL_DECAY_AURA_DURATION_MS,
                refresh_max: true,
            });
        }
        return;
    }
    handle_decay_over_time_common(ctx, hook);
}

/// `36659` - Tail Sting (`spell_generic.cpp:1237-1239`).
fn handle_decay_over_time_tail_sting(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    handle_decay_over_time_common(ctx, hook);
}

/// `spell_gen_defend` (`spell_generic.cpp:1248-1315`).
fn handle_defend(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply if matches!(ctx.effect_index, 0 | 1) => {
            if ctx.caster_guid.is_empty() {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: owner_guid,
                    spell_id: ctx.spell_id,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
                return;
            }
            for idx in 0..DEFEND_MAX_VISUAL_SHIELDS {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: owner_guid,
                    spell_id: SPELL_VISUAL_SHIELD_1 + idx,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
            let stack_offset = u32::from(ctx.stack_amount.clamp(1, 3) - 1);
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_VISUAL_SHIELD_1 + stack_offset,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                None,
                Some(ctx.spell_id),
            ));
        }
        AuraHookKindLikeCpp::OnEffectRemove if matches!(ctx.effect_index, 0 | 1) => {
            for idx in 0..DEFEND_MAX_VISUAL_SHIELDS {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: owner_guid,
                    spell_id: SPELL_VISUAL_SHIELD_1 + idx,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
        }
        AuraHookKindLikeCpp::OnEffectRemove if ctx.effect_index == 2 => {
            let rider_guid = ctx
                .target
                .as_ref()
                .map(|unit| unit.guid)
                .filter(|guid| !guid.is_empty())
                .or_else(|| (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid));
            if let Some(rider) = rider_guid
                && rider != owner_guid
            {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: rider,
                    spell_id: ctx.spell_id,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
        }
        _ => {}
    }
}

/// `spell_gen_despawn_aura` (`spell_generic.cpp:1317-1329`).
fn handle_despawn_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || !ctx.owner.is_creature {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    ctx.with_runtime_state_mut(|st| {
        st.flag_bits |= DESPAWN_REQUESTED_BIT;
        st.guid_slots[0] = Some(owner_guid);
    });
}

/// `spell_gen_despawn_self` (`spell_generic.cpp:1332-1349`).
fn handle_despawn_self(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || !ctx.caster.is_creature
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    ctx.state.flag_bits |= DESPAWN_REQUESTED_BIT;
    ctx.state.guid_slot = Some(ctx.caster.guid);
}

/// `spell_gen_despawn_target` (`spell_generic.cpp:1351-1364`).
fn handle_despawn_target(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .and_then(|target| (target.is_creature && !target.guid.is_empty()).then_some(target.guid))
    else {
        return;
    };
    ctx.state.flag_bits |= DESPAWN_REQUESTED_BIT;
    ctx.state.guid_slot = Some(target_guid);
}

/// `70769` - Divine Storm! (`spell_generic.cpp:1372-1393`).
fn handle_divine_storm_cd_reset(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
        target: ctx.caster.guid,
        spell_id: SPELL_DIVINE_STORM,
    });
}

/// `spell_gen_ds_flush_knockback` (`spell_generic.cpp:1395-1417`).
fn handle_ds_flush_knockback(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    let Some((tx, ty, tz)) = ctx
        .target
        .as_ref()
        .map(|target| (target.x, target.y, target.z))
    else {
        return;
    };
    let distance = ctx.caster.distance_3d(tx, ty, tz);
    let horizontal_speed = 20.0_f32 + (40.0_f32 - distance);
    ctx.push_action(ScriptActionLikeCpp::KnockbackOrJump {
        target: ctx.caster.guid,
        horizontal_speed,
        vertical_speed: 8.0_f32,
        dest: None,
    });
}

/// `50051` - Ethereal Pet Aura (`spell_generic.cpp:1434-1463`).
fn handle_ethereal_pet_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            let level_diff = ctx
                .target
                .as_ref()
                .map(|target| ctx.owner.level.abs_diff(target.level));
            if level_diff.is_none_or(|diff| diff > 9) {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            ctx.prevent_default_action();
            let Some(minion_guid) = ctx.owner.pet_guid.filter(|guid| !guid.is_empty()) else {
                return;
            };
            let Some(proc_target_guid) = ctx
                .target
                .as_ref()
                .map(|target| target.guid)
                .filter(|guid| !guid.is_empty())
            else {
                return;
            };
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = SAY_STEAL_ESSENCE;
            });
            ctx.push_action(aura_cast_action(
                minion_guid,
                proc_target_guid,
                SPELL_STEAL_ESSENCE_VISUAL,
                0,
                None,
                None,
            ));
        }
        _ => {}
    }
}

/// `50052` - Ethereal Pet `onSummon` (`spell_generic.cpp:1466-1483`).
fn handle_ethereal_pet_onsummon(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty())
    else {
        return;
    };
    ctx.cast_triggered(target_guid, target_guid, SPELL_PROC_TRIGGER_ON_KILL_AURA);
}

/// `50055` - Ethereal Pet Aura Remove (`spell_generic.cpp:1486-1502`).
fn handle_ethereal_pet_aura_remove(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty())
    else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: target_guid,
        spell_id: SPELL_ETHEREAL_PET_AURA,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `50101` - Ethereal Pet `OnKill` Steal Essence (`spell_generic.cpp:1505-1521`).
fn handle_steal_essence_visual(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 0
        || ctx.caster_guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster_guid;
    ctx.push_action(aura_cast_action(
        caster_guid,
        caster_guid,
        SPELL_CREATE_TOKEN,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        None,
    ));
    if caster_guid.is_any_type_creature() {
        ctx.with_runtime_state_mut(|st| {
            st.i32_slots[0] = SAY_CREATE_TOKEN;
        });
    }
}
