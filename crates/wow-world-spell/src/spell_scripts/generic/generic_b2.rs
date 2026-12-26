// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Generic `SpellScript` + `AuraScript` implementations (Shard B2: `spell_generic.cpp`
//! lines 2463–3135, 23 `ScriptName` registrations covering
//! `spell_gen_oracle_wolvar_reputation` and `spell_gen_paralytic_poison` through
//! `spell_gen_darkflight`, including both `RegisterSpellAndAuraScriptPair` bindings
//! `spell_gen_replenishment` and `spell_gen_running_wild`).

use wow_constants::{Class, UnitFlags};
use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp, get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, SpellHookKindLikeCpp, SpellScriptDispatchFnLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::generic_b1::{
    AURA_REMOVE_BY_DEFAULT, AURA_REMOVE_BY_EXPIRE, POWER_MANA_U8, aura_cast_triggered,
    calculate_pct_u64, emit_spell_cast,
};

// Known Sholazar Oracle / Wolvar reputation spell defaults (`spell_generic.cpp:2463-2497`).
const SPELL_ORACLE_FACTION_FRIENDLY: u32 = 53_475;
const SPELL_WOLVAR_FACTION_HONORED: u32 = 53_487;
const SPELL_ORACLE_FACTION_HONORED: u32 = 54_015;
const FACTION_FRENZYHEART_TRIBE: i32 = 1_104;
const FACTION_THE_ORACLES: i32 = 1_105;
const REP_FRIENDLY_VALUE: i32 = 3_000;
const REP_HONORED_VALUE: i32 = 9_000;

// C++ `enum ParalyticPoison` (`spell_generic.cpp:2537-2540`).
const SPELL_PARALYSIS: u32 = 35_202;

/// Default WotLK/BC tank-trinket health threshold percentage (`35%`) for
/// `spell_gen_proc_below_pct_damaged` when `ctx.amount` is unset.
const DEFAULT_PROC_BELOW_PCT_DAMAGED: i32 = 35;

// C++ `enum ParachuteSpells` (`spell_generic.cpp:2640-2644`).
const SPELL_PARACHUTE: u32 = 45_472;
const SPELL_PARACHUTE_BUFF: u32 = 44_795;

// C++ `enum PetSummoned` (`spell_generic.cpp:2674-2679`).
const NPC_DOOMGUARD: u32 = 11_859;
const NPC_INFERNAL: u32 = 89;
const NPC_IMP: u32 = 416;
const PET_TYPE_SUMMON: i32 = 0;
const PET_TYPE_HUNTER: i32 = 1;

// C++ `enum ProfessionResearch` (`spell_generic.cpp:2740-2743`).
const SPELL_NORTHREND_INSCRIPTION_RESEARCH: u32 = 61_177;

// C++ `SpellCustomErrors` (`SharedDefines.h:1843,1924`).
const SPELL_CUSTOM_ERROR_NOTHING_TO_DISCOVER: u32 = 46;
const SPELL_CUSTOM_ERROR_CANT_TRANSFORM: u32 = 128;

// C++ `enum TrinketSpells` (`spell_generic.cpp:2788-2792`).
const SPELL_PVP_TRINKET_ALLIANCE: u32 = 97_403;
const SPELL_PVP_TRINKET_HORDE: u32 = 97_404;

// C++ `enum Replenishment` (`spell_generic.cpp:2956-2960`).
const SPELL_REPLENISHMENT: u32 = 57_669;
const SPELL_INFINITE_REPLENISHMENT: u32 = 61_782;
const MAX_REPLENISHMENT_TARGETS: usize = 10;

/// WotLK 3.4.3 arena map IDs (`Nagrand`, `Blade's Edge`, `Ruins of Lordaeron`,
/// `Dalaran Sewers`, `The Ring of Valor`).
const ARENA_MAP_IDS: [u16; 5] = [559, 562, 572, 617, 618];

// C++ `enum RunningWildMountIds` / `Unit.h:38` / `SpellAuraDefines.h:453`.
const SPELL_ALTERED_FORM: u32 = 97_709;
const SPELL_RUNNING_WILD: u32 = 87_840;
const SPELL_DARKFLIGHT: u32 = 68_992;
const DISPLAYID_HIDDEN_MOUNT: i32 = 73_200;
const SPELL_AURA_WORGEN_ALTERED_FORM: u16 = 358;

/// Aura types removed by C++ `Unit::RemoveMovementImpairingAuras(true)` (`Unit.cpp:4129-4135`).
const MOVEMENT_IMPAIRING_AURA_TYPES: [u16; 4] = [
    aura_types::SPELL_AURA_MOD_ROOT as u16,
    aura_types::SPELL_AURA_MOD_ROOT_2 as u16,
    aura_types::SPELL_AURA_MOD_ROOT_DISABLE_GRAVITY as u16,
    aura_types::SPELL_AURA_MOD_DECREASE_SPEED as u16,
];

/// Scratch / runtime state flag bits for Shard B2 scripts.
const ORACLE_WOLVAR_HAS_CURRENT_REP_FLAG: u32 = 1 << 0;
const ORACLE_WOLVAR_SET_REP_APPLIED_FLAG: u32 = 1 << 1;
const PLAYER_SAY_TRIGGERED_FLAG: u32 = 1 << 0;
const PARACHUTE_OWNER_FALLING_FLAG: u32 = 1 << 0;
const PET_SUMMONED_RESTORE_FLAG: u32 = 1 << 0;
const PET_WAIT_MOVE_IDLE_FLAG: u32 = 1 << 0;
const RESEARCH_ALL_DISCOVERED_FLAG: u32 = 1 << 0;
const RESEARCH_HAS_ANY_DISCOVERED_FLAG: u32 = 1 << 1;
const RESEARCH_DISCOVERY_TRIGGERED_FLAG: u32 = 1 << 2;
const REPLENISHMENT_IN_ARENA_FLAG: u32 = 1 << 0;
const RUNNING_WILD_MOUNTED_FLAG: u32 = 1 << 0;
const TWO_FORMS_FORCED_WORGEN_FLAG: u32 = 1 << 0;
const TWO_FORMS_HAS_ALTERED_FORM_AURA_FLAG: u32 = 1 << 1;

const AURA_SCRIPTS_B2: &[(&str, &[AuraHookKindLikeCpp], AuraScriptDispatchFnLikeCpp)] = &[
    (
        "spell_gen_paralytic_poison",
        &[AuraHookKindLikeCpp::AfterEffectRemove],
        handle_paralytic_poison,
    ),
    (
        "spell_gen_prevent_emotes",
        &[
            AuraHookKindLikeCpp::OnEffectApply,
            AuraHookKindLikeCpp::OnEffectRemove,
        ],
        handle_prevent_emotes,
    ),
    (
        "spell_gen_proc_charge_drop_only",
        &[AuraHookKindLikeCpp::OnProc],
        handle_proc_charge_drop_only,
    ),
    (
        "spell_gen_parachute",
        &[
            AuraHookKindLikeCpp::OnEffectPeriodic,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_parachute,
    ),
    (
        "spell_gen_restoration",
        &[AuraHookKindLikeCpp::OnEffectPeriodic],
        handle_restoration,
    ),
];

const SPELL_SCRIPTS_B2: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    (
        "spell_gen_oracle_wolvar_reputation",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_oracle_wolvar_reputation,
    ),
    (
        "spell_gen_player_say",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_player_say,
    ),
    (
        "spell_gen_pet_summoned",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_pet_summoned,
    ),
    (
        "spell_gen_pet_wait",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_pet_wait,
    ),
    (
        "spell_gen_profession_research",
        &[
            SpellHookKindLikeCpp::CheckCast,
            SpellHookKindLikeCpp::EffectHitTarget,
        ],
        handle_profession_research,
    ),
    (
        "spell_gen_pvp_trinket",
        &[SpellHookKindLikeCpp::AfterCast],
        handle_pvp_trinket,
    ),
    (
        "spell_gen_remove_flight_auras",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_remove_flight_auras,
    ),
    (
        "spell_gen_remove_impairing_auras",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_remove_impairing_auras,
    ),
    (
        "spell_gen_two_forms",
        &[
            SpellHookKindLikeCpp::CheckCast,
            SpellHookKindLikeCpp::EffectHitTarget,
        ],
        handle_two_forms,
    ),
    (
        "spell_gen_darkflight",
        &[SpellHookKindLikeCpp::AfterCast],
        handle_darkflight,
    ),
];

/// Register all 23 Generic Shard B2 `ScriptName` bindings into `reg`.
pub(super) fn register_b2(reg: &mut SpellScriptRegistryLikeCpp) {
    let below_pct = AuraScriptHandlerLikeCpp::new(
        &[AuraHookKindLikeCpp::DoCheckProc],
        handle_proc_below_pct_damaged,
    );
    for name in [
        "spell_item_soul_harvesters_charm",
        "spell_item_commendation_of_kaelthas",
        "spell_item_corpse_tongue_coin",
        "spell_item_corpse_tongue_coin_heroic",
        "spell_item_petrified_twilight_scale",
        "spell_item_petrified_twilight_scale_heroic",
    ] {
        reg.register_aura_script(name, below_pct);
    }

    for &(name, hooks, f) in AURA_SCRIPTS_B2 {
        reg.register_aura_script(name, AuraScriptHandlerLikeCpp::new(hooks, f));
    }
    for &(name, hooks, f) in SPELL_SCRIPTS_B2 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }

    reg.register_spell_and_aura_script(
        "spell_gen_replenishment",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::ObjectAreaTargetSelect],
            handle_replenishment_spell,
        ),
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::DoEffectCalcAmount],
            handle_replenishment_aura,
        ),
    );
    reg.register_spell_and_aura_script(
        "spell_gen_running_wild",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::BeforeCast],
            handle_running_wild_spell,
        ),
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::OnEffectApply,
                AuraHookKindLikeCpp::AfterEffectRemove,
            ],
            handle_running_wild_aura,
        ),
    );
}

/// `53475` / `53487` / `54015` — `spell_gen_oracle_wolvar_reputation`
/// (`spell_generic.cpp:2463-2497`).
fn handle_oracle_wolvar_reputation(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 || !ctx.caster.is_player {
        return;
    }
    let faction_id = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        match ctx.spell_id {
            SPELL_ORACLE_FACTION_FRIENDLY | SPELL_ORACLE_FACTION_HONORED => FACTION_THE_ORACLES,
            SPELL_WOLVAR_FACTION_HONORED => FACTION_FRENZYHEART_TRIBE,
            _ => 0,
        }
    };
    if faction_id <= 0 {
        return;
    }
    let rep_change = if ctx.state.i32_slots[1] != 0 {
        ctx.state.i32_slots[1]
    } else {
        match ctx.spell_id {
            SPELL_ORACLE_FACTION_FRIENDLY => REP_FRIENDLY_VALUE,
            SPELL_WOLVAR_FACTION_HONORED | SPELL_ORACLE_FACTION_HONORED => REP_HONORED_VALUE,
            _ => 0,
        }
    };
    if (ctx.state.flag_bits & ORACLE_WOLVAR_HAS_CURRENT_REP_FLAG) != 0
        && ctx.state.i32_slots[2] >= rep_change
    {
        return;
    }
    ctx.state.i32_slots[0] = faction_id;
    ctx.state.i32_slots[1] = rep_change;
    ctx.state.guid_slot = Some(ctx.caster.guid);
    ctx.state.flag_bits |= ORACLE_WOLVAR_SET_REP_APPLIED_FLAG;
}

/// `35201` — `spell_gen_paralytic_poison` (`spell_generic.cpp:2543-2562`).
fn handle_paralytic_poison(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 0
        || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE
    {
        return;
    }
    let owner = ctx.owner.guid;
    let aura_spell = ctx.spell_id;
    aura_cast_triggered(
        ctx,
        owner,
        ObjectGuid::EMPTY,
        SPELL_PARALYSIS,
        None,
        Some(aura_spell),
    );
}

/// `spell_gen_prevent_emotes` (`spell_generic.cpp:2564-2583`).
fn handle_prevent_emotes(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let flag = UnitFlags::PREVENT_EMOTES_FROM_CHAT_TEXT.bits();
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            ctx.with_runtime_state_mut(|st| {
                st.flag_bits |= flag;
                st.i32_slots[0] = 1;
            });
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            ctx.with_runtime_state_mut(|st| {
                st.flag_bits &= !flag;
                st.i32_slots[0] = 0;
            });
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `spell_gen_player_say` (`spell_generic.cpp:2585-2603`).
fn handle_player_say(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) else {
        return;
    };
    if ctx.effect_value <= 0 {
        return;
    }
    ctx.state.i32_slots[0] = ctx.effect_value;
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= PLAYER_SAY_TRIGGERED_FLAG;
}

/// Exact C++ `Unit::HealthBelowPctDamaged(int32 pct, uint32 damage)` (`Unit.h:762`).
fn health_below_pct_damaged(health: u64, max_health: u64, pct: i32, damage: u32) -> bool {
    let threshold = calculate_pct_u64(max_health, pct);
    i128::from(health) - i128::from(damage) < i128::from(threshold)
}

/// `spell_gen_proc_below_pct_damaged` (`spell_generic.cpp:2605-2625`).
///
/// Bound to all 6 tank-trinket `ScriptName`s (`soul_harvesters_charm`,
/// `commendation_of_kaelthas`, `corpse_tongue_coin[_heroic]`,
/// `petrified_twilight_scale[_heroic]`).
fn handle_proc_below_pct_damaged(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckProc {
        return;
    }
    if ctx.proc_damage == 0 {
        ctx.allow_proc = false;
        return;
    }
    let pct = if ctx.amount > 0 {
        ctx.amount
    } else {
        DEFAULT_PROC_BELOW_PCT_DAMAGED
    };
    let (health, max_health) = ctx
        .target
        .as_ref()
        .map_or((ctx.owner.health, ctx.owner.max_health), |t| {
            (t.health, t.max_health)
        });
    ctx.allow_proc = health_below_pct_damaged(health, max_health, pct, ctx.proc_damage);
}

/// `spell_gen_proc_charge_drop_only` (`spell_generic.cpp:2627-2638`).
fn handle_proc_charge_drop_only(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook == AuraHookKindLikeCpp::OnProc {
        ctx.prevent_default_action();
    }
}

/// `45472` — `spell_gen_parachute` (`spell_generic.cpp:2647-2672`).
fn handle_parachute(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if ctx.effect_index != 0 || !ctx.owner.is_player {
                return;
            }
            let owner = ctx.owner.guid;
            let is_falling = ctx.amount != 0
                || get_aura_script_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid)
                    .is_some_and(|st| (st.flag_bits & PARACHUTE_OWNER_FALLING_FLAG) != 0);
            if !is_falling {
                return;
            }
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner,
                spell_id: SPELL_PARACHUTE,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
            aura_cast_triggered(ctx, owner, owner, SPELL_PARACHUTE_BUFF, None, None);
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `spell_gen_pet_summoned` (`spell_generic.cpp:2681-2723`).
///
/// Re-summons the player's last active pet (`i32_slots[0]` = `last_pet_number`),
/// selects `HUNTER_PET` vs `SUMMON_PET` from `caster.class_id`, and remaps
/// `NPC_DOOMGUARD` (`11859`) / `NPC_INFERNAL` (`89`) to `NPC_IMP` (`416`).
fn handle_pet_summoned(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    let last_pet_number = if ctx.state.i32_slots[0] > 0 {
        ctx.state.i32_slots[0]
    } else {
        ctx.effect_value
    };
    if last_pet_number <= 0 {
        return;
    }
    let pet_type = if ctx.caster.class_id == Class::Hunter as u8 {
        PET_TYPE_HUNTER
    } else {
        PET_TYPE_SUMMON
    };
    let raw_entry = u32::try_from(ctx.state.i32_slots[1]).unwrap_or(0);
    let normalized_entry = match raw_entry {
        NPC_DOOMGUARD | NPC_INFERNAL => NPC_IMP,
        other => other,
    };
    ctx.state.i32_slots[0] = last_pet_number;
    ctx.state.i32_slots[1] = i32::try_from(normalized_entry).unwrap_or(i32::MAX);
    ctx.state.i32_slots[2] = pet_type;
    ctx.state.guid_slot = Some(ctx.caster.guid);
    ctx.state.flag_bits |= PET_SUMMONED_RESTORE_FLAG;
}

/// `36553` — `spell_gen_pet_wait` (`spell_generic.cpp:2726-2738`).
fn handle_pet_wait(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    ctx.state.guid_slot = Some(ctx.caster.guid);
    ctx.state.flag_bits |= PET_WAIT_MOVE_IDLE_FLAG;
}

/// `60893` / `61177` / `61288` / `61756` — `spell_gen_profession_research`
/// (`spell_generic.cpp:2745-2786`).
fn handle_profession_research(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if !ctx.caster.is_player {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            if (ctx.state.flag_bits & RESEARCH_ALL_DISCOVERED_FLAG) != 0 {
                ctx.set_custom_cast_result_message(SPELL_CUSTOM_ERROR_NOTHING_TO_DISCOVER);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != 1 {
                return;
            }
            let first_northrend_inscription = ctx.spell_id == SPELL_NORTHREND_INSCRIPTION_RESEARCH
                && (ctx.state.flag_bits & RESEARCH_HAS_ANY_DISCOVERED_FLAG) == 0;
            ctx.state.i32_slots[0] = if first_northrend_inscription { 3 } else { 1 };
            ctx.state.guid_slot = Some(ctx.caster.guid);
            ctx.state.flag_bits |= RESEARCH_DISCOVERY_TRIGGERED_FLAG;
        }
        _ => {}
    }
}

/// `spell_gen_pvp_trinket` (`spell_generic.cpp:2794-2817`).
fn handle_pvp_trinket(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterCast || !ctx.caster.is_player {
        return;
    }
    let anim_spell = if ctx.caster.team_is_horde {
        SPELL_PVP_TRINKET_HORDE
    } else {
        SPELL_PVP_TRINKET_ALLIANCE
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, anim_spell);
}

/// `spell_gen_remove_flight_auras` (`spell_generic.cpp:2819-2834`).
fn handle_remove_flight_auras(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
        target: target_guid,
        aura_type: aura_types::SPELL_AURA_FLY as u16,
    });
    ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
        target: target_guid,
        aura_type: aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED as u16,
    });
}

/// `20589` — `spell_gen_remove_impairing_auras` (`spell_generic.cpp:2837-2848`).
fn handle_remove_impairing_auras(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) else {
        return;
    };
    for aura_type in MOVEMENT_IMPAIRING_AURA_TYPES {
        ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
            target: target_guid,
            aura_type,
        });
    }
}

/// `23493` / `24379` — `spell_gen_restoration` (`spell_generic.cpp:2852-2878`).
fn handle_restoration(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner = ctx.owner.guid;
    let heal = calculate_pct_u64(ctx.owner.max_health, 10);
    if heal > 0 {
        ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
            target: owner,
            delta: i64::try_from(heal).unwrap_or(i64::MAX),
        });
    }
    if ctx.owner.power_type == POWER_MANA_U8 && ctx.owner.max_power > 0 {
        let mana = ctx.owner.max_power / 10;
        if mana > 0 {
            ctx.push_action(ScriptActionLikeCpp::ModifyPower {
                target: owner,
                power_type: POWER_MANA_U8,
                delta: mana,
            });
        }
    }
}

/// `57669` / `61782` — `spell_gen_replenishment` (`SpellScript` half of
/// `RegisterSpellAndAuraScriptPair`, `spell_generic.cpp:2974-3004`).
fn handle_replenishment_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect {
        return;
    }
    let in_arena = ARENA_MAP_IDS.contains(&ctx.caster.map_id)
        || (ctx.state.flag_bits & REPLENISHMENT_IN_ARENA_FLAG) != 0;
    if ctx.caster.is_player && in_arena {
        ctx.target_list.clear();
        ctx.target_list.push(ctx.caster.guid);
        return;
    }
    if ctx.caster.power_type != POWER_MANA_U8 {
        let caster = ctx.caster.guid;
        ctx.target_list.retain(|&g| g != caster);
    }
    if let Some(target_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.power_type != POWER_MANA_U8)
        .map(|t| t.guid)
    {
        ctx.target_list.retain(|&g| g != target_guid);
    }
    ctx.target_list.retain(|g| !g.is_empty());
    if ctx.target_list.len() > MAX_REPLENISHMENT_TARGETS {
        ctx.target_list.truncate(MAX_REPLENISHMENT_TARGETS);
    }
}

/// `57669` / `61782` — `spell_gen_replenishment_aura` (`AuraScript` half of
/// `RegisterSpellAndAuraScriptPair`, `spell_generic.cpp:3006-3032`).
fn handle_replenishment_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount
        || ctx.effect_index != 0
        || ctx.owner.power_type != POWER_MANA_U8
    {
        return;
    }
    let max_mana = f64::from(ctx.owner.max_power.max(0));
    match ctx.spell_id {
        SPELL_REPLENISHMENT => {
            ctx.amount = (max_mana * 0.002_f64) as i32;
        }
        SPELL_INFINITE_REPLENISHMENT => {
            ctx.amount = (max_mana * 0.0025_f64) as i32;
        }
        _ => {}
    }
}

/// `87840` — `spell_gen_running_wild` (`SpellScript` half of
/// `RegisterSpellAndAuraScriptPair`, `spell_generic.cpp:3039-3057`).
fn handle_running_wild_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::BeforeCast {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_ALTERED_FORM);
}

/// `87840` — `spell_gen_running_wild_aura` (`AuraScript` half of
/// `RegisterSpellAndAuraScriptPair`, `spell_generic.cpp:3059-3084`).
fn handle_running_wild_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            if ctx.effect_index != 1 {
                return;
            }
            ctx.prevent_default_action();
            let capability_id = ctx.amount;
            let speed_aura_spell = ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = DISPLAYID_HIDDEN_MOUNT;
                st.i32_slots[2] = capability_id;
                st.flag_bits |= RUNNING_WILD_MOUNTED_FLAG;
                u32::try_from(st.i32_slots[1]).ok().filter(|&id| id > 0)
            });
            if let Some(speed_spell) = speed_aura_spell {
                let owner = ctx.owner.guid;
                aura_cast_triggered(ctx, owner, owner, speed_spell, None, None);
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

fn count_worgen_altered_form_auras(unit: &UnitScriptSnapshotLikeCpp) -> usize {
    unit.active_aura_spell_ids
        .iter()
        .filter(|&&id| {
            matches!(
                id,
                SPELL_ALTERED_FORM | SPELL_DARKFLIGHT | SPELL_RUNNING_WILD
            )
        })
        .count()
}

/// `68996` — `spell_gen_two_forms` (`spell_generic.cpp:3086-3122`).
fn handle_two_forms(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            if ctx.caster.is_in_combat
                || (ctx.state.flag_bits & TWO_FORMS_FORCED_WORGEN_FLAG) != 0
                || count_worgen_altered_form_auras(&ctx.caster) > 1
            {
                ctx.set_custom_cast_result_message(SPELL_CUSTOM_ERROR_CANT_TRANSFORM);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != 0 {
                return;
            }
            ctx.prevent_hit_default_effect();
            let flagged_altered = (ctx.state.flag_bits & TWO_FORMS_HAS_ALTERED_FORM_AURA_FLAG) != 0;
            let Some((target_guid, has_altered_form)) = ctx.target.as_ref().map(|t| {
                (
                    t.guid,
                    flagged_altered || count_worgen_altered_form_auras(t) > 0,
                )
            }) else {
                return;
            };
            if has_altered_form {
                ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
                    target: target_guid,
                    aura_type: SPELL_AURA_WORGEN_ALTERED_FORM,
                });
            } else {
                emit_spell_cast(
                    ctx,
                    target_guid,
                    target_guid,
                    SPELL_ALTERED_FORM,
                    TRIGGERED_FULL_MASK_LIKE_CPP,
                    [Some(1), None, None],
                );
            }
        }
        _ => {}
    }
}

/// `68992` — `spell_gen_darkflight` (`spell_generic.cpp:3124-3135`).
fn handle_darkflight(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterCast {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_ALTERED_FORM);
}
