// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Generic `SpellScript` + `AuraScript` implementations (Shard A1 of A1..A4):
//! `spell_gen_absorb0_hitlimit1` through `spell_gen_bandage` (`9`
//! `ScriptName`s) plus `SCRIPT_NAMES_A` (`56` exact names), `register_a`,
//! and shared Shard-A helpers (`spell_generic.cpp:51-406`).

use rand::Rng;
use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

// C++ `AuraRemoveMode` discriminants (`SpellAuraDefines.h:63-72`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
pub(super) const AURA_REMOVE_BY_EXPIRE: u8 = 5;
pub(super) const AURA_REMOVE_BY_DEATH: u8 = 6;

// `spell_gen_adaptive_warding` (`spell_generic.cpp:74-81`).
const SPELL_GEN_ADAPTIVE_WARDING_FIRE: u32 = 28_765;
const SPELL_GEN_ADAPTIVE_WARDING_NATURE: u32 = 28_768;
const SPELL_GEN_ADAPTIVE_WARDING_FROST: u32 = 28_766;
const SPELL_GEN_ADAPTIVE_WARDING_SHADOW: u32 = 28_769;
const SPELL_GEN_ADAPTIVE_WARDING_ARCANE: u32 = 28_770;
const MAGE_ARMOR_SPELL_IDS: [u32; 6] = [6_117, 22_782, 22_783, 27_125, 43_023, 43_024];

// `spell_gen_animal_blood` (`spell_generic.cpp:167-171`).
const SPELL_ANIMAL_BLOOD: u32 = 46_221;
const SPELL_SPAWN_BLOOD_POOL: u32 = 63_471;

// `spell_gen_aura_of_fear` (`spell_generic.cpp:320-341`).
const SPELL_AURA_OF_FEAR_DEFAULT_TRIGGER: u32 = 28_314;
const AURA_OF_FEAR_DEFAULT_PROC_CHANCE: i32 = 50;

// `spell_gen_bandage` (`spell_generic.cpp:373-376`).
const SPELL_RECENTLY_BANDAGED: u32 = 11_196;

/// All `56` exact `ScriptName` registrations from Shard 1 of
/// `AddSC_generic_spell_scripts()` (`spell_generic.cpp:5364-5419`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_A: &[&str] = &[
    "spell_gen_absorb0_hitlimit1",
    "spell_gen_adaptive_warding",
    "spell_gen_allow_cast_from_item_only",
    "spell_gen_animal_blood",
    "spell_spawn_blood_pool",
    "spell_gen_arena_drink",
    "spell_gen_aura_of_fear",
    "spell_gen_av_drekthar_presence",
    "spell_gen_bandage",
    "spell_gen_battleground_mercenary_shapeshift",
    "spell_gen_blood_reserve",
    "spell_gen_bonked",
    "spell_gen_break_shield",
    "spell_gen_tournament_counterattack",
    "spell_gen_burning_depths_necrolyte_image",
    "spell_gen_cannibalize",
    "spell_gen_chains_of_ice",
    "spell_gen_chaos_blast",
    "spell_clear_all",
    "spell_gen_clone",
    "spell_gen_clone_weapon",
    "spell_gen_clone_weapon_aura",
    "spell_gen_consumption",
    "spell_gen_default_count_pct_from_max_hp",
    "spell_gen_50pct_count_pct_from_max_hp",
    "spell_gen_create_lance",
    "spell_gen_sunreaver_disguise",
    "spell_gen_silver_covenant_disguise",
    "spell_gen_decay_over_time_fungal_decay",
    "spell_gen_decay_over_time_tail_sting",
    "spell_gen_defend",
    "spell_gen_despawn_aura",
    "spell_gen_despawn_self",
    "spell_gen_despawn_target",
    "spell_gen_divine_storm_cd_reset",
    "spell_gen_ds_flush_knockback",
    "spell_ethereal_pet_aura",
    "spell_ethereal_pet_onsummon",
    "spell_ethereal_pet_aura_remove",
    "spell_steal_essence_visual",
    "spell_gen_feast",
    "spell_gen_feign_death_all_flags",
    "spell_gen_feign_death_all_flags_uninteractible",
    "spell_gen_feign_death_no_dyn_flag",
    "spell_gen_feign_death_no_prevent_emotes",
    "spell_gen_furious_rage",
    "spell_gen_5000_gold",
    "spell_gen_fishing",
    "spell_gen_gadgetzan_transporter_backfire",
    "spell_gen_gift_of_naaru",
    "spell_gen_gnomish_transporter",
    "spell_gen_gryphon_wyvern_mount_check",
    "spell_gen_hate_to_zero",
    "spell_gen_hate_to_zero_caster_target",
    "spell_gen_hate_to_50",
    "spell_gen_hate_to_75",
];

/// Register all `56` Shard-A generic `ScriptName` bindings (`generic_a1`..=`generic_a4`)
/// into `reg`.
pub(crate) fn register_a(reg: &mut SpellScriptRegistryLikeCpp) {
    register_a1(reg);
    super::generic_a2::register_a2(reg);
    super::generic_a3::register_a3(reg);
    super::generic_a4::register_a4(reg);
}

fn register_a1(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_gen_absorb0_hitlimit1",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectAbsorb], handle_absorb0_hitlimit1),
    );
    reg.register_aura_script(
        "spell_gen_adaptive_warding",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc],
            handle_adaptive_warding,
        ),
    );
    reg.register_spell_script(
        "spell_gen_allow_cast_from_item_only",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast], handle_allow_cast_from_item_only),
    );
    reg.register_aura_script(
        "spell_gen_animal_blood",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_animal_blood,
        ),
    );
    reg.register_spell_script(
        "spell_spawn_blood_pool",
        SpellScriptHandlerLikeCpp::new(&[Sh::DestinationTargetSelect], handle_spawn_blood_pool),
    );
    reg.register_aura_script(
        "spell_gen_arena_drink",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::DoEffectCalcPeriodic,
                Ah::DoEffectCalcAmount,
                Ah::OnEffectUpdatePeriodic,
                Ah::AfterEffectRemove,
            ],
            handle_arena_drink,
        ),
    );
    reg.register_aura_script(
        "spell_gen_aura_of_fear",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_aura_of_fear),
    );
    reg.register_aura_script(
        "spell_gen_av_drekthar_presence",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckAreaTarget], handle_av_drekthar_presence),
    );
    reg.register_spell_script(
        "spell_gen_bandage",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast, Sh::AfterHit], handle_bandage),
    );
}

/// Exact integer equivalent of C++ `Unit::CountPctFromMaxHealth(int32 pct)`.
pub(super) fn count_pct_from_max_health_i32(max_health: u64, pct: i32) -> i32 {
    if pct <= 0 || max_health == 0 {
        return 0;
    }
    let val = u128::from(max_health).saturating_mul(u128::from(pct.unsigned_abs())) / 100;
    i32::try_from(val).unwrap_or(i32::MAX)
}

/// Exact C++ `roll_chance_i(int chance)`.
pub(super) fn roll_chance_i32(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    rand::thread_rng().gen_range(0_i32..100_i32) < chance
}

/// Construct a [`ScriptActionLikeCpp::CastSpell`] action from an `AuraScript` hook.
pub(super) fn aura_cast_action(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
    bp0: Option<i32>,
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [bp0, None, None],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}

/// Construct a [`ScriptActionLikeCpp::CastSpell`] action from a `SpellScript` hook.
pub(super) fn spell_cast_action(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
    bp0: Option<i32>,
    original_caster: Option<ObjectGuid>,
    cast_item_guid: Option<ObjectGuid>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [bp0, None, None],
        original_caster,
        triggering_aura_spell_id: None,
        cast_item_guid,
    }
}

/// C++ `GetFirstSchoolInMask(SpellSchoolMask)` (`SharedDefines.h:350`).
const fn first_school_in_mask(mask: u32) -> Option<u8> {
    let mut school = 0u8;
    while school < 7 {
        if (mask & (1u32 << school)) != 0 {
            return Some(school);
        }
        school += 1;
    }
    None
}

fn has_mage_armor(unit: &UnitScriptSnapshotLikeCpp) -> bool {
    MAGE_ARMOR_SPELL_IDS.iter().any(|&id| unit.has_aura(id))
}

fn adaptive_warding_school_mask(ctx: &AuraScriptCtxLikeCpp) -> u32 {
    if ctx.amount > 0 {
        let mask = ctx.amount.unsigned_abs() & 0x7F;
        if mask != 0 {
            return mask;
        }
    }
    0
}

const fn is_arena_map_id(map_id: u16) -> bool {
    matches!(
        map_id,
        559 | 562
            | 572
            | 617
            | 618
            | 980
            | 1_134
            | 1_504
            | 1_505
            | 1_552
            | 1_672
            | 1_825
            | 1_911
            | 2_167
            | 2_373
            | 2_509
            | 2_547
            | 2_563
    )
}

/// `spell_gen_absorb0_hitlimit1` (`spell_generic.cpp:51-71`).
fn handle_absorb0_hitlimit1(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectAbsorb || ctx.effect_index != 0 {
        return;
    }
    let limit = if ctx.amount > 0 {
        ctx.amount.unsigned_abs()
    } else {
        ctx.args.as_u32().unwrap_or(0)
    };
    let candidate = if ctx.absorbed_amount > 0 {
        ctx.absorbed_amount
    } else {
        ctx.absorb_damage
    };
    ctx.absorbed_amount = candidate.min(limit).min(ctx.absorb_damage);
}

/// `28764` - Adaptive Warding (`spell_generic.cpp:83-150`).
fn handle_adaptive_warding(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let school = first_school_in_mask(adaptive_warding_school_mask(ctx));
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_spell_id == 0 || !has_mage_armor(&ctx.owner) {
                ctx.allow_proc = false;
                return;
            }
            if !matches!(school, Some(2..=6)) {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            ctx.prevent_default_action();
            let spell_id = match school {
                Some(2) => SPELL_GEN_ADAPTIVE_WARDING_FIRE,
                Some(3) => SPELL_GEN_ADAPTIVE_WARDING_NATURE,
                Some(4) => SPELL_GEN_ADAPTIVE_WARDING_FROST,
                Some(5) => SPELL_GEN_ADAPTIVE_WARDING_SHADOW,
                Some(6) => SPELL_GEN_ADAPTIVE_WARDING_ARCANE,
                _ => return,
            };
            let owner_guid = ctx.owner.guid;
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                spell_id,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                None,
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}

/// `spell_gen_allow_cast_from_item_only` (`spell_generic.cpp:152-165`).
fn handle_allow_cast_from_item_only(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    if ctx.cast_item_guid.is_none() && ctx.cast_item_entry.is_none() {
        ctx.reject_cast(SpellCastResult::CantDoThatRightNow as u8);
    }
}

/// `46221` - Animal Blood (`spell_generic.cpp:174-199`).
fn handle_animal_blood(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            let prior_count = ctx
                .owner
                .active_aura_spell_ids
                .iter()
                .filter(|&&id| id == SPELL_ANIMAL_BLOOD)
                .count();
            if (ctx.spell_id != SPELL_ANIMAL_BLOOD && prior_count > 0) || prior_count > 1 {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: owner_guid,
                    spell_id: SPELL_ANIMAL_BLOOD,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_SPAWN_BLOOD_POOL,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                None,
                None,
            ));
        }
        _ => {}
    }
}

/// `63471` - Spawn Blood Pool (`spell_generic.cpp:202-218`).
fn handle_spawn_blood_pool(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::DestinationTargetSelect || ctx.effect_index != 0 {
        return;
    }
    let z = if (ctx.state.flag_bits & 1) != 0 {
        ctx.state.f32_slots[0]
    } else {
        ctx.caster.z
    };
    ctx.hit_dest = Some((ctx.caster.x, ctx.caster.y, z));
}

/// `spell_gen_arena_drink` (`spell_generic.cpp:237-318`).
fn handle_arena_drink(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if !ctx.owner.is_player {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoEffectCalcPeriodic
            if ctx.effect_index == 1 && !is_arena_map_id(ctx.owner.map_id) =>
        {
            ctx.is_periodic = false;
        }
        AuraHookKindLikeCpp::DoEffectCalcAmount
            if ctx.effect_index == 1 && !is_arena_map_id(ctx.owner.map_id) =>
        {
            ctx.push_action(ScriptActionLikeCpp::ChangeAuraEffectAmount {
                target: ctx.owner.guid,
                spell_id: ctx.spell_id,
                effect_index: 0,
                new_amount: ctx.amount,
            });
        }
        AuraHookKindLikeCpp::OnEffectUpdatePeriodic if ctx.effect_index == 1 => {
            let tick = ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = st.i32_slots[0].saturating_add(1);
                st.i32_slots[0]
            });
            let new_amount = match tick {
                1 => 0,
                2 => ctx.amount.saturating_mul(5) / 3,
                3 => ctx.amount.saturating_mul(4) / 3,
                _ => {
                    ctx.is_periodic = false;
                    ctx.amount
                }
            };
            ctx.push_action(ScriptActionLikeCpp::ChangeAuraEffectAmount {
                target: ctx.owner.guid,
                spell_id: ctx.spell_id,
                effect_index: 0,
                new_amount,
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `28313` - Aura of Fear (`spell_generic.cpp:321-341`).
fn handle_aura_of_fear(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let proc_chance = if (1..=100).contains(&ctx.amount) {
        ctx.amount
    } else {
        AURA_OF_FEAR_DEFAULT_PROC_CHANCE
    };
    if !roll_chance_i32(proc_chance) {
        return;
    }
    let trigger_spell = if ctx.proc_spell_id != 0 {
        ctx.proc_spell_id
    } else {
        ctx.args
            .spell_id()
            .unwrap_or(SPELL_AURA_OF_FEAR_DEFAULT_TRIGGER)
    };
    let owner_guid = ctx.owner.guid;
    ctx.push_action(aura_cast_action(
        owner_guid,
        ObjectGuid::EMPTY,
        trigger_spell,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        None,
    ));
}

/// `spell_gen_av_drekthar_presence` (`spell_generic.cpp:343-371`).
fn handle_av_drekthar_presence(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckAreaTarget {
        return;
    }
    let entry = ctx
        .target
        .as_ref()
        .map_or(ctx.owner.entry, |target| target.entry);
    let allowed = matches!(
        entry,
        14_762 | 14_763 | 14_764 | 14_765 | 11_948 | 14_772 | 14_776 | 14_773 | 14_777 | 11_946
    );
    ctx.allow_proc = allowed;
    if !allowed {
        ctx.prevent_default_action();
    }
}

/// `spell_gen_bandage` (`spell_generic.cpp:378-406`).
fn handle_bandage(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            if ctx
                .target
                .as_ref()
                .is_some_and(|target| target.has_aura(SPELL_RECENTLY_BANDAGED))
            {
                ctx.reject_cast(SpellCastResult::TargetAurastate as u8);
            }
        }
        SpellHookKindLikeCpp::AfterHit => {
            let Some(target_guid) = ctx
                .target
                .as_ref()
                .map(|target| target.guid)
                .filter(|guid| !guid.is_empty())
            else {
                return;
            };
            ctx.cast_triggered(ctx.caster.guid, target_guid, SPELL_RECENTLY_BANDAGED);
        }
        _ => {}
    }
}
