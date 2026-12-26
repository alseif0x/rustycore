// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Generic `SpellScript` + `AuraScript` implementations (Shard B3: `spell_generic.cpp`
//! lines 2880–3584, final 19 `ScriptName` registrations from
//! `spell_gen_remove_on_health_pct` through `spell_gen_vehicle_scaling`, including
//! both `spell_pvp_trinket_wotf_shared_cd` `WithArgs` bindings and stateful
//! `spell_gen_turkey_marker`).

use rand::Rng;
use wow_constants::ShapeShiftForm;
use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_world_core::session::game_time_ms_like_cpp;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, ScriptArgsLikeCpp, SpellHookKindLikeCpp, SpellScriptDispatchFnLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::generic_b1::{
    AURA_REMOVE_BY_DEFAULT, AURA_REMOVE_BY_ENEMY_SPELL, aura_cast_triggered,
    aura_cast_triggered_with_bp0, calculate_pct_u64, emit_spell_cast, roll_chance_i,
};

/// Default `EFFECT_1` health-removal threshold (`90%`) for `38772`/`43937`/`62331`/`62418`.
const DEFAULT_REMOVE_ON_HEALTH_PCT: i32 = 90;

/// Single-effect Grievous Wound spell IDs bound to `spell_gen_remove_on_full_health`
/// that allow tick 1 before checking full health (`spell_generic.cpp:2908-2920`).
const REMOVE_ON_FULL_HEALTH_SINGLE_EFFECT_SPELLS: [u32; 4] = [31_956, 38_801, 58_517, 59_262];

// C++ `enum SeaforiumSpells` & `GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING` (`SharedDefines.h:2860`).
const SPELL_PLANT_CHARGES_CREDIT_ACHIEVEMENT: u32 = 60_937;
const GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING: i32 = 33;

// C++ `EmoteArray` for `spell_gen_spectator_cheer_trigger` (`spell_generic.cpp:3168`, `SharedDefines.h`).
const SPECTATOR_CHEER_EMOTES: [i32; 3] = [4, 5, 21];

// C++ `PlayerInteractionType::SpiritHealer` (`DBCEnums.h:1746`).
const PLAYER_INTERACTION_TYPE_SPIRIT_HEALER: i32 = 18;

// C++ `enum TournamentMountsSpells` & `SPELL_CUSTOM_ERROR_MUST_HAVE_LANCE_EQUIPPED` (`SharedDefines.h:1857`).
const SPELL_LANCE_EQUIPPED: u32 = 62_853;
const SPELL_CUSTOM_ERROR_MUST_HAVE_LANCE_EQUIPPED: u32 = 60;

// C++ `enum MountedDuelSpells` (`spell_generic.cpp:3257-3261`).
const SPELL_ON_TOURNAMENT_MOUNT: u32 = 63_034;
const SPELL_MOUNTED_DUEL: u32 = 62_875;

// C++ `enum Teleporting` (`spell_generic.cpp:3317-3323`).
const AREA_VIOLET_CITADEL_SPIRE: u32 = 4_637;
const SPELL_TELEPORT_SPIRE_DOWN: u32 = 59_316;
const SPELL_TELEPORT_SPIRE_UP: u32 = 59_314;

// C++ `enum PvPTrinketTriggeredSpells` (`spell_generic.cpp:3386-3390`).
const SPELL_WILL_OF_THE_FORSAKEN_COOLDOWN_TRIGGER: u32 = 72_752;
const SPELL_WILL_OF_THE_FORSAKEN_COOLDOWN_TRIGGER_WOTF: u32 = 72_757;

// C++ `enum FriendOrFowl` (`spell_generic.cpp:3431-3434`).
const SPELL_TURKEY_VENGEANCE: u32 = 25_285;
const TURKEY_MARKER_VENGEANCE_STACKS: u8 = 15;
const DEFAULT_TURKEY_MARKER_MAX_DURATION_MS: u32 = 30_000;

// C++ `enum FoamSword` (`spell_generic.cpp:3474-3481`).
const FOAM_SWORD_ITEM_IDS: [u32; 5] = [45_061, 45_176, 45_177, 45_178, 45_179];

// C++ `enum VampiricTouch` (`spell_generic.cpp:3507-3510`).
const SPELL_VAMPIRIC_TOUCH_HEAL: u32 = 52_724;

// C++ `enum VehicleScaling` (`spell_generic.cpp:3540-3543`).
const SPELL_GEAR_SCALING: u32 = 66_668;
const VEHICLE_SCALING_BASE_ILVL_GEAR: u16 = 205;
const VEHICLE_SCALING_BASE_ILVL_DEFAULT: u16 = 170;

/// Scratch / runtime state flag bits for Shard B3 scripts.
const REMOVE_ON_FULL_HEALTH_ONLY_EFFECT_FLAG: u32 = 1 << 0;
const SEAFORIUM_HIT_DESTRUCTIBLE_BUILDING_FLAG: u32 = 1 << 0;
const SPECTATOR_CHEER_EMOTE_TRIGGERED_FLAG: u32 = 1 << 0;
const SPIRIT_HEALER_CONFIRM_OPEN_FLAG: u32 = 1 << 0;
const TOURNAMENT_TARGET_CHARMER_HAS_MOUNT_AURA_FLAG: u32 = 1 << 0;
const TURKEY_MARKER_SYNTHETIC_CLOCK_FLAG: u32 = 1 << 0;
const FOAM_SWORD_ALREADY_OWNED_FLAG: u32 = 1 << 0;
const FOAM_SWORD_CREATED_FLAG: u32 = 1 << 1;

const AURA_SCRIPTS_B3: &[(&str, &[AuraHookKindLikeCpp], AuraScriptDispatchFnLikeCpp)] = &[
    (
        "spell_gen_remove_on_health_pct",
        &[
            AuraHookKindLikeCpp::OnEffectPeriodic,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_remove_on_health_pct,
    ),
    (
        "spell_gen_remove_on_full_health",
        &[
            AuraHookKindLikeCpp::OnEffectPeriodic,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_remove_on_full_health,
    ),
    (
        "spell_gen_remove_on_full_health_pct",
        &[AuraHookKindLikeCpp::OnEffectPeriodic],
        handle_remove_on_full_health_pct,
    ),
    (
        "spell_gen_tournament_pennant",
        &[AuraHookKindLikeCpp::OnEffectApply],
        handle_tournament_pennant,
    ),
    (
        "spell_gen_turkey_marker",
        &[
            AuraHookKindLikeCpp::AfterEffectApply,
            AuraHookKindLikeCpp::OnEffectPeriodic,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_turkey_marker,
    ),
    (
        "spell_gen_vampiric_touch",
        &[AuraHookKindLikeCpp::OnEffectProc],
        handle_vampiric_touch,
    ),
    (
        "spell_gen_vehicle_scaling",
        &[
            AuraHookKindLikeCpp::DoEffectCalcAmount,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_vehicle_scaling,
    ),
];

const SPELL_SCRIPTS_B3: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    (
        "spell_gen_seaforium_blast",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_seaforium_blast,
    ),
    (
        "spell_gen_spectator_cheer_trigger",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_spectator_cheer_trigger,
    ),
    (
        "spell_gen_spirit_healer_res",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_spirit_healer_res,
    ),
    (
        "spell_gen_summon_tournament_mount",
        &[SpellHookKindLikeCpp::CheckCast],
        handle_summon_tournament_mount,
    ),
    (
        "spell_gen_throw_shield",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_throw_shield,
    ),
    (
        "spell_gen_tournament_duel",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_tournament_duel,
    ),
    (
        "spell_gen_teleporting",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_teleporting,
    ),
    (
        "spell_gen_trigger_exclude_caster_aura_spell",
        &[SpellHookKindLikeCpp::AfterCast],
        handle_trigger_exclude_caster_aura_spell,
    ),
    (
        "spell_gen_trigger_exclude_target_aura_spell",
        &[SpellHookKindLikeCpp::AfterHit],
        handle_trigger_exclude_target_aura_spell,
    ),
    (
        "spell_gen_upper_deck_create_foam_sword",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_upper_deck_create_foam_sword,
    ),
];

/// Register all 19 Generic Shard B3 `ScriptName` bindings into `reg`.
pub(super) fn register_b3(reg: &mut SpellScriptRegistryLikeCpp) {
    for &(name, hooks, f) in AURA_SCRIPTS_B3 {
        reg.register_aura_script(name, AuraScriptHandlerLikeCpp::new(hooks, f));
    }
    for &(name, hooks, f) in SPELL_SCRIPTS_B3 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }

    let shared_cd = SpellScriptHandlerLikeCpp::new(
        &[SpellHookKindLikeCpp::AfterCast],
        handle_pvp_trinket_wotf_shared_cd,
    );
    reg.register_spell_script_with_args(
        "spell_pvp_trinket_shared_cd",
        shared_cd,
        ScriptArgsLikeCpp::SpellId(SPELL_WILL_OF_THE_FORSAKEN_COOLDOWN_TRIGGER),
    );
    reg.register_spell_script_with_args(
        "spell_wotf_shared_cd",
        shared_cd,
        ScriptArgsLikeCpp::SpellId(SPELL_WILL_OF_THE_FORSAKEN_COOLDOWN_TRIGGER_WOTF),
    );
}

/// `38772` / `43937` / `62331` / `62418` — `spell_gen_remove_on_health_pct`
/// (`spell_generic.cpp:2884-2906`).
fn handle_remove_on_health_pct(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if ctx.effect_index != 0 || ctx.owner.max_health == 0 {
                return;
            }
            let owner = ctx.owner.guid;
            let pct = get_aura_script_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid)
                .filter(|st| st.i32_slots[0] > 0)
                .map_or(DEFAULT_REMOVE_ON_HEALTH_PCT, |st| st.i32_slots[0]);
            if ctx.owner.health > calculate_pct_u64(ctx.owner.max_health, pct) {
                ctx.prevent_default_action();
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: owner,
                    spell_id: ctx.spell_id,
                    caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                    remove_mode: AURA_REMOVE_BY_ENEMY_SPELL,
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `31956` / `38801` / `43093` / `58517` / `59262` — `spell_gen_remove_on_full_health`
/// (`spell_generic.cpp:2913-2933`).
fn handle_remove_on_full_health(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if ctx.effect_index != 0 {
                return;
            }
            let (tick_number, flagged_only_effect) = ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = st.i32_slots[0].saturating_add(1);
                (
                    st.i32_slots[0],
                    (st.flag_bits & REMOVE_ON_FULL_HEALTH_ONLY_EFFECT_FLAG) != 0,
                )
            });
            let only_effect = flagged_only_effect
                || REMOVE_ON_FULL_HEALTH_SINGLE_EFFECT_SPELLS.contains(&ctx.spell_id);
            if only_effect && tick_number <= 1 {
                return;
            }
            if ctx.owner.max_health > 0 && ctx.owner.health >= ctx.owner.max_health {
                ctx.prevent_default_action();
                let owner = ctx.owner.guid;
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: owner,
                    spell_id: ctx.spell_id,
                    caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                    remove_mode: AURA_REMOVE_BY_ENEMY_SPELL,
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `70292` / `71316` — `spell_gen_remove_on_full_health_pct` (`spell_generic.cpp:2937-2954`).
fn handle_remove_on_full_health_pct(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 2 {
        return;
    }
    if ctx.owner.max_health > 0 && ctx.owner.health >= ctx.owner.max_health {
        ctx.prevent_default_action();
        let owner = ctx.owner.guid;
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: owner,
            spell_id: ctx.spell_id,
            caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
            remove_mode: AURA_REMOVE_BY_ENEMY_SPELL,
        });
    }
}

/// `spell_gen_seaforium_blast` (`spell_generic.cpp:3142-3166`).
fn handle_seaforium_blast(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let owner_guid = ctx
        .original_caster_guid
        .filter(ObjectGuid::is_player)
        .or_else(|| ctx.caster.is_player.then_some(ctx.caster.guid));
    let Some(owner) = owner_guid else {
        return;
    };
    let is_destructible_building = (ctx.state.flag_bits & SEAFORIUM_HIT_DESTRUCTIBLE_BUILDING_FLAG)
        != 0
        || ctx.state.i32_slots[0] == GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING;
    if !is_destructible_building {
        return;
    }
    ctx.cast_triggered(
        owner,
        ObjectGuid::EMPTY,
        SPELL_PLANT_CHARGES_CREDIT_ACHIEVEMENT,
    );
}

/// `spell_gen_spectator_cheer_trigger` (`spell_generic.cpp:3170-3182`).
fn handle_spectator_cheer_trigger(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if roll_chance_i(40) {
        let idx = rand::thread_rng().gen_range(0..SPECTATOR_CHEER_EMOTES.len());
        ctx.state.i32_slots[0] = SPECTATOR_CHEER_EMOTES[idx];
        ctx.state.guid_slot = Some(ctx.caster.guid);
        ctx.state.flag_bits |= SPECTATOR_CHEER_EMOTE_TRIGGERED_FLAG;
    }
}

/// `17251` — `spell_gen_spirit_healer_res` (`spell_generic.cpp:3184-3208`).
fn handle_spirit_healer_res(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if !ctx.original_caster_guid.is_some_and(|g| g.is_player()) {
        return;
    }
    let Some(npc_guid) = ctx.target.as_ref().map(|t| t.guid) else {
        return;
    };
    ctx.state.guid_slot = Some(npc_guid);
    ctx.state.i32_slots[0] = PLAYER_INTERACTION_TYPE_SPIRIT_HEALER;
    ctx.state.flag_bits |= SPIRIT_HEALER_CONFIRM_OPEN_FLAG;
}

/// C++ `Unit::IsDisallowedMountForm` shapeshift check (`Unit.cpp:8824-8832`):
/// non-zero forms that are not stances (`Battle`/`Defensive`/`Berserker`/`Gladiator`/
/// Monk stances/`Shadowform`) are disallowed while mounting.
const fn is_disallowed_mount_shapeshift_form(form: u8) -> bool {
    const CRANE: u8 = ShapeShiftForm::CraneStance as u8;
    const BATTLE: u8 = ShapeShiftForm::BattleStance as u8;
    const DEFENSIVE: u8 = ShapeShiftForm::DefensiveStance as u8;
    const BERSERKER: u8 = ShapeShiftForm::BerserkerStance as u8;
    const SERPENT: u8 = ShapeShiftForm::SerpentStance as u8;
    const OX: u8 = ShapeShiftForm::OxStance as u8;
    const TIGER: u8 = ShapeShiftForm::TigerStance as u8;
    const SHADOWFORM: u8 = ShapeShiftForm::Shadowform as u8;
    const GLADIATOR: u8 = ShapeShiftForm::GladiatorStance as u8;
    !matches!(
        form,
        0 | CRANE | BATTLE | DEFENSIVE | BERSERKER | SERPENT | OX | TIGER | SHADOWFORM | GLADIATOR
    )
}

/// `spell_gen_summon_tournament_mount` (`spell_generic.cpp:3215-3240`).
fn handle_summon_tournament_mount(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    if is_disallowed_mount_shapeshift_form(ctx.caster.shapeshift_form) {
        ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
            target: ctx.caster.guid,
            aura_type: aura_types::SPELL_AURA_MOD_SHAPESHIFT as u16,
        });
    }
    if !ctx.caster.has_aura(SPELL_LANCE_EQUIPPED) {
        ctx.set_custom_cast_result_message(SPELL_CUSTOM_ERROR_MUST_HAVE_LANCE_EQUIPPED);
    }
}

/// `41213` / `43416` / `69222` / `73076` — `spell_gen_throw_shield` (`spell_generic.cpp:3243-3255`).
fn handle_throw_shield(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) else {
        return;
    };
    let Ok(trigger_spell) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if trigger_spell == 0 {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, target_guid, trigger_spell);
}

/// `spell_gen_tournament_duel` (`spell_generic.cpp:3263-3295`).
fn handle_tournament_duel(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(rider) = ctx.original_caster_guid.filter(|g| !g.is_empty()) else {
        return;
    };
    let Some((target_guid, target_is_player, target_has_mount_aura, target_has_vehicle)) =
        ctx.target.as_ref().map(|t| {
            (
                t.guid,
                t.is_player,
                t.has_aura(SPELL_ON_TOURNAMENT_MOUNT),
                t.vehicle_guid.is_some(),
            )
        })
    else {
        return;
    };

    if target_is_player {
        if target_has_mount_aura && target_has_vehicle {
            ctx.cast_triggered(rider, target_guid, SPELL_MOUNTED_DUEL);
        }
    } else if let Some(target_charmer) = ctx.state.guid_slot.filter(ObjectGuid::is_player)
        && ((ctx.state.flag_bits & TOURNAMENT_TARGET_CHARMER_HAS_MOUNT_AURA_FLAG) != 0
            || target_has_mount_aura)
    {
        ctx.cast_triggered(rider, target_charmer, SPELL_MOUNTED_DUEL);
    }
}

/// `spell_gen_tournament_pennant` (`spell_generic.cpp:3297-3315`).
fn handle_tournament_pennant(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectApply
        || ctx.effect_index != 0
        || ctx.caster_guid.is_empty()
        || !ctx.caster_guid.is_player()
    {
        return;
    }
    let caster_has_vehicle = if ctx.caster_guid == ctx.owner.guid {
        ctx.owner.vehicle_guid.is_some_and(|g| !g.is_empty())
    } else {
        ctx.target
            .as_ref()
            .unwrap_or(&ctx.owner)
            .vehicle_guid
            .is_some_and(|g| !g.is_empty())
    };
    if !caster_has_vehicle {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: ctx.caster_guid,
            spell_id: ctx.spell_id,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// `spell_gen_teleporting` (`spell_generic.cpp:3325-3345`).
fn handle_teleporting(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_player, area_id)) = ctx
        .target
        .as_ref()
        .map(|t| (t.guid, t.is_player, t.area_id))
    else {
        return;
    };
    if !is_player {
        return;
    }
    let tele_spell = if area_id == AREA_VIOLET_CITADEL_SPIRE {
        SPELL_TELEPORT_SPIRE_DOWN
    } else {
        SPELL_TELEPORT_SPIRE_UP
    };
    ctx.cast_triggered(target_guid, target_guid, tele_spell);
}

fn resolve_exclude_aura_spell_id(ctx: &SpellScriptCtxLikeCpp<'_>) -> Option<u32> {
    ctx.args
        .spell_id()
        .filter(|&id| id > 0)
        .or_else(|| u32::try_from(ctx.effect_value).ok().filter(|&id| id > 0))
        .or_else(|| {
            u32::try_from(ctx.state.i32_slots[0])
                .ok()
                .filter(|&id| id > 0)
        })
}

/// `spell_gen_trigger_exclude_caster_aura_spell` (`spell_generic.cpp:3347-3364`).
fn handle_trigger_exclude_caster_aura_spell(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterCast {
        return;
    }
    let Some(exclude_spell_id) = resolve_exclude_aura_spell_id(ctx) else {
        return;
    };
    let caster = ctx.caster.guid;
    ctx.push_action(ScriptActionLikeCpp::AddAura {
        caster,
        target: caster,
        spell_id: exclude_spell_id,
        duration_ms: None,
        stacks: None,
    });
}

/// `spell_gen_trigger_exclude_target_aura_spell` (`spell_generic.cpp:3366-3384`).
fn handle_trigger_exclude_target_aura_spell(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) else {
        return;
    };
    let Some(exclude_spell_id) = resolve_exclude_aura_spell_id(ctx) else {
        return;
    };
    let caster = ctx.caster.guid;
    ctx.push_action(ScriptActionLikeCpp::AddAura {
        caster,
        target: target_guid,
        spell_id: exclude_spell_id,
        duration_ms: None,
        stacks: None,
    });
}

/// `spell_pvp_trinket_wotf_shared_cd<TriggeredSpellId>` (`spell_generic.cpp:3392-3429`).
///
/// Intentionally casts non-triggered (`triggered_flags: 0`, target `EMPTY`) so the
/// client receives `SMSG_SPELL_GO` and displays the shared cooldown.
fn handle_pvp_trinket_wotf_shared_cd(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterCast {
        return;
    }
    let Some(triggered_spell_id) = ctx.args.spell_id() else {
        return;
    };
    let caster = ctx.caster.guid;
    emit_spell_cast(
        ctx,
        caster,
        ObjectGuid::EMPTY,
        triggered_spell_id,
        0,
        [None; 3],
    );
}

/// `25281` — `spell_gen_turkey_marker` (`spell_generic.cpp:3436-3472`).
///
/// Stateful `AuraScript` storing per-stack apply timestamps (`u32` packed losslessly
/// via native-endian bits) in `AuraScriptRuntimeStateLikeCpp::ring_i32`.
fn handle_turkey_marker(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            if ctx.effect_index != 0 {
                return;
            }
            ctx.with_runtime_state_mut(|st| {
                let now_ms = if (st.flag_bits & TURKEY_MARKER_SYNTHETIC_CLOCK_FLAG) != 0 {
                    u32::from_ne_bytes(st.i32_slots[0].to_ne_bytes())
                } else {
                    game_time_ms_like_cpp()
                };
                st.ring_i32.push(i32::from_ne_bytes(now_ms.to_ne_bytes()));
            });
            if ctx.stack_amount >= TURKEY_MARKER_VENGEANCE_STACKS {
                let owner = ctx.owner.guid;
                let original_caster = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
                let aura_spell = ctx.spell_id;
                aura_cast_triggered(
                    ctx,
                    owner,
                    owner,
                    SPELL_TURKEY_VENGEANCE,
                    original_caster,
                    Some(aura_spell),
                );
            }
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if ctx.effect_index != 0 {
                return;
            }
            let max_dur_ms = u32::try_from(ctx.max_duration_ms)
                .ok()
                .filter(|&v| v > 0)
                .unwrap_or(DEFAULT_TURKEY_MARKER_MAX_DURATION_MS);
            let remove_count = ctx.with_runtime_state_mut(|st| {
                let now_ms = if (st.flag_bits & TURKEY_MARKER_SYNTHETIC_CLOCK_FLAG) != 0 {
                    u32::from_ne_bytes(st.i32_slots[0].to_ne_bytes())
                } else {
                    game_time_ms_like_cpp()
                };
                let mut expired = 0usize;
                for &raw in &st.ring_i32 {
                    let apply_ms = u32::from_ne_bytes(raw.to_ne_bytes());
                    if u64::from(apply_ms) + u64::from(max_dur_ms) < u64::from(now_ms) {
                        expired += 1;
                    } else {
                        break;
                    }
                }
                if expired > 0 {
                    st.ring_i32.drain(0..expired);
                }
                expired
            });
            if remove_count > 0 {
                let owner = ctx.owner.guid;
                let delta = -i32::try_from(remove_count).unwrap_or(i32::MAX);
                ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                    target: owner,
                    spell_id: ctx.spell_id,
                    caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                    delta,
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `spell_gen_upper_deck_create_foam_sword` (`spell_generic.cpp:3483-3505`).
fn handle_upper_deck_create_foam_sword(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_player)) = ctx.target.as_ref().map(|t| (t.guid, t.is_player)) else {
        return;
    };
    if !is_player {
        return;
    }
    if (ctx.state.flag_bits & FOAM_SWORD_ALREADY_OWNED_FLAG) != 0
        || ctx
            .cast_item_entry
            .is_some_and(|entry| FOAM_SWORD_ITEM_IDS.contains(&entry))
    {
        return;
    }
    let idx = rand::thread_rng().gen_range(0..FOAM_SWORD_ITEM_IDS.len());
    ctx.state.i32_slots[0] = i32::try_from(FOAM_SWORD_ITEM_IDS[idx]).unwrap_or(i32::MAX);
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= FOAM_SWORD_CREATED_FLAG;
}

/// `52723` / `60501` — `spell_gen_vampiric_touch` (`spell_generic.cpp:3514-3538`).
fn handle_vampiric_touch(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    if ctx.proc_damage == 0 {
        return;
    }
    let bp0 = i32::try_from(ctx.proc_damage / 2).unwrap_or(i32::MAX);
    let actor = ctx.owner.guid;
    let aura_spell = ctx.spell_id;
    aura_cast_triggered_with_bp0(
        ctx,
        actor,
        actor,
        SPELL_VAMPIRIC_TOUCH_HEAL,
        bp0,
        Some(aura_spell),
    );
}

/// `65266` / `65635` / `65636` / `66666` / `66667` / `66668` — `spell_gen_vehicle_scaling`
/// (`spell_generic.cpp:3545-3584`).
///
/// Scales `EFFECT_0` (`MOD_HEALING_PCT`), `EFFECT_1` (`MOD_DAMAGE_PERCENT_DONE`), and
/// `EFFECT_2` (`MOD_INCREASE_HEALTH_PERCENT`) from player average item level stored in
/// runtime state `f32_slots[0]` (`baseItemLevel = 205` for `66668`, `170` otherwise).
fn handle_vehicle_scaling(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoEffectCalcAmount => {
            if ctx.effect_index > 2 || ctx.caster_guid.is_empty() || !ctx.caster_guid.is_player() {
                return;
            }
            let factor = 1.0_f32;
            let base_item_level = if ctx.spell_id == SPELL_GEAR_SCALING {
                VEHICLE_SCALING_BASE_ILVL_GEAR
            } else {
                VEHICLE_SCALING_BASE_ILVL_DEFAULT
            };
            let avg_ilvl =
                get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
                    .map_or(0.0_f32, |st| st.f32_slots[0]);
            if avg_ilvl < f32::from(base_item_level) {
                return;
            }
            let scaled = ((avg_ilvl - f32::from(base_item_level)) * factor)
                .clamp(0.0_f32, f32::from(u16::MAX)) as u16;
            ctx.amount = i32::from(scaled);
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}
