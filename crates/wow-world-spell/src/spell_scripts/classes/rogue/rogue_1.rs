// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Rogue `SpellScript` + `AuraScript` implementations (part 1 of 2):
//! `spell_rog_backstab` through `spell_rog_prey_on_the_weak`
//! (14 `ScriptName` registrations across 15 C++ classes from `spell_rogue.cpp`).

use rand::Rng;
use wow_constants::SpellCastResult;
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
    AURA_REMOVE_BY_DEFAULT, SPELL_ROGUE_BLACKJACK, SPELL_ROGUE_BLACKJACK_TALENT,
    SPELL_ROGUE_BLADE_FLURRY, SPELL_ROGUE_BLADE_FLURRY_EXTRA_ATTACK, SPELL_ROGUE_CHEAT_DEATH_DUMMY,
    SPELL_ROGUE_CHEATED_DEATH, SPELL_ROGUE_CHEATING_DEATH,
    SPELL_ROGUE_HONOR_AMONG_THIEVES_ENERGIZE, SPELL_ROGUE_KILLING_SPREE,
    SPELL_ROGUE_KILLING_SPREE_DMG_BUFF, SPELL_ROGUE_KILLING_SPREE_TELEPORT,
    SPELL_ROGUE_KILLING_SPREE_WEAPON_DMG, SPELL_ROGUE_MAIN_GAUCHE, SPELL_ROGUE_PREY_ON_THE_WEAK,
    SPELL_ROGUE_PREY_ON_THE_WEAK_TALENT, SPELL_ROGUE_SLICE_AND_DICE, SPELL_ROGUE_T5_2P_SET_BONUS,
    T5_2P_BONUS_PER_COMBO_POINT, aura_cast_triggered, aura_cast_with_flags,
    caster_snapshot_has_aura, count_pct_from_max_health_u64, effective_self_caster,
    finishing_move_cp_cost, is_finishing_move_spell_id, push_guid_to_ring, read_guids_from_ring,
};

/// C++ `TriggerCastFlags` for `spell_rog_cheat_death` (`SpellDefines.h:247,260`).
const TRIGGERED_IGNORE_CAST_IN_PROGRESS: u32 = 0x0000_0020;
const TRIGGERED_DONT_REPORT_CAST_ERROR: u32 = 0x0004_0000;

/// Backstab (`53`) `EFFECT_3` default behind-target damage bonus percentage (`20%`).
const BACKSTAB_DEFAULT_BEHIND_BONUS_PCT: i32 = 20;
/// Cheat Death (`31230`) `EFFECT_1` default health restoration percentage (`7%`).
const CHEAT_DEATH_DEFAULT_HEALTH_PCT: i32 = 7;
/// Grand Melee (`193358`) `EFFECT_0` default Slice and Dice seconds per combo point (`2s`).
const GRAND_MELEE_DEFAULT_SEC_PER_CP: i32 = 2;

/// Runtime scratch bit marking an active `Killing Spree` (`51690`) aura instance.
const KILLING_SPREE_ACTIVE_BIT: u32 = 1 << 0;
/// Per-cast scratch bit marking `Deadly Poison` 5-stack off-weapon poison proc.
const DEADLY_POISON_FIVE_STACK_PROC_BIT: u32 = 1 << 0;

/// Deadly Poison aura & proc spell IDs (`2818` family, never re-procced by `spell_rog_deadly_poison`).
const DEADLY_POISON_AURA_IDS: [u32; 9] = [
    2_818, 2_819, 11_353, 11_354, 25_349, 26_968, 27_187, 57_969, 57_970,
];

/// Non-Deadly rogue poison buff -> combat proc spell fallback table when an
/// explicit off-weapon combat enchantment spell ID is not supplied via `effect_value`.
const ROGUE_SECONDARY_POISON_PROCS: [(u32, u32); 4] = [
    (315_584, 315_585), // Instant Poison -> Instant Poison proc
    (8_679, 8_680),     // Wound Poison -> Wound Poison proc
    (3_408, 3_409),     // Crippling Poison -> Crippling Poison proc
    (5_761, 5_760),     // Mind-Numbing / Numbing Poison -> proc
];

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    register_a_through_h(reg);
    register_k_through_p(reg);
}

fn register_a_through_h(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_rog_backstab",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_backstab),
    );
    reg.register_aura_script(
        "spell_rog_blackjack",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_blackjack),
    );
    reg.register_aura_script(
        "spell_rog_blade_flurry",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc, Ah::AfterEffectRemove],
            handle_blade_flurry,
        ),
    );
    reg.register_aura_script(
        "spell_rog_cheat_death",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectAbsorbOverkill], handle_cheat_death),
    );
    reg.register_spell_script(
        "spell_rog_deadly_poison",
        SpellScriptHandlerLikeCpp::new(&[Sh::BeforeHit, Sh::AfterHit], handle_deadly_poison),
    );
    reg.register_spell_script(
        "spell_rog_envenom",
        SpellScriptHandlerLikeCpp::new(&[Sh::CalcDamage], handle_envenom),
    );
    reg.register_spell_script(
        "spell_rog_eviscerate",
        SpellScriptHandlerLikeCpp::new(&[Sh::CalcDamage], handle_eviscerate),
    );
    reg.register_aura_script(
        "spell_rog_grand_melee",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckProc, Ah::OnEffectProc], handle_grand_melee),
    );
    reg.register_aura_script(
        "spell_rog_honor_among_thieves",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_honor_among_thieves),
    );
}

fn register_k_through_p(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_and_aura_script(
        "spell_rog_killing_spree",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_killing_spree,
        ),
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::AfterEffectApply,
                Ah::OnEffectPeriodic,
                Ah::AfterEffectRemove,
            ],
            handle_killing_spree_aura,
        ),
    );
    reg.register_aura_script(
        "spell_rog_kingsbane",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckEffectProc], handle_kingsbane),
    );
    reg.register_aura_script(
        "spell_rog_mastery_main_gauche",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc],
            handle_mastery_main_gauche,
        ),
    );
    reg.register_spell_script(
        "spell_rog_pickpocket",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast], handle_pickpocket),
    );
    reg.register_aura_script(
        "spell_rog_prey_on_the_weak",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectApply], handle_prey_on_the_weak),
    );
}

/// Exact C++ `WorldObject::isInBack(other, M_PI)` (`Object.cpp:1332-1335` +
/// `Position::HasInArc`, `Position.cpp:99-116`): true iff `other` lies strictly
/// outside `victim`'s front `M_PI` arc (`±pi/2` of `victim.o`).
fn unit_is_in_back(victim: &UnitScriptSnapshotLikeCpp, other: &UnitScriptSnapshotLikeCpp) -> bool {
    if victim.guid == other.guid && !victim.guid.is_empty() {
        return false;
    }
    let dx = other.x - victim.x;
    let dy = other.y - victim.y;
    if dx * dx + dy * dy < 1e-6 {
        return false;
    }
    let angle = dy.atan2(dx);
    let diff = (angle - victim.o).rem_euclid(std::f32::consts::TAU);
    diff > std::f32::consts::FRAC_PI_2 && diff < 3.0 * std::f32::consts::FRAC_PI_2
}

/// 53 - Backstab (`spell_rogue.cpp:106-132`).
fn handle_backstab(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let is_behind = ctx
        .target
        .as_ref()
        .is_some_and(|hit_unit| unit_is_in_back(hit_unit, &ctx.caster));
    if !is_behind {
        return;
    }
    let bonus_pct = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        BACKSTAB_DEFAULT_BEHIND_BONUS_PCT
    };
    let curr = f64::from(ctx.hit_damage);
    let boosted = curr + curr * f64::from(bonus_pct) / 100.0;
    ctx.hit_damage = boosted as i32;
}

/// 379005 - Blackjack, called by Sap (`6770`) and Blind (`2094`) (`spell_rogue.cpp:136-154`).
fn handle_blackjack(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    if caster_snapshot_has_aura(ctx, SPELL_ROGUE_BLACKJACK_TALENT) {
        let caster_guid = ctx.caster_guid;
        let target_guid = ctx.owner.guid;
        aura_cast_triggered(ctx, caster_guid, target_guid, SPELL_ROGUE_BLACKJACK, None);
    }
}

/// 13877, 33735 - Blade Flurry (`spell_rogue.cpp:157-192`).
fn handle_blade_flurry(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            let nearby_target = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty() && *g != ctx.owner.guid);
            if let Some(target_guid) = nearby_target
                && ctx.proc_damage > 0
            {
                with_aura_script_state_mut_like_cpp(
                    ctx.owner.guid,
                    ctx.spell_id,
                    caster_key,
                    |st| {
                        st.guid_slots[0] = Some(target_guid);
                    },
                );
            } else {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            ctx.prevent_default_action();
            if ctx.proc_damage == 0 {
                return;
            }
            let stored_target =
                get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key)
                    .and_then(|st| st.guid_slots[0])
                    .filter(|g| !g.is_empty() && *g != ctx.owner.guid);
            let proc_target = stored_target.or_else(|| {
                ctx.target
                    .as_ref()
                    .map(|t| t.guid)
                    .filter(|g| !g.is_empty() && *g != ctx.owner.guid)
            });
            let Some(target_guid) = proc_target else {
                return;
            };
            let owner_guid = ctx.owner.guid;
            let bp0 = i32::try_from(ctx.proc_damage).unwrap_or(i32::MAX);
            let trig_aura = if ctx.spell_id == 0 {
                SPELL_ROGUE_BLADE_FLURRY
            } else {
                ctx.spell_id
            };
            aura_cast_with_flags(
                ctx,
                owner_guid,
                target_guid,
                SPELL_ROGUE_BLADE_FLURRY_EXTRA_ATTACK,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                Some(bp0),
                Some(trig_aura),
            );
        }
        AuraHookKindLikeCpp::AfterEffectRemove if ctx.effect_index == 0 => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key);
        }
        _ => {}
    }
}

/// 31230 - Cheat Death (`spell_rogue.cpp:195-225`).
///
/// On a lethal blow (`OnEffectAbsorbOverkill`, `EFFECT_0`):
/// - Rejects absorb (`absorbed_amount = 0`) if `SPELL_ROGUE_CHEATED_DEATH` (`45181`) is active.
/// - Otherwise prevents default action, casts `31231` (`CHEAT_DEATH_DUMMY`),
///   `45181` (`CHEATED_DEATH`), and `45182` (`CHEATING_DEATH` damage-reduction proc),
///   and brings the Rogue's health to `EFFECT_1`% of max health (default `7%`).
fn handle_cheat_death(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectAbsorbOverkill || ctx.effect_index != 0 {
        return;
    }
    if ctx.absorb_damage == 0
        || ctx.owner.health == 0
        || ctx.owner.max_health == 0
        || u64::from(ctx.absorb_damage) < ctx.owner.health
    {
        ctx.absorbed_amount = 0;
        return;
    }
    if ctx.owner.has_aura(SPELL_ROGUE_CHEATED_DEATH) {
        ctx.absorbed_amount = 0;
        return;
    }

    ctx.prevent_default_action();

    let pct = if (1..=100).contains(&ctx.amount) {
        ctx.amount
    } else {
        CHEAT_DEATH_DEFAULT_HEALTH_PCT
    };
    let target_health = count_pct_from_max_health_u64(ctx.owner.max_health, pct).max(1);
    let owner_guid = ctx.owner.guid;

    aura_cast_with_flags(
        ctx,
        owner_guid,
        owner_guid,
        SPELL_ROGUE_CHEAT_DEATH_DUMMY,
        TRIGGERED_IGNORE_CAST_IN_PROGRESS | TRIGGERED_DONT_REPORT_CAST_ERROR,
        None,
        None,
    );
    aura_cast_with_flags(
        ctx,
        owner_guid,
        owner_guid,
        SPELL_ROGUE_CHEATED_DEATH,
        TRIGGERED_DONT_REPORT_CAST_ERROR,
        None,
        None,
    );
    aura_cast_with_flags(
        ctx,
        owner_guid,
        owner_guid,
        SPELL_ROGUE_CHEATING_DEATH,
        TRIGGERED_DONT_REPORT_CAST_ERROR,
        None,
        None,
    );

    if ctx.owner.health < target_health {
        ctx.absorbed_amount = ctx.absorb_damage;
        let heal_delta = i64::try_from(target_health - ctx.owner.health).unwrap_or(i64::MAX);
        ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
            target: owner_guid,
            delta: heal_delta,
        });
    } else {
        let excess = u32::try_from(ctx.owner.health - target_health).unwrap_or(u32::MAX);
        ctx.absorbed_amount = ctx.absorb_damage.saturating_sub(excess);
    }
}

const fn is_deadly_poison_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        2_818
            | 2_819
            | 2_823
            | 2_824
            | 11_353
            | 11_354
            | 11_355
            | 11_356
            | 25_349
            | 25_351
            | 26_967
            | 26_968
            | 27_186
            | 27_187
            | 57_969
            | 57_970
            | 57_972
            | 57_973
    )
}

/// 2818 - Deadly Poison (`spell_rogue.cpp:228-308`).
fn handle_deadly_poison(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    // C++ `Load()`: `GetCaster()->GetTypeId() == TYPEID_PLAYER && GetCastItem()`.
    if !ctx.caster.is_player || ctx.cast_item_guid.is_none() {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::BeforeHit => {
            let max_stacks = ctx.target.as_ref().map_or(0u8, |target| {
                DEADLY_POISON_AURA_IDS
                    .iter()
                    .map(|&id| target.aura_stacks(id))
                    .max()
                    .unwrap_or(0)
            });
            ctx.state.i32_slots[0] = i32::from(max_stacks);
        }
        SpellHookKindLikeCpp::AfterHit => {
            if ctx.state.i32_slots[0] < 5 {
                return;
            }
            let Some(target_guid) = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty())
            else {
                return;
            };
            ctx.state.flag_bits |= DEADLY_POISON_FIVE_STACK_PROC_BIT;

            let other_poison_spell = u32::try_from(ctx.effect_value)
                .ok()
                .filter(|&id| id > 0)
                .or_else(|| {
                    ROGUE_SECONDARY_POISON_PROCS
                        .iter()
                        .find_map(|&(buff_id, proc_id)| {
                            ctx.caster.has_aura(buff_id).then_some(proc_id)
                        })
                });
            let Some(proc_spell_id) = other_poison_spell else {
                return;
            };
            // C++: "Do not reproc deadly".
            if is_deadly_poison_spell(proc_spell_id) {
                return;
            }
            let caster_guid = ctx.caster.guid;
            ctx.cast_triggered(caster_guid, target_guid, proc_spell_id);
        }
        _ => {}
    }
}

/// Shared combo-point + T5 2P (`37169`) `CalcDamage` scaling for `Envenom` and `Eviscerate`.
fn apply_finisher_t5_damage_scaling(ctx: &mut SpellScriptCtxLikeCpp<'_>) {
    let cp = i32::from(ctx.caster.combo_points);
    let flat_mod = if ctx.caster.has_aura(SPELL_ROGUE_T5_2P_SET_BONUS) {
        if ctx.effect_value > 0 {
            ctx.effect_value
        } else {
            T5_2P_BONUS_PER_COMBO_POINT
        }
    } else {
        0
    };
    ctx.hit_damage = ctx.hit_damage.saturating_add(flat_mod).saturating_mul(cp);
}

/// 32645 - Envenom (`spell_rogue.cpp:311-325`).
fn handle_envenom(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CalcDamage {
        return;
    }
    apply_finisher_t5_damage_scaling(ctx);
}

/// 196819 - Eviscerate (`spell_rogue.cpp:328-342`).
fn handle_eviscerate(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CalcDamage {
        return;
    }
    apply_finisher_t5_damage_scaling(ctx);
}

/// 193358 - Grand Melee (`spell_rogue.cpp:345-382`).
fn handle_grand_melee(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            ctx.allow_proc = is_finishing_move_spell_id(ctx.proc_spell_id);
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            let Some(spent_cp) = finishing_move_cp_cost(ctx) else {
                return;
            };
            let sec_per_cp = if ctx.amount > 0 {
                ctx.amount
            } else {
                GRAND_MELEE_DEFAULT_SEC_PER_CP
            };
            let add_ms = sec_per_cp.saturating_mul(spent_cp).saturating_mul(1_000);
            let owner_guid = ctx.owner.guid;
            if ctx.owner.has_aura(SPELL_ROGUE_SLICE_AND_DICE) {
                let next_dur = ctx.duration_ms.max(0).saturating_add(add_ms);
                ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
                    target: owner_guid,
                    spell_id: SPELL_ROGUE_SLICE_AND_DICE,
                    caster_filter: None,
                    duration_ms: next_dur,
                    refresh_max: false,
                });
            } else {
                ctx.push_action(ScriptActionLikeCpp::AddAura {
                    caster: owner_guid,
                    target: owner_guid,
                    spell_id: SPELL_ROGUE_SLICE_AND_DICE,
                    duration_ms: Some(add_ms),
                    stacks: None,
                });
            }
        }
        _ => {}
    }
}

/// 198031 - Honor Among Thieves (`spell_rogue.cpp:386-405`).
fn handle_honor_among_thieves(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    let trig_aura = Some(ctx.spell_id);
    aura_cast_triggered(
        ctx,
        owner_guid,
        owner_guid,
        SPELL_ROGUE_HONOR_AMONG_THIEVES_ENERGIZE,
        trig_aura,
    );
}

/// 51690 - Killing Spree `SpellScript` half (`spell_rogue.cpp:463-483`).
fn handle_killing_spree(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            if ctx.target_list.is_empty() || ctx.caster.vehicle_guid.is_some_and(|g| !g.is_empty())
            {
                ctx.target_list.clear();
                ctx.reject_cast(SpellCastResult::OutOfRange as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            let Some(target_guid) = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty())
            else {
                return;
            };
            let caster_guid = ctx.caster.guid;
            let aura_active = ctx.caster.has_aura(SPELL_ROGUE_KILLING_SPREE)
                || get_aura_script_state_like_cpp(
                    caster_guid,
                    SPELL_ROGUE_KILLING_SPREE,
                    caster_guid,
                )
                .is_some_and(|st| (st.flag_bits & KILLING_SPREE_ACTIVE_BIT) != 0);
            if !aura_active {
                return;
            }
            with_aura_script_state_mut_like_cpp(
                caster_guid,
                SPELL_ROGUE_KILLING_SPREE,
                caster_guid,
                |st| {
                    st.flag_bits |= KILLING_SPREE_ACTIVE_BIT;
                    push_guid_to_ring(&mut st.ring_i32, target_guid);
                },
            );
        }
        _ => {}
    }
}

/// 51690 - Killing Spree `AuraScript` half (`spell_rogue.cpp:408-461`).
fn handle_killing_spree_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            with_aura_script_state_mut_like_cpp(
                owner_guid,
                SPELL_ROGUE_KILLING_SPREE,
                caster_key,
                |st| {
                    st.flag_bits |= KILLING_SPREE_ACTIVE_BIT;
                },
            );
            aura_cast_triggered(
                ctx,
                owner_guid,
                owner_guid,
                SPELL_ROGUE_KILLING_SPREE_DMG_BUFF,
                None,
            );
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            let chosen = with_aura_script_state_mut_like_cpp(
                owner_guid,
                SPELL_ROGUE_KILLING_SPREE,
                caster_key,
                |st| {
                    let valid: Vec<ObjectGuid> = read_guids_from_ring(&st.ring_i32)
                        .into_iter()
                        .filter(|g| !g.is_empty())
                        .collect();
                    st.ring_i32.clear();
                    for &guid in &valid {
                        push_guid_to_ring(&mut st.ring_i32, guid);
                    }
                    if valid.is_empty() {
                        None
                    } else {
                        let idx = rand::thread_rng().gen_range(0..valid.len());
                        Some(valid[idx])
                    }
                },
            );
            if let Some(target_guid) = chosen {
                aura_cast_triggered(
                    ctx,
                    owner_guid,
                    target_guid,
                    SPELL_ROGUE_KILLING_SPREE_TELEPORT,
                    None,
                );
                aura_cast_triggered(
                    ctx,
                    owner_guid,
                    target_guid,
                    SPELL_ROGUE_KILLING_SPREE_WEAPON_DMG,
                    None,
                );
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(owner_guid, SPELL_ROGUE_KILLING_SPREE, caster_key);
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: SPELL_ROGUE_KILLING_SPREE_DMG_BUFF,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}

/// 385627 - Kingsbane (`spell_rogue.cpp:486-497`).
fn handle_kingsbane(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckEffectProc || ctx.effect_index != 4 {
        return;
    }
    ctx.allow_proc = ctx
        .target
        .as_ref()
        .is_some_and(|action_target| action_target.has_aura(ctx.spell_id));
}

/// 76806 - Mastery: Main Gauche (`spell_rogue.cpp:500-523`).
fn handle_mastery_main_gauche(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            ctx.allow_proc =
                ctx.proc_damage > 0 && ctx.target.as_ref().is_some_and(|v| !v.guid.is_empty());
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            let Some(victim_guid) = ctx
                .target
                .as_ref()
                .map(|v| v.guid)
                .filter(|g| !g.is_empty())
            else {
                return;
            };
            let owner_guid = ctx.owner.guid;
            let trig_aura = Some(ctx.spell_id);
            aura_cast_triggered(
                ctx,
                owner_guid,
                victim_guid,
                SPELL_ROGUE_MAIN_GAUCHE,
                trig_aura,
            );
        }
        _ => {}
    }
}

/// 921 - Pick Pocket (`spell_rogue.cpp:525-539`).
fn handle_pickpocket(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    let valid_target = ctx.target.as_ref().is_some_and(|target| {
        if target.guid.is_empty() || target.guid == ctx.caster.guid || !target.is_alive {
            return false;
        }
        !(ctx.caster.is_player
            && target.is_player
            && ctx.caster.team_is_horde == target.team_is_horde)
    });
    if !valid_target {
        ctx.reject_cast(SpellCastResult::BadTargets as u8);
    }
}

/// 131511 - Prey on the Weak, called by Cheap Shot (`1833`) and Kidney Shot (`408`)
/// (`spell_rogue.cpp:543-561`).
fn handle_prey_on_the_weak(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectApply || ctx.effect_index != 0 {
        return;
    }
    if caster_snapshot_has_aura(ctx, SPELL_ROGUE_PREY_ON_THE_WEAK_TALENT) {
        let caster_guid = ctx.caster_guid;
        let target_guid = ctx.owner.guid;
        aura_cast_triggered(
            ctx,
            caster_guid,
            target_guid,
            SPELL_ROGUE_PREY_ON_THE_WEAK,
            None,
        );
    }
}
