// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shaman `SpellScript` + `AuraScript` implementations (part 2 of 2):
//! `spell_sha_lava_surge` through `spell_sha_windfury_weapon`
//! (14 C++ classes / 14 `ScriptName` registrations from `spell_shaman.cpp`).

use wow_constants::Class;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEFAULT, SPELL_SHAMAN_LAVA_BURST, SPELL_SHAMAN_LAVA_SURGE,
    SPELL_SHAMAN_MAELSTROM_CONTROLLER, aura_cast_triggered, calculate_pct_i32,
    overload_energize_cast, roll_chance_i,
};

// C++ `enum ShamanSpells` (`spell_shaman.cpp:39-124`).
const SPELL_SHAMAN_CHAINED_HEAL: u32 = 70_809;
const SPELL_SHAMAN_ELECTRIFIED: u32 = 64_930;
const SPELL_SHAMAN_FLAME_SHOCK: u32 = 188_389;
const SPELL_SHAMAN_GHOST_WOLF: u32 = 2_645;
const SPELL_SHAMAN_IGNEOUS_POTENTIAL: u32 = 279_830;
const SPELL_SHAMAN_LAVA_BURST_BONUS_DAMAGE: u32 = 71_824;
const SPELL_SHAMAN_LIGHTNING_BOLT_OVERLOAD_ENERGIZE: u32 = 214_816;
const SPELL_SHAMAN_MASTERY_ELEMENTAL_OVERLOAD: u32 = 168_534;
const SPELL_SHAMAN_SPIRIT_WOLF_AURA: u32 = 260_881;
const SPELL_SHAMAN_SPIRIT_WOLF_PERIODIC: u32 = 260_882;
const SPELL_SHAMAN_SPIRIT_WOLF_TALENT: u32 = 260_878;
const SPELL_SHAMAN_TIDAL_WAVES: u32 = 53_390;
const SPELL_SHAMAN_TOTEMIC_POWER_ARMOR: u32 = 28_827;
const SPELL_SHAMAN_TOTEMIC_POWER_ATTACK_POWER: u32 = 28_826;
const SPELL_SHAMAN_TOTEMIC_POWER_MP5: u32 = 28_824;
const SPELL_SHAMAN_TOTEMIC_POWER_SPELL_POWER: u32 = 28_825;
const SPELL_SHAMAN_WINDFURY_ENCHANTMENT: u32 = 334_302;

const CLASS_WARRIOR: u8 = Class::Warrior as u8;
const CLASS_PALADIN: u8 = Class::Paladin as u8;
const CLASS_HUNTER: u8 = Class::Hunter as u8;
const CLASS_ROGUE: u8 = Class::Rogue as u8;
const CLASS_PRIEST: u8 = Class::Priest as u8;
const CLASS_SHAMAN: u8 = Class::Shaman as u8;
const CLASS_MAGE: u8 = Class::Mage as u8;
const CLASS_WARLOCK: u8 = Class::Warlock as u8;
const CLASS_DRUID: u8 = Class::Druid as u8;

/// Default `77_756` `EFFECT_0` Lava Surge base proc chance (%).
const DEFAULT_LAVA_SURGE_PROC_CHANCE_PCT: i32 = 10;
/// Default `279_830` `EFFECT_0` Igneous Potential additional proc chance (%).
const DEFAULT_IGNEOUS_POTENTIAL_PROC_BONUS_PCT: i32 = 5;
/// Default `343_725` `EFFECT_1` Lightning Bolt Overload Maelstrom energize.
const DEFAULT_LIGHTNING_BOLT_OVERLOAD_MAELSTROM: i32 = 3;
/// Default `168_534` `EFFECT_1` Mastery: Elemental Overload damage percentage (`85%`).
const DEFAULT_ELEMENTAL_OVERLOAD_DAMAGE_PCT: i32 = 85;
/// Default `30_884` `EFFECT_0` Nature's Guardian health threshold (`30%`).
const DEFAULT_NATURES_GUARDIAN_THRESHOLD_PCT: i32 = 30;
/// Default `51_564` `EFFECT_0` Tidal Waves cast-time/crit modifier (`30%`).
const DEFAULT_TIDAL_WAVES_PCT: i32 = 30;
/// `64_928` T8 Elemental 4P (`8%`) -> `64_930` Electrified (`4s / 2s = 2` ticks).
const DEFAULT_T8_ELEMENTAL_4P_PCT: i32 = 8;
const ELECTRIFIED_MAX_TICKS: i32 = 2;
/// `67_228` T9 Elemental 4P (`10%`) -> `71_824` Lava Burst Bonus (`6s / 2s = 3` ticks).
const DEFAULT_T9_ELEMENTAL_4P_PCT: i32 = 10;
const LAVA_BURST_BONUS_DAMAGE_MAX_TICKS: i32 = 3;
/// `70_817` T10 Elemental 4P Flame Shock extension (`6s`) & default base duration (`18_000` ms).
const DEFAULT_T10_ELEMENTAL_4P_EXTEND_SECS: i32 = 6;
const FLAME_SHOCK_BASE_DURATION_MS: i32 = 18_000;
/// `70_808` T10 Restoration 4P (`25%`) -> `70_809` Chained Heal (`9s / 3s = 3` ticks).
const DEFAULT_T10_RESTORATION_4P_PCT: i32 = 25;
const CHAINED_HEAL_MAX_TICKS: i32 = 3;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    register_core_procs_and_overloads(reg);
    register_tier_bonuses_and_windfury(reg);
}

fn register_core_procs_and_overloads(reg: &mut SpellScriptRegistryLikeCpp) {
    reg.register_aura_script(
        "spell_sha_lava_surge",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::DoCheckEffectProc,
                AuraHookKindLikeCpp::OnEffectProc,
            ],
            handle_lava_surge,
        ),
    );
    reg.register_spell_script(
        "spell_sha_lava_surge_proc",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::AfterHit], handle_lava_surge_proc),
    );
    reg.register_spell_script(
        "spell_sha_lightning_bolt_overload",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectLaunch],
            handle_lightning_bolt_overload,
        ),
    );
    reg.register_spell_script(
        "spell_sha_mastery_elemental_overload_proc",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_mastery_elemental_overload_proc,
        ),
    );
    reg.register_aura_script(
        "spell_sha_natures_guardian",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::DoCheckEffectProc],
            handle_natures_guardian,
        ),
    );
    reg.register_aura_script(
        "spell_sha_spirit_wolf",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::AfterEffectApply,
                AuraHookKindLikeCpp::AfterEffectRemove,
            ],
            handle_spirit_wolf,
        ),
    );
    reg.register_aura_script(
        "spell_sha_tidal_waves",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectProc], handle_tidal_waves),
    );
}

fn register_tier_bonuses_and_windfury(reg: &mut SpellScriptRegistryLikeCpp) {
    reg.register_aura_script(
        "spell_sha_t3_6p_bonus",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectProc], handle_t3_6p_bonus),
    );
    reg.register_aura_script(
        "spell_sha_t3_8p_bonus",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectPeriodic], handle_t3_8p_bonus),
    );
    reg.register_aura_script(
        "spell_sha_t8_elemental_4p_bonus",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectProc],
            handle_t8_elemental_4p_bonus,
        ),
    );
    reg.register_aura_script(
        "spell_sha_t9_elemental_4p_bonus",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectProc],
            handle_t9_elemental_4p_bonus,
        ),
    );
    reg.register_aura_script(
        "spell_sha_t10_elemental_4p_bonus",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectProc],
            handle_t10_elemental_4p_bonus,
        ),
    );
    reg.register_aura_script(
        "spell_sha_t10_restoration_4p_bonus",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectProc],
            handle_t10_restoration_4p_bonus,
        ),
    );
    reg.register_spell_script(
        "spell_sha_windfury_weapon",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_windfury_weapon,
        ),
    );
}

/// WotLK 3.4.3 Lightning Shield ranks + retail `192_106` (`SpellFamilyFlags[0] & 0x400`).
const fn is_lightning_shield_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        324 | 325
            | 905
            | 945
            | 8_134
            | 10_431
            | 10_432
            | 25_469
            | 25_472
            | 49_280
            | 49_281
            | 192_106
    )
}

/// WotLK 3.4.3 Flame Shock ranks + retail `188_389` (`SpellFamilyFlags[0] & 0x1000_0000`).
const fn is_flame_shock_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        8_050
            | 8_052
            | 8_053
            | 10_447
            | 10_448
            | 25_457
            | 29_228
            | 49_232
            | 49_233
            | SPELL_SHAMAN_FLAME_SHOCK
    )
}

/// C++ `Unit::HealthBelowPct(pct)` (`Unit.h:761`).
fn health_below_pct(unit: &UnitScriptSnapshotLikeCpp, pct: i32) -> bool {
    unit.health < crate::count_pct_from_max_health_like_cpp(unit.max_health, pct)
}

fn resolve_max_ticks(duration_ms: i32, amplitude_ms: u32, default_ticks: i32) -> i32 {
    if duration_ms > 0 && amplitude_ms > 0 {
        let ticks_u32 = (u32::try_from(duration_ms).unwrap_or(0) / amplitude_ms).max(1);
        i32::try_from(ticks_u32).unwrap_or(default_ticks).max(1)
    } else {
        default_ticks.max(1)
    }
}

/// Shared periodic-split proc handler for T8 Elemental 4P (`64_928`),
/// T9 Elemental 4P (`67_228`), and T10 Restoration 4P (`70_808`).
fn emit_periodic_split_proc_cast(
    ctx: &mut AuraScriptCtxLikeCpp,
    raw_value: u32,
    triggered_spell_id: u32,
    default_pct: i32,
    default_ticks: i32,
) {
    if ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    if raw_value == 0 {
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
    let pct = if ctx.amount > 0 {
        ctx.amount
    } else {
        default_pct
    };
    let ticks = resolve_max_ticks(ctx.duration_ms, ctx.amplitude_ms, default_ticks);
    let base_i32 = i32::try_from(raw_value).unwrap_or(i32::MAX);
    let per_tick = calculate_pct_i32(base_i32, pct) / ticks;
    aura_cast_triggered(ctx, target_guid, triggered_spell_id, Some(per_tick), true);
}

/// Compute effective `Lava Surge` (`77_756`) proc chance (`spell_shaman.cpp:585-589`).
pub(crate) const fn lava_surge_effective_proc_chance(
    base_pct: i32,
    has_igneous_potential: bool,
    igneous_bonus: i32,
) -> i32 {
    let base = if base_pct < 0 {
        0
    } else if base_pct == 0 {
        DEFAULT_LAVA_SURGE_PROC_CHANCE_PCT
    } else {
        base_pct
    };
    let bonus = if has_igneous_potential {
        if igneous_bonus > 0 {
            igneous_bonus
        } else {
            DEFAULT_IGNEOUS_POTENTIAL_PROC_BONUS_PCT
        }
    } else {
        0
    };
    base.saturating_add(bonus)
}

/// `77_756` - Lava Surge (`spell_shaman.cpp:575-603`).
fn handle_lava_surge(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            let has_igneous = ctx.owner.has_aura(SPELL_SHAMAN_IGNEOUS_POTENTIAL);
            let chance = lava_surge_effective_proc_chance(ctx.amount, has_igneous, 0);
            if !roll_chance_i(chance) {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            ctx.prevent_default_action();
            aura_cast_triggered(ctx, ctx.owner.guid, SPELL_SHAMAN_LAVA_SURGE, None, false);
        }
        _ => {}
    }
}

/// `77_762` - Lava Surge Proc (`spell_shaman.cpp:605-627`).
fn handle_lava_surge_proc(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterHit || !ctx.caster.is_player {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
        target: ctx.caster.guid,
        spell_id: SPELL_SHAMAN_LAVA_BURST,
    });
}

/// `45_284` - Lightning Bolt Overload (`spell_shaman.cpp:629-649`).
fn handle_lightning_bolt_overload(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectLaunch || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster.has_aura(SPELL_SHAMAN_MAELSTROM_CONTROLLER) {
        return;
    }
    let energize_amount = if ctx.state.i32_slots[0] > 0 {
        ctx.state.i32_slots[0]
    } else if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        DEFAULT_LIGHTNING_BOLT_OVERLOAD_MAELSTROM
    };
    overload_energize_cast(
        ctx,
        SPELL_SHAMAN_LIGHTNING_BOLT_OVERLOAD_ENERGIZE,
        energize_amount,
    );
}

/// `45_284` / `45_297` - Mastery: Elemental Overload Proc (`spell_shaman.cpp:651-670`).
fn handle_mastery_elemental_overload_proc(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster.has_aura(SPELL_SHAMAN_MASTERY_ELEMENTAL_OVERLOAD) {
        return;
    }
    let overload_pct = if ctx.state.i32_slots[1] > 0 {
        ctx.state.i32_slots[1]
    } else if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        DEFAULT_ELEMENTAL_OVERLOAD_DAMAGE_PCT
    };
    ctx.hit_damage = calculate_pct_i32(ctx.hit_damage, overload_pct);
}

/// `30_884` - Nature's Guardian (`spell_shaman.cpp:672-684`).
fn handle_natures_guardian(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckEffectProc || ctx.effect_index != 0 {
        return;
    }
    let action_target = ctx.target.as_ref().unwrap_or(&ctx.owner);
    let threshold_pct = if ctx.amount > 0 {
        ctx.amount
    } else {
        DEFAULT_NATURES_GUARDIAN_THRESHOLD_PCT
    };
    ctx.allow_proc = health_below_pct(action_target, threshold_pct);
}

/// `2_645` - Ghost Wolf / Spirit Wolf (`spell_shaman.cpp:686-712`).
fn handle_spirit_wolf(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            if ctx.owner.has_aura(SPELL_SHAMAN_SPIRIT_WOLF_TALENT)
                && ctx.owner.has_aura(SPELL_SHAMAN_GHOST_WOLF)
            {
                aura_cast_triggered(
                    ctx,
                    ctx.owner.guid,
                    SPELL_SHAMAN_SPIRIT_WOLF_PERIODIC,
                    None,
                    true,
                );
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let owner_guid = ctx.owner.guid;
            for aura_id in [
                SPELL_SHAMAN_SPIRIT_WOLF_PERIODIC,
                SPELL_SHAMAN_SPIRIT_WOLF_AURA,
            ] {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: owner_guid,
                    spell_id: aura_id,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
        }
        _ => {}
    }
}

/// `51_564` - Tidal Waves (`spell_shaman.cpp:714-736`).
fn handle_tidal_waves(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let amount = if ctx.amount != 0 {
        ctx.amount
    } else {
        DEFAULT_TIDAL_WAVES_PCT
    };
    let owner_guid = ctx.owner.guid;
    let original_caster = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: owner_guid,
        target: owner_guid,
        spell_id: SPELL_SHAMAN_TIDAL_WAVES,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [Some(amount.saturating_neg()), Some(amount), None],
        original_caster,
        triggering_aura_spell_id: Some(ctx.spell_id),
        cast_item_guid: None,
    });
}

/// `28_823` - Totemic Power / T3 6P Bonus (`spell_shaman.cpp:738-790`).
fn handle_t3_6p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let Some(target) = ctx.target.as_ref() else {
        return;
    };
    let target_guid = target.guid;
    let target_class = target.class_id;
    let spell_id = match target_class {
        CLASS_PALADIN | CLASS_PRIEST | CLASS_SHAMAN | CLASS_DRUID => SPELL_SHAMAN_TOTEMIC_POWER_MP5,
        CLASS_MAGE | CLASS_WARLOCK => SPELL_SHAMAN_TOTEMIC_POWER_SPELL_POWER,
        CLASS_HUNTER | CLASS_ROGUE => SPELL_SHAMAN_TOTEMIC_POWER_ATTACK_POWER,
        CLASS_WARRIOR => SPELL_SHAMAN_TOTEMIC_POWER_ARMOR,
        _ => return,
    };
    aura_cast_triggered(ctx, target_guid, spell_id, None, true);
}

/// `28_820` - Lightning Shield / T3 8P Bonus (`spell_shaman.cpp:792-808`).
fn handle_t3_8p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 1 {
        return;
    }
    ctx.prevent_default_action();
    let has_lightning_shield = ctx
        .owner
        .active_aura_spell_ids
        .iter()
        .copied()
        .any(is_lightning_shield_spell);
    if !has_lightning_shield {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: ctx.owner.guid,
            spell_id: ctx.spell_id,
            caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// `64_928` - Item - Shaman T8 Elemental 4P Bonus (`spell_shaman.cpp:810-844`).
fn handle_t8_elemental_4p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc {
        return;
    }
    let damage = ctx.proc_damage;
    emit_periodic_split_proc_cast(
        ctx,
        damage,
        SPELL_SHAMAN_ELECTRIFIED,
        DEFAULT_T8_ELEMENTAL_4P_PCT,
        ELECTRIFIED_MAX_TICKS,
    );
}

/// `67_228` - Item - Shaman T9 Elemental 4P Bonus (Lava Burst) (`spell_shaman.cpp:846-880`).
fn handle_t9_elemental_4p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc {
        return;
    }
    let damage = ctx.proc_damage;
    emit_periodic_split_proc_cast(
        ctx,
        damage,
        SPELL_SHAMAN_LAVA_BURST_BONUS_DAMAGE,
        DEFAULT_T9_ELEMENTAL_4P_PCT,
        LAVA_BURST_BONUS_DAMAGE_MAX_TICKS,
    );
}

/// `70_817` - Item - Shaman T10 Elemental 4P Bonus (`spell_shaman.cpp:882-912`).
fn handle_t10_elemental_4p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let Some(target) = ctx.target.as_ref() else {
        return;
    };
    let target_guid = target.guid;
    let Some(flame_shock_id) = target
        .active_aura_spell_ids
        .iter()
        .copied()
        .find(|&id| is_flame_shock_spell(id))
    else {
        return;
    };
    let extend_secs = if ctx.amount > 0 {
        ctx.amount
    } else {
        DEFAULT_T10_ELEMENTAL_4P_EXTEND_SECS
    };
    let current_duration = if ctx.duration_ms > 0 {
        ctx.duration_ms
    } else {
        FLAME_SHOCK_BASE_DURATION_MS
    };
    let current_max = if ctx.max_duration_ms > 0 {
        ctx.max_duration_ms
    } else {
        FLAME_SHOCK_BASE_DURATION_MS
    };
    let new_duration = current_duration.saturating_add(extend_secs.saturating_mul(1_000));
    let refresh_max = new_duration > current_max;
    ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
        target: target_guid,
        spell_id: flame_shock_id,
        caster_filter: Some(ctx.owner.guid),
        duration_ms: new_duration,
        refresh_max,
    });
}

/// `70_808` - Item - Shaman T10 Restoration 4P Bonus (`spell_shaman.cpp:914-948`).
fn handle_t10_restoration_4p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc {
        return;
    }
    let heal = ctx.proc_heal;
    emit_periodic_split_proc_cast(
        ctx,
        heal,
        SPELL_SHAMAN_CHAINED_HEAL,
        DEFAULT_T10_RESTORATION_4P_PCT,
        CHAINED_HEAL_MAX_TICKS,
    );
}

/// `33_757` - Windfury Weapon (`spell_shaman.cpp:950-975`).
fn handle_windfury_weapon(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some(main_hand_guid) = ctx
        .cast_item_guid
        .or(ctx.state.guid_slot)
        .filter(|guid| !guid.is_empty())
    else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    let original_caster = ctx.original_caster_guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: caster_guid,
        target: caster_guid,
        spell_id: SPELL_SHAMAN_WINDFURY_ENCHANTMENT,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster,
        triggering_aura_spell_id: None,
        cast_item_guid: Some(main_hand_guid),
    });
}
