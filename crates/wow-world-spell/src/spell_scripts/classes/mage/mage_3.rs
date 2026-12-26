// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Mage `SpellScript` + `AuraScript` implementations (part 3 of 3):
//! `spell_mage_incanters_flow` through `spell_mage_water_elemental_freeze`
//! (15 C++ classes / 13 `ScriptName` registrations from `spell_mage.cpp`).

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEFAULT, AURA_REMOVE_BY_EXPIRE, SPELL_MAGE_DRAGONHAWK_FORM,
    SPELL_MAGE_FINGERS_OF_FROST, SPELL_MAGE_GIRAFFE_FORM, SPELL_MAGE_INCANTERS_FLOW,
    SPELL_MAGE_LIVING_BOMB_EXPLOSION, SPELL_MAGE_LIVING_BOMB_PERIODIC,
    SPELL_MAGE_RADIANT_SPARK_PROC_BLOCKER, SPELL_MAGE_RAY_OF_FROST_BONUS,
    SPELL_MAGE_RAY_OF_FROST_FINGERS_OF_FROST, SPELL_MAGE_RING_OF_FROST_DUMMY,
    SPELL_MAGE_RING_OF_FROST_FREEZE, SPELL_MAGE_SERPENT_FORM, SPELL_MAGE_SHEEP_FORM,
    SPELL_MAGE_SQUIRREL_FORM, SPELL_MAGE_TOUCH_OF_THE_MAGI_EXPLODE, SPELL_MAGE_WORGEN_FORM,
    TRIGGERED_IGNORE_CAST_IN_PROGRESS, calculate_pct_i32, calculate_pct_u32, cast_triggered,
    cast_triggered_bp, cast_with_dest_flags, count_pct_from_max_health_i32, effective_self_caster,
    non_empty_target_guid,
};

/// `Incanter's Flow` (`116_267`) stack bounds (`1..=5`).
const INCANTERS_FLOW_MIN_STACKS: u8 = 1;
const INCANTERS_FLOW_MAX_STACKS: u8 = 5;

/// `SilvermoonPolymorph` (`spell_mage.cpp:1178-1216`).
const NPC_AUROSALIA: u32 = 18_744;
const POLYMORPH_VISUAL_RANGE: f32 = 30.0;
const POLYMORPH_FORMS: [u32; 6] = [
    SPELL_MAGE_SQUIRREL_FORM,
    SPELL_MAGE_GIRAFFE_FORM,
    SPELL_MAGE_SERPENT_FORM,
    SPELL_MAGE_DRAGONHAWK_FORM,
    SPELL_MAGE_WORGEN_FORM,
    SPELL_MAGE_SHEEP_FORM,
];

/// `Prismatic Barrier` (`235_450`) `EFFECT_5` default max-health shield percentage (`20%`).
const PRISMATIC_BARRIER_DEFAULT_MAX_HEALTH_PCT: i32 = 20;

/// `Radiant Spark` (`376_103`) `EFFECT_2` vulnerability debuff (`376_104`) and max stacks (`4`).
const SPELL_MAGE_RADIANT_SPARK_VULNERABILITY: u32 = 376_104;
const RADIANT_SPARK_DEFAULT_MAX_STACKS: u8 = 4;

/// `Ring of Frost` (`136_511` / `82_691`) runtime-state active flag and annulus radii.
const RING_OF_FROST_ACTIVE_FLAG: u32 = 1 << 0;
const RING_OF_FROST_INNER_RADIUS: f32 = 6.5;
const RING_OF_FROST_OUTER_RADIUS: f32 = 10.0;

/// `Supernova` (`157_980`) `EFFECT_0` default bonus damage percentage (`100%`) on primary target.
const SUPERNOVA_DEFAULT_PRIMARY_BONUS_PCT: i32 = 100;

/// `Touch of the Magi` (`210_824`) damage accumulation percentage (`25%`).
const TOUCH_OF_THE_MAGI_PCT: i32 = 25;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use AuraScriptHandlerLikeCpp as AuraH;
    use SpellHookKindLikeCpp as Sh;
    use SpellScriptHandlerLikeCpp as SpellH;

    reg.register_aura_script(
        "spell_mage_incanters_flow",
        AuraH::new(
            &[Ah::OnEffectPeriodic, Ah::AfterEffectRemove],
            handle_incanters_flow,
        ),
    );
    reg.register_spell_script(
        "spell_mage_living_bomb",
        SpellH::new(&[Sh::EffectHitTarget], handle_living_bomb),
    );
    reg.register_spell_script(
        "spell_mage_living_bomb_explosion",
        SpellH::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_living_bomb_explosion,
        ),
    );
    reg.register_aura_script(
        "spell_mage_living_bomb_periodic",
        AuraH::new(&[Ah::AfterEffectRemove], handle_living_bomb_periodic),
    );
    reg.register_spell_script(
        "spell_mage_polymorph_visual",
        SpellH::new(&[Sh::EffectHitTarget], handle_polymorph_visual),
    );
    reg.register_aura_script(
        "spell_mage_prismatic_barrier",
        AuraH::new(&[Ah::DoEffectCalcAmount], handle_prismatic_barrier),
    );
    reg.register_aura_script(
        "spell_mage_radiant_spark",
        AuraH::new(
            &[Ah::DoCheckEffectProc, Ah::OnEffectProc],
            handle_radiant_spark,
        ),
    );
    reg.register_spell_and_aura_script(
        "spell_mage_ray_of_frost",
        SpellH::new(&[Sh::OnHit], handle_ray_of_frost),
        AuraH::new(
            &[Ah::OnEffectPeriodic, Ah::AfterEffectRemove],
            handle_ray_of_frost_aura,
        ),
    );
    reg.register_aura_script(
        "spell_mage_ring_of_frost",
        AuraH::new(
            &[
                Ah::OnEffectApply,
                Ah::OnEffectPeriodic,
                Ah::AfterEffectRemove,
            ],
            handle_ring_of_frost,
        ),
    );
    reg.register_spell_and_aura_script(
        "spell_mage_ring_of_frost_freeze",
        SpellH::new(&[Sh::ObjectAreaTargetSelect], handle_ring_of_frost_freeze),
        AuraH::new(&[Ah::AfterEffectRemove], handle_ring_of_frost_freeze_aura),
    );
    reg.register_spell_script(
        "spell_mage_supernova",
        SpellH::new(&[Sh::EffectHitTarget], handle_supernova),
    );
    reg.register_aura_script(
        "spell_mage_touch_of_the_magi_aura",
        AuraH::new(
            &[Ah::OnEffectProc, Ah::AfterEffectRemove],
            handle_touch_of_the_magi_aura,
        ),
    );
    reg.register_spell_script(
        "spell_mage_water_elemental_freeze",
        SpellH::new(&[Sh::AfterHit], handle_water_elemental_freeze),
    );
}

/// `1463` - Incanter's Flow (`spell_mage.cpp:1069-1107`).
///
/// Tracks direction (`+1` ascending, `-1` descending) in
/// `AuraScriptRuntimeStateLikeCpp::i32_slots[0]`.
fn handle_incanters_flow(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if !ctx.owner.is_in_combat {
                return;
            }
            if ctx.owner.has_aura(SPELL_MAGE_INCANTERS_FLOW) {
                let stacks = ctx.owner.aura_stacks(SPELL_MAGE_INCANTERS_FLOW);
                let delta_opt = with_aura_script_state_mut_like_cpp(
                    owner_guid,
                    ctx.spell_id,
                    caster_key,
                    |st| {
                        let dir = if st.i32_slots[0] < 0 { -1 } else { 1 };
                        if (dir == -1 && stacks <= INCANTERS_FLOW_MIN_STACKS)
                            || (dir == 1 && stacks >= INCANTERS_FLOW_MAX_STACKS)
                        {
                            st.i32_slots[0] = -dir;
                            None
                        } else {
                            st.i32_slots[0] = dir;
                            Some(dir)
                        }
                    },
                );
                if let Some(delta) = delta_opt {
                    ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                        target: owner_guid,
                        spell_id: SPELL_MAGE_INCANTERS_FLOW,
                        caster_filter: None,
                        delta,
                    });
                }
            } else {
                ctx.push_action(cast_triggered(
                    owner_guid,
                    owner_guid,
                    SPELL_MAGE_INCANTERS_FLOW,
                ));
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, caster_key);
        }
        _ => {}
    }
}

/// `44_457` - Living Bomb (`spell_mage.cpp:1109-1127`).
fn handle_living_bomb(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
        return;
    };
    ctx.push_action(cast_triggered_bp(
        ctx.caster.guid,
        target_guid,
        SPELL_MAGE_LIVING_BOMB_PERIODIC,
        [None, None, Some(1)],
        None,
    ));
}

/// `44_461` - Living Bomb (explosion) (`spell_mage.cpp:1129-1153`).
fn handle_living_bomb_explosion(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            if let Some(expl_target) = non_empty_target_guid(ctx.target.as_ref())
                .or_else(|| ctx.state.guid_slot.filter(|g| !g.is_empty()))
            {
                ctx.target_list.retain(|&guid| guid != expl_target);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            let spread_flag = if ctx.state.i32_slots[0] > 0 {
                ctx.state.i32_slots[0]
            } else {
                ctx.effect_value
            };
            if spread_flag <= 0 {
                return;
            }
            let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
                return;
            };
            ctx.push_action(cast_triggered_bp(
                ctx.caster.guid,
                target_guid,
                SPELL_MAGE_LIVING_BOMB_PERIODIC,
                [None, None, Some(0)],
                None,
            ));
        }
        _ => {}
    }
}

/// `217_694` - Living Bomb (periodic) (`spell_mage.cpp:1155-1176`).
fn handle_living_bomb_periodic(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 2
        || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE
        || ctx.caster_guid.is_empty()
    {
        return;
    }
    ctx.push_action(cast_triggered_bp(
        ctx.caster_guid,
        ctx.owner.guid,
        SPELL_MAGE_LIVING_BOMB_EXPLOSION,
        [Some(ctx.amount), None, None],
        None,
    ));
}

/// `32_826` - Polymorph (Visual) (`spell_mage.cpp:1178-1216`).
fn handle_polymorph_visual(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_valid_aurosalia)) = ctx.target.as_ref().map(|target| {
        let valid = !target.guid.is_empty()
            && target.is_creature
            && target.entry == NPC_AUROSALIA
            && ctx.caster.distance_3d(target.x, target.y, target.z) <= POLYMORPH_VISUAL_RANGE;
        (target.guid, valid)
    }) else {
        return;
    };
    if is_valid_aurosalia {
        let idx = rand::thread_rng().gen_range(0..POLYMORPH_FORMS.len());
        ctx.cast_triggered(target_guid, target_guid, POLYMORPH_FORMS[idx]);
    }
}

/// `235_450` - Prismatic Barrier (`spell_mage.cpp:1218-1237`).
fn handle_prismatic_barrier(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 0 {
        return;
    }
    ctx.can_be_recalculated = false;
    if !ctx.caster_guid.is_empty() {
        let pct = if (1..=100).contains(&ctx.amount) {
            ctx.amount
        } else {
            PRISMATIC_BARRIER_DEFAULT_MAX_HEALTH_PCT
        };
        ctx.amount = count_pct_from_max_health_i32(ctx.owner.max_health, pct);
    }
}

/// `376_103` - Radiant Spark (`spell_mage.cpp:1239-1267`).
fn handle_radiant_spark(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 2 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            let blocked = ctx
                .target
                .as_ref()
                .unwrap_or(&ctx.owner)
                .has_aura(SPELL_MAGE_RADIANT_SPARK_PROC_BLOCKER);
            if blocked {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            let (proc_target_guid, has_blocker, vuln_stacks) = {
                let target = ctx.target.as_ref().unwrap_or(&ctx.owner);
                (
                    target.guid,
                    target.has_aura(SPELL_MAGE_RADIANT_SPARK_PROC_BLOCKER),
                    target.aura_stacks(SPELL_MAGE_RADIANT_SPARK_VULNERABILITY),
                )
            };
            if has_blocker {
                ctx.prevent_default_action();
                return;
            }
            let max_stacks = u8::try_from(ctx.amount)
                .ok()
                .filter(|&v| v > 0)
                .unwrap_or(RADIANT_SPARK_DEFAULT_MAX_STACKS);
            if vuln_stacks >= max_stacks {
                ctx.prevent_default_action();
                let owner_guid = ctx.owner.guid;
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: proc_target_guid,
                    spell_id: SPELL_MAGE_RADIANT_SPARK_VULNERABILITY,
                    caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
                ctx.push_action(cast_triggered(
                    owner_guid,
                    owner_guid,
                    SPELL_MAGE_RADIANT_SPARK_PROC_BLOCKER,
                ));
            }
        }
        _ => {}
    }
}

/// `205_021` - Ray of Frost `SpellScript` half (`spell_mage.cpp:1269-1287`).
fn handle_ray_of_frost(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnHit {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if !caster_guid.is_empty() {
        ctx.push_action(cast_with_dest_flags(
            caster_guid,
            caster_guid,
            SPELL_MAGE_RAY_OF_FROST_FINGERS_OF_FROST,
            None,
            TRIGGERED_IGNORE_CAST_IN_PROGRESS,
            None,
        ));
    }
}

/// `205_021` - Ray of Frost `AuraScript` half (`spell_mage.cpp:1289-1316`).
fn handle_ray_of_frost_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_guid = ctx.caster_guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if caster_guid.is_empty() {
                return;
            }
            let tick_number =
                with_aura_script_state_mut_like_cpp(owner_guid, ctx.spell_id, caster_guid, |st| {
                    st.i32_slots[0] = st.i32_slots[0].saturating_add(1);
                    st.i32_slots[0]
                });
            if tick_number > 1 {
                ctx.push_action(cast_triggered(
                    caster_guid,
                    caster_guid,
                    SPELL_MAGE_RAY_OF_FROST_BONUS,
                ));
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, caster_guid);
            if !caster_guid.is_empty() {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: caster_guid,
                    spell_id: SPELL_MAGE_RAY_OF_FROST_FINGERS_OF_FROST,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
        }
        _ => {}
    }
}

/// `136_511` - Ring of Frost (`spell_mage.cpp:1318-1371`).
///
/// Tracks the latest Ring of Frost minion GUID (`guid_slots[0]`) and position
/// (`f32_slots`) in `AuraScriptRuntimeStateLikeCpp`.
fn handle_ring_of_frost(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            let minion_guid = non_empty_target_guid(ctx.target.as_ref())
                .or_else(|| ctx.owner.pet_guid.filter(|g| !g.is_empty()));
            let pos = ctx
                .target
                .as_ref()
                .map_or([ctx.owner.x, ctx.owner.y, ctx.owner.z, ctx.owner.o], |t| {
                    [t.x, t.y, t.z, t.o]
                });
            with_aura_script_state_mut_like_cpp(owner_guid, ctx.spell_id, caster_key, |st| {
                st.guid_slots[0] = minion_guid;
                st.f32_slots = pos;
                st.flag_bits = if minion_guid.is_some() {
                    RING_OF_FROST_ACTIVE_FLAG
                } else {
                    0
                };
            });
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            let Some(st) = get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, caster_key)
            else {
                return;
            };
            if (st.flag_bits & RING_OF_FROST_ACTIVE_FLAG) != 0 && st.guid_slots[0].is_some() {
                let [rx, ry, rz, _] = st.f32_slots;
                ctx.push_action(cast_with_dest_flags(
                    owner_guid,
                    ObjectGuid::EMPTY,
                    SPELL_MAGE_RING_OF_FROST_FREEZE,
                    Some((rx, ry, rz)),
                    TRIGGERED_FULL_MASK_LIKE_CPP,
                    None,
                ));
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, caster_key);
        }
        _ => {}
    }
}

/// Exact C++ annulus and immunity predicate for `82_691` (`spell_mage.cpp:1388-1394`).
pub(crate) fn ring_of_frost_target_eligible(
    target: &UnitScriptSnapshotLikeCpp,
    dest: (f32, f32, f32),
    out_radius: f32,
) -> bool {
    if !target.guid.is_unit()
        || target.has_aura(SPELL_MAGE_RING_OF_FROST_DUMMY)
        || target.has_aura(SPELL_MAGE_RING_OF_FROST_FREEZE)
    {
        return false;
    }
    let dist = target.distance_3d(dest.0, dest.1, dest.2);
    (RING_OF_FROST_INNER_RADIUS..=out_radius).contains(&dist)
}

/// `82_691` - Ring of Frost Freeze `SpellScript` half (`spell_mage.cpp:1373-1401`).
fn handle_ring_of_frost_freeze(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    ctx.target_list.retain(ObjectGuid::is_unit);
    let dest = ctx.expl_dest.or(ctx.hit_dest);
    let out_radius = if ctx.state.f32_slots[0] > 0.0 {
        ctx.state.f32_slots[0]
    } else {
        RING_OF_FROST_OUTER_RADIUS
    };
    if let Some(target) = ctx.target.as_ref()
        && !target.guid.is_empty()
    {
        let excluded = target.has_aura(SPELL_MAGE_RING_OF_FROST_DUMMY)
            || target.has_aura(SPELL_MAGE_RING_OF_FROST_FREEZE)
            || dest.is_some_and(|dest_pos| {
                !ring_of_frost_target_eligible(target, dest_pos, out_radius)
            });
        if excluded {
            let excluded_guid = target.guid;
            ctx.target_list.retain(|&guid| guid != excluded_guid);
        }
    }
}

/// `82_691` - Ring of Frost Freeze `AuraScript` half (`spell_mage.cpp:1403-1421`).
fn handle_ring_of_frost_freeze_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 0
        || ctx.remove_mode == AURA_REMOVE_BY_EXPIRE
        || ctx.caster_guid.is_empty()
    {
        return;
    }
    ctx.push_action(cast_triggered(
        ctx.caster_guid,
        ctx.owner.guid,
        SPELL_MAGE_RING_OF_FROST_DUMMY,
    ));
}

/// `157_980` - Supernova (`spell_mage.cpp:1423-1440`).
fn handle_supernova(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
        return;
    };
    let expl_target = ctx
        .state
        .guid_slot
        .filter(|g| !g.is_empty())
        .or_else(|| ctx.target_list.first().copied().filter(|g| !g.is_empty()))
        .unwrap_or(target_guid);
    if target_guid == expl_target && ctx.hit_damage > 0 {
        let bonus_pct = if ctx.effect_value > 0 {
            ctx.effect_value
        } else {
            SUPERNOVA_DEFAULT_PRIMARY_BONUS_PCT
        };
        let bonus = calculate_pct_i32(ctx.hit_damage, bonus_pct);
        ctx.hit_damage = ctx.hit_damage.saturating_add(bonus);
    }
}

/// `210_824` - Touch of the Magi (Aura) (`spell_mage.cpp:1442-1479`).
fn handle_touch_of_the_magi_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_guid = ctx.caster_guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectProc => {
            if caster_guid.is_empty() {
                return;
            }
            if let Some(attacker) = ctx.target.as_ref()
                && !attacker.guid.is_empty()
                && attacker.guid != caster_guid
            {
                return;
            }
            let extra = calculate_pct_u32(ctx.proc_damage, TOUCH_OF_THE_MAGI_PCT);
            if extra == 0 {
                return;
            }
            let extra_i32 = i32::try_from(extra).unwrap_or(i32::MAX);
            let current_amt = ctx.amount;
            let new_amount =
                with_aura_script_state_mut_like_cpp(owner_guid, ctx.spell_id, caster_guid, |st| {
                    let base = if st.i32_slots[0] > 0 {
                        st.i32_slots[0]
                    } else {
                        current_amt
                    };
                    let next = base.saturating_add(extra_i32);
                    st.i32_slots[0] = next;
                    next
                });
            ctx.amount = new_amount;
            ctx.push_action(ScriptActionLikeCpp::ChangeAuraEffectAmount {
                target: owner_guid,
                spell_id: ctx.spell_id,
                effect_index: 0,
                new_amount,
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let stored = get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, caster_guid)
                .map_or(0, |st| st.i32_slots[0]);
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, caster_guid);
            let amount = if ctx.amount != 0 { ctx.amount } else { stored };
            if amount == 0 || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE || caster_guid.is_empty() {
                return;
            }
            ctx.push_action(cast_triggered_bp(
                caster_guid,
                owner_guid,
                SPELL_MAGE_TOUCH_OF_THE_MAGI_EXPLODE,
                [Some(amount), None, None],
                None,
            ));
        }
        _ => {}
    }
}

/// `33_395` - Water Elemental's Freeze (`spell_mage.cpp:1481-1502`).
fn handle_water_elemental_freeze(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let Some(owner_guid) = ctx
        .original_caster_guid
        .filter(|g| !g.is_empty())
        .or_else(|| ctx.state.guid_slot.filter(|g| !g.is_empty()))
    else {
        return;
    };
    ctx.cast_triggered(owner_guid, owner_guid, SPELL_MAGE_FINGERS_OF_FROST);
}
