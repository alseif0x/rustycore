// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item `SpellScript` + `AuraScript` implementations (Shard C2:
//! `spell_item.cpp` lines 2993–3603, 22 `ScriptName` registrations from
//! `spell_item_nitro_boosts` through `spell_item_toc25_heroic_caster_trinket`).

use rand::Rng;
use wow_constants::{Class, SpellCastResult};
use wow_core::ObjectGuid;
use wow_data::spell::{
    PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, PROC_FLAG_DEAL_HELPFUL_SPELL_LIKE_CPP,
};

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::item_c1::{
    AURA_REMOVE_BY_DEFAULT, ITEM_STATE_DESPAWN_BIT, aura_cast_simple, has_cast_item, roll_chance_i,
    spell_cast_with_flags,
};

// C++ `enum NitroBoosts` (`spell_item.cpp:2993-2998`).
const SPELL_NITRO_BOOSTS_SUCCESS: u32 = 54_861;
const SPELL_NITRO_BOOSTS_BACKFIRE: u32 = 54_621;
const SPELL_NITRO_BOOSTS_PARACHUTE: u32 = 54_649;
const NITRO_BOOSTS_IS_DUNGEON_BIT: u32 = 1 << 0;
const NITRO_BACKFIRE_HAS_Z_BIT: u32 = 1 << 0;

// C++ `enum RocketBoots` (`spell_item.cpp:3064-3067`).
const SPELL_ROCKET_BOOTS_PROC: u32 = 30_452;
const ROCKET_BOOTS_IN_WATER_BIT: u32 = 1 << 0;
const ROCKET_BOOTS_DROP_BG_FLAG_BIT: u32 = 1 << 1;

// `spell_item_runic_healing_injector` (`spell_item.cpp:3105-3124`):
// `SKILL_ENGINEERING = 202` profession rank spells (Apprentice..Grand Master).
const ENGINEERING_PROFESSION_SPELLS: [u32; 6] = [4_036, 4_037, 4_038, 12_656, 30_350, 51_306];
const RUNIC_INJECTOR_HAS_ENGINEERING_BIT: u32 = 1 << 0;

// C++ `enum PygmyOil` (`spell_item.cpp:3126-3130`).
const SPELL_PYGMY_OIL_PYGMY_AURA: u32 = 53_806;
const SPELL_PYGMY_OIL_SMALLER_AURA: u32 = 53_805;
const PYGMY_OIL_MIN_STACKS: u8 = 5;
const PYGMY_OIL_PYGMY_DURATION_MS: i32 = 600_000;

// C++ `enum ChickenCover` (`spell_item.cpp:3177-3183`):
// `QUEST_CHICKEN_PARTY = 12702`, `QUEST_FLOWN_THE_COOP = 12532`.
const SPELL_CHICKEN_NET: u32 = 51_959;
const SPELL_CAPTURE_CHICKEN_ESCAPE: u32 = 51_037;
const CHICKEN_COVER_QUEST_NOT_INCOMPLETE_BIT: u32 = 1 << 0;
const CHICKEN_COVER_KILL_TARGET_BIT: u32 = 1 << 1;

// C++ `enum GreatmothersSoulcather` (`spell_item.cpp:3233-3236`).
const SPELL_FORCE_CAST_SUMMON_GNOME_SOUL: u32 = 46_486;

// C++ `enum ShardOfTheScale` (`spell_item.cpp:3251-3258`).
const SPELL_PURIFIED_CAUTERIZING_HEAL: u32 = 69_733;
const SPELL_PURIFIED_SEARING_FLAMES: u32 = 69_729;
const SPELL_SHINY_CAUTERIZING_HEAL: u32 = 69_734;
const SPELL_SHINY_SEARING_FLAMES: u32 = 69_730;

// C++ `enum SoulPreserver` (`spell_item.cpp:3308-3314`).
const SPELL_SOUL_PRESERVER_DRUID: u32 = 60_512;
const SPELL_SOUL_PRESERVER_PALADIN: u32 = 60_513;
const SPELL_SOUL_PRESERVER_PRIEST: u32 = 60_514;
const SPELL_SOUL_PRESERVER_SHAMAN: u32 = 60_515;

// C++ `enum ExaltedSunwellNeck` (`spell_item.cpp:3360-3376`).
const SPELL_LIGHTS_WRATH: u32 = 45_479;
const SPELL_ARCANE_BOLT: u32 = 45_429;
const SPELL_LIGHTS_STRENGTH: u32 = 45_480;
const SPELL_ARCANE_STRIKE: u32 = 45_428;
const SPELL_LIGHTS_WARD: u32 = 45_432;
const SPELL_ARCANE_INSIGHT: u32 = 45_431;
const SPELL_LIGHTS_SALVATION: u32 = 45_478;
const SPELL_ARCANE_SURGE: u32 = 45_430;
const FACTION_ALDOR: i32 = 932;
const FACTION_SCRYERS: i32 = 934;
const SUNWELL_EXALTED_ALDOR_BIT: u32 = 1 << 0;
const SUNWELL_EXALTED_SCRYERS_BIT: u32 = 1 << 1;

// C++ `SharedDefines.h:3111, 3299` (`spell_item_toy_train_set_pulse`).
const EMOTE_ONESHOT_TRAIN: i32 = 275;
const TEXT_EMOTE_TRAIN: i32 = 264;

// C++ `enum DeathChoiceSpells` (`spell_item.cpp:3463-3471`).
const SPELL_DEATH_CHOICE_NORMAL_AURA: u32 = 67_702;
const SPELL_DEATH_CHOICE_NORMAL_AGILITY: u32 = 67_703;
const SPELL_DEATH_CHOICE_NORMAL_STRENGTH: u32 = 67_708;
const SPELL_DEATH_CHOICE_HEROIC_AURA: u32 = 67_771;
const SPELL_DEATH_CHOICE_HEROIC_AGILITY: u32 = 67_772;
const SPELL_DEATH_CHOICE_HEROIC_STRENGTH: u32 = 67_773;
const DEATH_CHOICE_STATS_SET_BIT: u32 = 1 << 0;

// C++ `enum TrinketStackSpells` (`spell_item.cpp:3523-3537`).
const SPELL_LIGHTNING_CAPACITOR_STACK: u32 = 37_658;
const SPELL_LIGHTNING_CAPACITOR_TRIGGER: u32 = 37_661;
const SPELL_THUNDER_CAPACITOR_STACK: u32 = 54_842;
const SPELL_THUNDER_CAPACITOR_TRIGGER: u32 = 54_843;
const SPELL_TOC25_CASTER_TRINKET_NORMAL_STACK: u32 = 67_713;
const SPELL_TOC25_CASTER_TRINKET_NORMAL_TRIGGER: u32 = 67_714;
const SPELL_TOC25_CASTER_TRINKET_HEROIC_STACK: u32 = 67_759;
const SPELL_TOC25_CASTER_TRINKET_HEROIC_TRIGGER: u32 = 67_760;

/// Register all 22 Item Shard C2 `ScriptName` bindings.
pub(super) fn register_c2(reg: &mut SpellScriptRegistryLikeCpp) {
    register_c2_consumables_and_quest_items(reg);
    register_c2_trinkets_and_necks(reg);
    register_c2_trinket_stacks(reg);
}

fn register_c2_consumables_and_quest_items(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_item_nitro_boosts",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_nitro_boosts),
    );
    reg.register_aura_script(
        "spell_item_nitro_boosts_backfire",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::OnEffectApply,
                Ah::OnEffectPeriodic,
                Ah::AfterEffectRemove,
            ],
            handle_nitro_boosts_backfire,
        ),
    );
    reg.register_spell_script(
        "spell_item_rocket_boots",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast, Sh::EffectHitTarget], handle_rocket_boots),
    );
    reg.register_spell_script(
        "spell_item_runic_healing_injector",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_runic_healing_injector),
    );
    reg.register_spell_script(
        "spell_item_pygmy_oil",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_pygmy_oil),
    );
    reg.register_spell_script(
        "spell_item_unusual_compass",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_unusual_compass),
    );
    reg.register_spell_script(
        "spell_item_chicken_cover",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_chicken_cover),
    );
    reg.register_spell_script(
        "spell_item_muisek_vessel",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_muisek_vessel),
    );
    reg.register_spell_script(
        "spell_item_greatmothers_soulcatcher",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_greatmothers_soulcatcher),
    );
    reg.register_spell_script(
        "spell_item_toy_train_set_pulse",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget, Sh::ObjectAreaTargetSelect],
            handle_toy_train_set_pulse,
        ),
    );
}

fn register_c2_trinkets_and_necks(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;

    let shard_handler =
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_shard_of_the_scale);
    reg.register_aura_script_with_args(
        "spell_item_purified_shard_of_the_scale",
        shard_handler,
        ScriptArgsLikeCpp::SpellPair(
            SPELL_PURIFIED_CAUTERIZING_HEAL,
            SPELL_PURIFIED_SEARING_FLAMES,
        ),
    );
    reg.register_aura_script_with_args(
        "spell_item_shiny_shard_of_the_scale",
        shard_handler,
        ScriptArgsLikeCpp::SpellPair(SPELL_SHINY_CAUTERIZING_HEAL, SPELL_SHINY_SEARING_FLAMES),
    );

    reg.register_aura_script(
        "spell_item_soul_preserver",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_soul_preserver),
    );

    let sunwell_handler =
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckProc, Ah::OnEffectProc], handle_sunwell_neck);
    for (name, aldor_spell, scryers_spell) in [
        (
            "spell_item_sunwell_exalted_caster_neck",
            SPELL_LIGHTS_WRATH,
            SPELL_ARCANE_BOLT,
        ),
        (
            "spell_item_sunwell_exalted_melee_neck",
            SPELL_LIGHTS_STRENGTH,
            SPELL_ARCANE_STRIKE,
        ),
        (
            "spell_item_sunwell_exalted_tank_neck",
            SPELL_LIGHTS_WARD,
            SPELL_ARCANE_INSIGHT,
        ),
        (
            "spell_item_sunwell_exalted_healer_neck",
            SPELL_LIGHTS_SALVATION,
            SPELL_ARCANE_SURGE,
        ),
    ] {
        reg.register_aura_script_with_args(
            name,
            sunwell_handler,
            ScriptArgsLikeCpp::SpellPair(aldor_spell, scryers_spell),
        );
    }
}

fn register_c2_trinket_stacks(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;

    reg.register_aura_script(
        "spell_item_death_choice",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_death_choice),
    );

    let trinket_stack_handler = AuraScriptHandlerLikeCpp::new(
        &[Ah::OnEffectProc, Ah::AfterEffectRemove],
        handle_trinket_stack,
    );
    for (name, stack_spell, trigger_spell) in [
        (
            "spell_item_lightning_capacitor",
            SPELL_LIGHTNING_CAPACITOR_STACK,
            SPELL_LIGHTNING_CAPACITOR_TRIGGER,
        ),
        (
            "spell_item_thunder_capacitor",
            SPELL_THUNDER_CAPACITOR_STACK,
            SPELL_THUNDER_CAPACITOR_TRIGGER,
        ),
        (
            "spell_item_toc25_normal_caster_trinket",
            SPELL_TOC25_CASTER_TRINKET_NORMAL_STACK,
            SPELL_TOC25_CASTER_TRINKET_NORMAL_TRIGGER,
        ),
        (
            "spell_item_toc25_heroic_caster_trinket",
            SPELL_TOC25_CASTER_TRINKET_HEROIC_STACK,
            SPELL_TOC25_CASTER_TRINKET_HEROIC_TRIGGER,
        ),
    ] {
        reg.register_aura_script_with_args(
            name,
            trinket_stack_handler,
            ScriptArgsLikeCpp::SpellPair(stack_spell, trigger_spell),
        );
    }
}

/// `spell_item_nitro_boosts` (`spell_item.cpp:3000-3027`).
fn handle_nitro_boosts(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 || !has_cast_item(ctx)
    {
        return;
    }
    let is_dungeon = (ctx.state.flag_bits & NITRO_BOOSTS_IS_DUNGEON_BIT) != 0;
    let success = is_dungeon || roll_chance_i(95);
    let spell_id = if success {
        SPELL_NITRO_BOOSTS_SUCCESS
    } else {
        SPELL_NITRO_BOOSTS_BACKFIRE
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, spell_id);
}

/// `spell_item_nitro_boosts_backfire` (`spell_item.cpp:3029-3062`).
fn handle_nitro_boosts_backfire(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            let cur_z = ctx.owner.z;
            ctx.with_runtime_state_mut(|st| {
                st.f32_slots[0] = cur_z;
                st.flag_bits |= NITRO_BACKFIRE_HAS_Z_BIT;
            });
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            ctx.prevent_default_action();
            let cur_z = ctx.owner.z;
            let falling = ctx.with_runtime_state_mut(|st| {
                let last_z = if (st.flag_bits & NITRO_BACKFIRE_HAS_Z_BIT) != 0 {
                    st.f32_slots[0]
                } else {
                    f32::NEG_INFINITY
                };
                if cur_z < last_z {
                    true
                } else {
                    st.f32_slots[0] = cur_z;
                    st.flag_bits |= NITRO_BACKFIRE_HAS_Z_BIT;
                    false
                }
            });
            if falling {
                let owner = ctx.owner.guid;
                if roll_chance_i(80) {
                    ctx.push_action(aura_cast_simple(
                        owner,
                        owner,
                        SPELL_NITRO_BOOSTS_PARACHUTE,
                        Some(ctx.spell_id),
                    ));
                }
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: owner,
                    spell_id: ctx.spell_id,
                    caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
                cleanup_aura_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid);
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `spell_item_rocket_boots` (`spell_item.cpp:3069-3103`).
fn handle_rocket_boots(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if !ctx.caster.is_player {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            if (ctx.state.flag_bits & ROCKET_BOOTS_IN_WATER_BIT) != 0 {
                ctx.reject_cast(SpellCastResult::OnlyAbovewater as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != 0 {
                return;
            }
            let caster = ctx.caster.guid;
            ctx.state.guid_slot = Some(caster);
            ctx.state.flag_bits |= ROCKET_BOOTS_DROP_BG_FLAG_BIT;
            ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
                target: caster,
                spell_id: SPELL_ROCKET_BOOTS_PROC,
            });
            ctx.cast_triggered(caster, caster, SPELL_ROCKET_BOOTS_PROC);
        }
        _ => {}
    }
}

/// `67489` — Runic Healing Injector (`spell_item_runic_healing_injector`,
/// `spell_item.cpp:3106-3124`).
fn handle_runic_healing_injector(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    let has_engineering = (ctx.state.flag_bits & RUNIC_INJECTOR_HAS_ENGINEERING_BIT) != 0
        || ENGINEERING_PROFESSION_SPELLS
            .iter()
            .any(|&spell_id| ctx.caster.has_known_spell(spell_id));
    if has_engineering {
        ctx.hit_heal = (f64::from(ctx.hit_heal) * 1.25) as i32;
    }
}

/// `spell_item_pygmy_oil` (`spell_item.cpp:3132-3161`).
fn handle_pygmy_oil(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster = ctx.caster.guid;
    if ctx.caster.has_aura(SPELL_PYGMY_OIL_PYGMY_AURA) {
        let duration_ms = if ctx.state.i32_slots[0] > 0 {
            ctx.state.i32_slots[0]
        } else {
            PYGMY_OIL_PYGMY_DURATION_MS
        };
        ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
            target: caster,
            spell_id: SPELL_PYGMY_OIL_PYGMY_AURA,
            caster_filter: None,
            duration_ms,
            refresh_max: false,
        });
        return;
    }
    let smaller_stacks = ctx.caster.aura_stacks(SPELL_PYGMY_OIL_SMALLER_AURA);
    if smaller_stacks < PYGMY_OIL_MIN_STACKS || !roll_chance_i(50) {
        ctx.cast_triggered(caster, caster, SPELL_PYGMY_OIL_SMALLER_AURA);
    } else {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: caster,
            spell_id: SPELL_PYGMY_OIL_SMALLER_AURA,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
        ctx.cast_triggered(caster, caster, SPELL_PYGMY_OIL_PYGMY_AURA);
    }
}

/// `spell_item_unusual_compass` (`spell_item.cpp:3163-3175`).
fn handle_unusual_compass(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let orientation = rand::thread_rng().gen_range(0.0_f32..std::f32::consts::TAU);
    ctx.state.guid_slot = Some(ctx.caster.guid);
    ctx.state.f32_slots[0] = orientation;
    ctx.state.flag_bits |= 1;
}

/// `spell_item_chicken_cover` (`spell_item.cpp:3185-3216`).
fn handle_chicken_cover(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    let Some((target_guid, has_net, target_health)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.has_aura(SPELL_CHICKEN_NET), t.health))
    else {
        return;
    };
    if has_net || (ctx.state.flag_bits & CHICKEN_COVER_QUEST_NOT_INCOMPLETE_BIT) != 0 {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_CAPTURE_CHICKEN_ESCAPE);
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= CHICKEN_COVER_KILL_TARGET_BIT;
    let kill_delta = -i64::try_from(target_health.max(1)).unwrap_or(i64::MAX);
    ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
        target: target_guid,
        delta: kill_delta,
    });
}

/// `spell_item_muisek_vessel` (`spell_item.cpp:3218-3231`).
fn handle_muisek_vessel(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(creature_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && !t.is_alive && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    ctx.state.guid_slot = Some(creature_guid);
    ctx.state.flag_bits |= ITEM_STATE_DESPAWN_BIT;
}

/// `spell_item_greatmothers_soulcatcher` (`spell_item.cpp:3237-3249`).
fn handle_greatmothers_soulcatcher(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let has_target = ctx.target.as_ref().is_some_and(|t| !t.guid.is_empty());
    if !has_target {
        return;
    }
    let caster = ctx.caster.guid;
    let action = spell_cast_with_flags(ctx, caster, caster, SPELL_FORCE_CAST_SUMMON_GNOME_SOUL, 0);
    ctx.push_action(action);
}

/// `69755` / `69739` — Shard of the Scale (`spell_item_shard_of_the_scale`,
/// `spell_item.cpp:3266-3306`).
fn handle_shard_of_the_scale(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let Some((heal_proc, damage_proc)) = ctx.args.spell_pair() else {
        return;
    };
    let caster = ctx.owner.guid;
    let target = ctx.target.as_ref().map_or(caster, |t| t.guid);
    if (ctx.proc_type_mask & PROC_FLAG_DEAL_HELPFUL_SPELL_LIKE_CPP) != 0 {
        ctx.push_action(aura_cast_simple(
            caster,
            target,
            heal_proc,
            Some(ctx.spell_id),
        ));
    }
    if (ctx.proc_type_mask & PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP) != 0 {
        ctx.push_action(aura_cast_simple(
            caster,
            target,
            damage_proc,
            Some(ctx.spell_id),
        ));
    }
}

/// `spell_item_soul_preserver` (`spell_item.cpp:3316-3358`).
fn handle_soul_preserver(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let proc_spell = match ctx.owner.class_id {
        c if c == Class::Druid as u8 => SPELL_SOUL_PRESERVER_DRUID,
        c if c == Class::Paladin as u8 => SPELL_SOUL_PRESERVER_PALADIN,
        c if c == Class::Priest as u8 => SPELL_SOUL_PRESERVER_PRIEST,
        c if c == Class::Shaman as u8 => SPELL_SOUL_PRESERVER_SHAMAN,
        _ => return,
    };
    let owner = ctx.owner.guid;
    ctx.push_action(aura_cast_simple(
        owner,
        owner,
        proc_spell,
        Some(ctx.spell_id),
    ));
}

/// `45481`–`45484` — Exalted Sunwell Necklaces (`spell_item_sunwell_neck`,
/// `spell_item.cpp:3390-3437`).
fn handle_sunwell_neck(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if !ctx.owner.is_player {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 0 {
                return;
            }
            ctx.prevent_default_action();
            if !ctx.owner.is_player {
                return;
            }
            let Some((aldor_spell, scryers_spell)) = ctx.args.spell_pair() else {
                return;
            };
            let Some(state) =
                get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
            else {
                return;
            };
            let aldor_exalted = (state.flag_bits & SUNWELL_EXALTED_ALDOR_BIT) != 0
                || state.i32_slots[0] == FACTION_ALDOR;
            let scryers_exalted = (state.flag_bits & SUNWELL_EXALTED_SCRYERS_BIT) != 0
                || state.i32_slots[0] == FACTION_SCRYERS;
            let owner = ctx.owner.guid;
            let target = ctx.target.as_ref().map_or(owner, |t| t.guid);
            if aldor_exalted {
                ctx.push_action(aura_cast_simple(
                    owner,
                    target,
                    aldor_spell,
                    Some(ctx.spell_id),
                ));
            }
            if scryers_exalted {
                ctx.push_action(aura_cast_simple(
                    owner,
                    target,
                    scryers_spell,
                    Some(ctx.spell_id),
                ));
            }
        }
        _ => {}
    }
}

/// `spell_item_toy_train_set_pulse` (`spell_item.cpp:3439-3461`).
fn handle_toy_train_set_pulse(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            ctx.target_list.retain(ObjectGuid::is_player);
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != 0 {
                return;
            }
            let Some((target_guid, race_id, class_id)) = ctx
                .target
                .as_ref()
                .filter(|t| t.is_player && !t.guid.is_empty())
                .map(|t| (t.guid, t.race_id, t.class_id))
            else {
                return;
            };
            ctx.state.guid_slot = Some(target_guid);
            ctx.state.i32_slots[0] = EMOTE_ONESHOT_TRAIN;
            ctx.state.i32_slots[1] = TEXT_EMOTE_TRAIN;
            ctx.state.i32_slots[2] = i32::from(race_id);
            ctx.state.i32_slots[3] = i32::from(class_id);
            ctx.state.flag_bits |= 1;
        }
        _ => {}
    }
}

fn death_choice_prefers_strength(ctx: &AuraScriptCtxLikeCpp) -> bool {
    if let Some(state) =
        get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
        && ((state.flag_bits & DEATH_CHOICE_STATS_SET_BIT) != 0
            || state.f32_slots[0] > 0.0
            || state.f32_slots[1] > 0.0)
    {
        return state.f32_slots[0] > state.f32_slots[1];
    }
    let class_id = ctx.owner.class_id;
    class_id == Class::Warrior as u8
        || class_id == Class::Paladin as u8
        || class_id == Class::DeathKnight as u8
}

/// `67702` / `67771` — Death's Choice / Death's Verdict (`spell_item_death_choice`,
/// `spell_item.cpp:3473-3521`).
fn handle_death_choice(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let prefers_strength = death_choice_prefers_strength(ctx);
    let buff_spell = match ctx.spell_id {
        SPELL_DEATH_CHOICE_NORMAL_AURA => {
            if prefers_strength {
                SPELL_DEATH_CHOICE_NORMAL_STRENGTH
            } else {
                SPELL_DEATH_CHOICE_NORMAL_AGILITY
            }
        }
        SPELL_DEATH_CHOICE_HEROIC_AURA => {
            if prefers_strength {
                SPELL_DEATH_CHOICE_HEROIC_STRENGTH
            } else {
                SPELL_DEATH_CHOICE_HEROIC_AGILITY
            }
        }
        _ => return,
    };
    let owner = ctx.owner.guid;
    ctx.push_action(aura_cast_simple(
        owner,
        owner,
        buff_spell,
        Some(ctx.spell_id),
    ));
}

/// `37657` / `54841` / `67712` / `67758` — Stacking caster proc trinkets
/// (`spell_item_trinket_stack`, `spell_item.cpp:3539-3603`).
fn handle_trinket_stack(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let Some((stack_spell, trigger_spell)) = ctx.args.spell_pair() else {
        return;
    };
    let owner = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectProc => {
            ctx.prevent_default_action();
            let current_stacks = ctx.owner.aura_stacks(stack_spell);
            let action_target = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty());
            ctx.push_action(aura_cast_simple(
                owner,
                owner,
                stack_spell,
                Some(ctx.spell_id),
            ));
            let new_stacks = i32::from(current_stacks.saturating_add(1));
            if new_stacks < ctx.amount {
                return;
            }
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner,
                spell_id: stack_spell,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
            if let Some(target_guid) = action_target {
                ctx.push_action(aura_cast_simple(
                    owner,
                    target_guid,
                    trigger_spell,
                    Some(ctx.spell_id),
                ));
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner,
                spell_id: stack_spell,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}
