// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Generic `SpellScript` + `AuraScript` implementations (Shard C2:
//! `spell_generic.cpp` lines 4174–4746, 18 `ScriptName` registrations from
//! `spell_gen_pony_mount_check` through
//! `spell_defender_of_azeroth_speak_with_mograine`, including the
//! `spell_gen_mark_of_kazrogal_hellfire` `SpellAndAuraScriptPair`).

use wow_constants::PowerType;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::generic_c1::{AURA_REMOVE_BY_DEFAULT, aura_cast_simple};

// C++ `enum PonySpells` (`spell_generic.cpp:4174-4178`).
const ACHIEV_PONY_UP: u32 = 3_736;
const MOUNT_PONY: u32 = 29_736;

// C++ `enum CorruptinPlagueEntrys` / `enum StasisFieldEntrys` (`spell_generic.cpp:4209-4271`).
const NPC_APEXIS_FLAYER: u32 = 22_175;
const NPC_SHARD_HIDE_BOAR: u32 = 22_180;
const NPC_AETHER_RAY: u32 = 22_181;
const NPC_DAGGERTAIL_LIZARD: u32 = 22_255;
const SPELL_CORRUPTING_PLAGUE: u32 = 40_350;
const SPELL_STASIS_FIELD: u32 = 40_307;
const QUEST_SEARCH_RADIUS: f32 = 15.0;

// C++ `enum SiegeTankControl` (`spell_generic.cpp:4323-4326`).
const SPELL_SIEGE_TANK_CONTROL: u32 = 47_963;

// C++ `enum FreezingCircleMisc` (`spell_generic.cpp:4341-4348`).
const SPELL_FREEZING_CIRCLE_PIT_OF_SARON_NORMAL: u32 = 69_574;
const SPELL_FREEZING_CIRCLE_PIT_OF_SARON_HEROIC: u32 = 70_276;
const SPELL_FREEZING_CIRCLE: u32 = 34_787;
const SPELL_FREEZING_CIRCLE_SCENARIO: u32 = 141_383;
const MAP_ID_PIT_OF_SARON: u16 = 658;
const MAP_ID_BLOOD_IN_THE_SNOW_SCENARIO: u16 = 1_130;
const FREEZING_CIRCLE_DUNGEON_BIT: u32 = 1 << 0;
const FREEZING_CIRCLE_HEROIC_BIT: u32 = 1 << 1;

// C++ `enum CannonBlast` (`spell_generic.cpp:4408-4412`).
const SPELL_CANNON_BLAST_DAMAGE: u32 = 42_576;

// C++ `UnitStandStateType::UNIT_STAND_STATE_SUBMERGED` (`UnitDefines.h:46`).
const UNIT_STAND_STATE_SUBMERGED: i32 = 9;

// C++ `enum KazrogalHellfireMark` (`spell_generic.cpp:4479-4483`).
const SPELL_MARK_OF_KAZROGAL_DAMAGE_HELLFIRE: u32 = 189_515;

// C++ `spell_gen_face_rage` (`99947`) default Effect 2 trigger spell (`99948`).
const SPELL_FACE_RAGE: u32 = 99_947;
const SPELL_FACE_RAGE_TRIGGER: u32 = 99_948;

// C++ `spell_gen_boost_2_0_paladin_priest_watch_for_shield` (`spell_generic.cpp:4595-4596`).
const SPELL_POWER_WORD_SHIELD: u32 = 17;
const SPELL_DIVINE_SHIELD: u32 = 642;

// C++ `WorldStates` (`SharedDefines.h:8173-8174`) + base War Mode bonus (`World.cpp:2529`).
const WS_WAR_MODE_HORDE_BUFF_VALUE: u32 = 17_042;
const WS_WAR_MODE_ALLIANCE_BUFF_VALUE: u32 = 17_043;
const DEFAULT_WAR_MODE_BONUS_PCT: i32 = 10;

// C++ `enum DefenderOfAzerothData` + `BindLocation` (`spell_generic.cpp:4662-4685`).
const SPELL_DEATH_GATE_TELEPORT_STORMWIND: u32 = 316_999;
const SPELL_DEATH_GATE_TELEPORT_ORGRIMMAR: u32 = 317_000;
const STORMWIND_INN_MAP: i32 = 0;
const STORMWIND_INN_AREA: i32 = 5_148;
const STORMWIND_INN_X: f32 = -8_868.1;
const STORMWIND_INN_Y: f32 = 675.82;
const ORGRIMMAR_INN_MAP: i32 = 1;
const ORGRIMMAR_INN_AREA: i32 = 8_618;
const ORGRIMMAR_INN_X: f32 = 1_573.18;
const ORGRIMMAR_INN_Y: f32 = -4_441.62;
const DEFENDER_QUEST_MISSING_BIT: u32 = 1 << 1;

const NPC_NAZGRIM: u32 = 161_706;
const NPC_TROLLBANE: u32 = 161_707;
const NPC_WHITEMANE: u32 = 161_708;
const NPC_MOGRAINE: u32 = 161_709;
const EMOTE_ONESHOT_POINT: i32 = 25;
const SPEAK_WITH_MOGRAINE_SEARCH_RANGE: i32 = 10;

/// Register all 18 Generic Shard C2 `ScriptName` bindings into `reg`.
pub(super) fn register_c2(reg: &mut SpellScriptRegistryLikeCpp) {
    register_c2_world(reg);
    register_c2_encounters(reg);
}

fn register_c2_world(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_gen_pony_mount_check",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_pony_mount_check),
    );
    reg.register_aura_script(
        "spell_corrupting_plague_aura",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_corrupting_plague_aura),
    );
    reg.register_aura_script(
        "spell_stasis_field_aura",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_stasis_field_aura),
    );
    reg.register_aura_script(
        "spell_gen_vehicle_control_link",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_vehicle_control_link),
    );
    reg.register_spell_script(
        "spell_freezing_circle",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_freezing_circle),
    );
    reg.register_spell_script(
        "spell_gen_charmed_unit_spell_cooldown",
        SpellScriptHandlerLikeCpp::new(&[Sh::OnCast], handle_charmed_unit_spell_cooldown),
    );
    reg.register_spell_script(
        "spell_gen_cannon_blast",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_cannon_blast),
    );
    reg.register_spell_script(
        "spell_gen_submerged",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_submerged),
    );
    reg.register_spell_script(
        "spell_gen_decimatus_transformation_sickness",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_decimatus_transformation_sickness,
        ),
    );
}

fn register_c2_encounters(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_gen_anetheron_summon_towering_infernal",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_dummy_cast_effect_value),
    );
    reg.register_spell_and_aura_script(
        "spell_gen_mark_of_kazrogal_hellfire",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect],
            handle_mark_of_kazrogal_hellfire_spell,
        ),
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectPeriodic],
            handle_mark_of_kazrogal_hellfire_aura,
        ),
    );
    reg.register_spell_script(
        "spell_gen_azgalor_rain_of_fire_hellfire_citadel",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_dummy_cast_effect_value),
    );
    reg.register_aura_script(
        "spell_gen_face_rage",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectRemove], handle_face_rage),
    );
    reg.register_aura_script(
        "spell_gen_impatient_mind",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectRemove], handle_impatient_mind),
    );
    reg.register_aura_script(
        "spell_gen_boost_2_0_paladin_priest_watch_for_shield",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckEffectProc], handle_boost_watch_for_shield),
    );
    reg.register_aura_script(
        "spell_gen_war_mode_enlisted",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_war_mode_enlisted),
    );
    reg.register_spell_script(
        "spell_defender_of_azeroth_death_gate_selector",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_defender_of_azeroth_death_gate_selector,
        ),
    );
    reg.register_spell_script(
        "spell_defender_of_azeroth_speak_with_mograine",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_defender_of_azeroth_speak_with_mograine,
        ),
    );
}

/// `spell_gen_pony_mount_check` (`spell_generic.cpp:4174-4207`).
fn handle_pony_mount_check(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic
        || ctx.effect_index != 0
        || ctx.caster_guid.is_empty()
    {
        return;
    }
    let owner_player = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player)
        .or_else(|| ctx.owner.is_player.then_some(&ctx.owner));
    let Some(player) = owner_player else {
        return;
    };
    let has_pony_up = player.has_known_spell(ACHIEV_PONY_UP) || player.has_aura(ACHIEV_PONY_UP);
    if !has_pony_up {
        return;
    }
    let owner_is_mounted =
        ctx.amount > 0 || player.vehicle_guid.is_some() || player.has_aura(MOUNT_PONY);
    let caster_has_mount = ctx.owner.has_aura(MOUNT_PONY);
    ctx.with_runtime_state_mut(|st| {
        if owner_is_mounted {
            st.i32_slots[0] = i32::try_from(MOUNT_PONY).unwrap_or(i32::MAX);
            st.flag_bits |= 1;
        } else if (st.flag_bits & 1) != 0 || caster_has_mount {
            st.i32_slots[0] = 0;
            st.flag_bits &= !1;
        }
    });
}

/// `40349` — Corrupting Plague (`spell_corrupting_plague_aura`, `spell_generic.cpp:4209-4265`).
fn handle_corrupting_plague_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    let has_valid_target = ctx.target.as_ref().is_some_and(|t| {
        t.is_creature
            && matches!(
                t.entry,
                NPC_APEXIS_FLAYER | NPC_SHARD_HIDE_BOAR | NPC_AETHER_RAY
            )
            && !t.has_aura(SPELL_CORRUPTING_PLAGUE)
            && ctx.owner.distance_2d(t.x, t.y) < QUEST_SEARCH_RADIUS
    });
    if !has_valid_target {
        ctx.prevent_default_action();
    }
}

/// `40306` — Stasis Field (`spell_stasis_field_aura`, `spell_generic.cpp:4267-4321`).
fn handle_stasis_field_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    let has_valid_target = ctx.target.as_ref().is_some_and(|t| {
        t.is_creature
            && matches!(
                t.entry,
                NPC_APEXIS_FLAYER | NPC_SHARD_HIDE_BOAR | NPC_AETHER_RAY | NPC_DAGGERTAIL_LIZARD
            )
            && !t.has_aura(SPELL_STASIS_FIELD)
            && ctx.owner.distance_2d(t.x, t.y) < QUEST_SEARCH_RADIUS
    });
    if !has_valid_target {
        ctx.prevent_default_action();
    }
}

/// `spell_gen_vehicle_control_link` (`spell_generic.cpp:4323-4339`).
fn handle_vehicle_control_link(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 1 {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: ctx.owner.guid,
        spell_id: SPELL_SIEGE_TANK_CONTROL,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

const fn freezing_circle_spell_id(map_id: u16, is_dungeon: bool, is_heroic: bool) -> u32 {
    if is_dungeon || map_id == MAP_ID_PIT_OF_SARON {
        if is_heroic {
            SPELL_FREEZING_CIRCLE_PIT_OF_SARON_HEROIC
        } else {
            SPELL_FREEZING_CIRCLE_PIT_OF_SARON_NORMAL
        }
    } else if map_id == MAP_ID_BLOOD_IN_THE_SNOW_SCENARIO {
        SPELL_FREEZING_CIRCLE_SCENARIO
    } else {
        SPELL_FREEZING_CIRCLE
    }
}

/// `34779` — Freezing Circle (`spell_freezing_circle`, `spell_generic.cpp:4341-4384`).
fn handle_freezing_circle(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let is_dungeon = (ctx.state.flag_bits & FREEZING_CIRCLE_DUNGEON_BIT) != 0;
    let is_heroic = (ctx.state.flag_bits & FREEZING_CIRCLE_HEROIC_BIT) != 0;
    let damage_spell = freezing_circle_spell_id(ctx.caster.map_id, is_dungeon, is_heroic);
    ctx.state.i32_slots[0] = i32::try_from(damage_spell).unwrap_or(i32::MAX);
    if ctx.effect_value > 0 {
        ctx.hit_damage = ctx.effect_value;
    } else if ctx.state.i32_slots[1] > 0 {
        ctx.hit_damage = ctx.state.i32_slots[1];
    }
}

/// `spell_gen_charmed_unit_spell_cooldown` (`spell_generic.cpp:4387-4406`).
fn handle_charmed_unit_spell_cooldown(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::OnCast {
        return;
    }
    let owner = if ctx.caster.is_player && !ctx.caster.guid.is_empty() {
        Some(ctx.caster.guid)
    } else {
        ctx.original_caster_guid
            .filter(|g| g.is_player() && !g.is_empty())
    };
    let Some(owner_guid) = owner else {
        return;
    };
    ctx.state.guid_slot = Some(owner_guid);
    ctx.state.i32_slots[0] = i32::try_from(ctx.spell_id).unwrap_or(i32::MAX);
    ctx.state.flag_bits |= 1;
    if ctx.effect_value > 0 {
        ctx.push_action(ScriptActionLikeCpp::ModifyCooldown {
            target: owner_guid,
            spell_id: ctx.spell_id,
            delta_ms: ctx.effect_value,
        });
    }
}

/// `42578` — Cannon Blast (`spell_gen_cannon_blast`, `spell_generic.cpp:4408-4433`).
fn handle_cannon_blast(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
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
    let bp = ctx.effect_value;
    let orig = ctx.original_caster_guid;
    let cast_item = ctx.cast_item_guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: target_guid,
        target: target_guid,
        spell_id: SPELL_CANNON_BLAST_DAMAGE,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [Some(bp), None, None],
        original_caster: orig,
        triggering_aura_spell_id: None,
        cast_item_guid: cast_item,
    });
}

/// `37751` — Submerged (`spell_gen_submerged`, `spell_generic.cpp:4435-4448`).
fn handle_submerged(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(creature_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    ctx.state.guid_slot = Some(creature_guid);
    ctx.state.i32_slots[0] = UNIT_STAND_STATE_SUBMERGED;
    ctx.state.flag_bits |= 1;
}

/// `169869` — Transformation Sickness (`spell_gen_decimatus_transformation_sickness`,
/// `spell_generic.cpp:4450-4463`).
fn handle_decimatus_transformation_sickness(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let Some((target_guid, health, max_health)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty() && t.max_health > 0)
        .map(|t| (t.guid, t.health, t.max_health))
    else {
        return;
    };
    let desired_hp = (u128::from(max_health) * 25 / 100) as u64;
    let target_hp_i64 = i64::try_from(desired_hp).unwrap_or(i64::MAX);
    let cur_hp_i64 = i64::try_from(health).unwrap_or(i64::MAX);
    let delta = target_hp_i64.saturating_sub(cur_hp_i64);
    if delta != 0 {
        ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
            target: target_guid,
            delta,
        });
    }
}

/// Shared `EFFECT_0` dummy triggered cast of `uint32(GetEffectValue())` onto hit unit:
/// - `189491` `spell_gen_anetheron_summon_towering_infernal` (`spell_generic.cpp:4465-4477`)
/// - `spell_gen_azgalor_rain_of_fire_hellfire_citadel` (`spell_generic.cpp:4534-4545`)
fn handle_dummy_cast_effect_value(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Ok(trigger_spell) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if trigger_spell == 0 {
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
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, target_guid, trigger_spell);
}

/// `189512` — Mark of Kaz'rogal (`spell_gen_mark_of_kazrogal_hellfire`,
/// `spell_generic.cpp:4479-4507`).
fn handle_mark_of_kazrogal_hellfire_spell(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    ctx.target_list.retain(|g| g.is_unit());
    let non_mana_target = ctx
        .target
        .as_ref()
        .filter(|t| t.power_type != PowerType::Mana as u8)
        .map(|t| t.guid);
    if let Some(excluded) = non_mana_target {
        ctx.target_list.retain(|&g| g != excluded);
    }
}

/// `189512` — Mark of Kaz'rogal aura (`spell_gen_mark_of_kazrogal_hellfire_aura`,
/// `spell_generic.cpp:4509-4532`).
fn handle_mark_of_kazrogal_hellfire_aura(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    if ctx.owner.power_type != PowerType::Mana as u8 || ctx.owner.power > 0 {
        return;
    }
    let owner = ctx.owner.guid;
    let caster_filter = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
    ctx.duration_ms = 0;
    ctx.push_action(aura_cast_simple(
        owner,
        owner,
        SPELL_MARK_OF_KAZROGAL_DAMAGE_HELLFIRE,
        Some(ctx.spell_id),
    ));
    ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
        target: owner,
        spell_id: ctx.spell_id,
        caster_filter,
        duration_ms: 0,
        refresh_max: false,
    });
}

/// `99947` — Face Rage (`spell_gen_face_rage`, `spell_generic.cpp:4553-4571`).
fn handle_face_rage(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove || ctx.effect_index != 0 {
        return;
    }
    let trigger_spell = ctx
        .args
        .spell_id()
        .or_else(|| (ctx.proc_spell_id > 0).then_some(ctx.proc_spell_id))
        .or_else(|| u32::try_from(ctx.amount).ok().filter(|&id| id > 0))
        .or_else(|| (ctx.spell_id == SPELL_FACE_RAGE).then_some(SPELL_FACE_RAGE_TRIGGER));
    let Some(remove_spell) = trigger_spell else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: ctx.owner.guid,
        spell_id: remove_spell,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `187213` — Impatient Mind (`spell_gen_impatient_mind`, `spell_generic.cpp:4573-4590`).
fn handle_impatient_mind(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove || ctx.effect_index != 0 {
        return;
    }
    let trigger_spell = ctx
        .args
        .spell_id()
        .or_else(|| (ctx.proc_spell_id > 0).then_some(ctx.proc_spell_id))
        .or_else(|| u32::try_from(ctx.amount).ok().filter(|&id| id > 0));
    let Some(remove_spell) = trigger_spell else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: ctx.owner.guid,
        spell_id: remove_spell,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `209352` — Boost 2.0 Watch for Shield
/// (`spell_gen_boost_2_0_paladin_priest_watch_for_shield`, `spell_generic.cpp:4592-4613`).
fn handle_boost_watch_for_shield(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.allow_proc = matches!(
        ctx.proc_spell_id,
        SPELL_POWER_WORD_SHIELD | SPELL_DIVINE_SHIELD
    );
}

/// `269083` / `282559` — War Mode Enlisted (`spell_gen_war_mode_enlisted`,
/// `spell_generic.cpp:4615-4660`).
fn handle_war_mode_enlisted(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || !ctx.owner.is_player {
        return;
    }
    let world_state_id = if ctx.owner.team_is_horde {
        WS_WAR_MODE_HORDE_BUFF_VALUE
    } else {
        WS_WAR_MODE_ALLIANCE_BUFF_VALUE
    };
    let configured =
        ctx.args
            .as_i32_pair()
            .map(|(alliance_val, horde_val)| {
                if ctx.owner.team_is_horde {
                    horde_val
                } else {
                    alliance_val
                }
            })
            .or_else(|| {
                get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
                    .and_then(|st| {
                        let val = if ctx.owner.team_is_horde {
                            st.i32_slots[1]
                        } else {
                            st.i32_slots[0]
                        };
                        (val > 0).then_some(val)
                    })
            });
    if let Some(val) = configured {
        ctx.amount = val;
    } else if ctx.amount == 0 {
        ctx.amount = DEFAULT_WAR_MODE_BONUS_PCT;
    }
    let ws_i32 = i32::try_from(world_state_id).unwrap_or(i32::MAX);
    ctx.with_runtime_state_mut(|st| {
        st.i32_slots[2] = ws_i32;
    });
}

/// `spell_defender_of_azeroth_death_gate_selector` (`spell_generic.cpp:4662-4719`).
fn handle_defender_of_azeroth_death_gate_selector(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if (ctx.state.flag_bits & DEFENDER_QUEST_MISSING_BIT) != 0 {
        return;
    }
    let Some((player_guid, is_player, team_is_horde)) = ctx
        .target
        .as_ref()
        .map(|t| (t.guid, t.is_player, t.team_is_horde))
    else {
        return;
    };
    if !is_player || player_guid.is_empty() {
        return;
    }
    let (map_id, area_id, x, y, teleport_spell) = if team_is_horde {
        (
            ORGRIMMAR_INN_MAP,
            ORGRIMMAR_INN_AREA,
            ORGRIMMAR_INN_X,
            ORGRIMMAR_INN_Y,
            SPELL_DEATH_GATE_TELEPORT_ORGRIMMAR,
        )
    } else {
        (
            STORMWIND_INN_MAP,
            STORMWIND_INN_AREA,
            STORMWIND_INN_X,
            STORMWIND_INN_Y,
            SPELL_DEATH_GATE_TELEPORT_STORMWIND,
        )
    };
    ctx.state.guid_slot = Some(player_guid);
    ctx.state.i32_slots[0] = area_id;
    ctx.state.i32_slots[1] = map_id;
    ctx.state.f32_slots[0] = x;
    ctx.state.f32_slots[1] = y;
    ctx.state.flag_bits |= 1;
    let orig = ctx.original_caster_guid;
    let cast_item = ctx.cast_item_guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: player_guid,
        target: player_guid,
        spell_id: teleport_spell,
        dest: None,
        triggered_flags: 0,
        bp: [None; 3],
        original_caster: orig,
        triggering_aura_spell_id: None,
        cast_item_guid: cast_item,
    });
}

/// `spell_defender_of_azeroth_speak_with_mograine` (`spell_generic.cpp:4721-4746`).
fn handle_defender_of_azeroth_speak_with_mograine(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some(target_entry) = ctx.target.as_ref().map(|t| t.entry) else {
        return;
    };
    ctx.state.guid_slot = Some(ctx.caster.guid);
    ctx.state.i32_slots[0] = EMOTE_ONESHOT_POINT;
    ctx.state.i32_slots[1] = SPEAK_WITH_MOGRAINE_SEARCH_RANGE;
    ctx.state.flag_bits |= 1;
    if matches!(
        target_entry,
        NPC_NAZGRIM | NPC_TROLLBANE | NPC_WHITEMANE | NPC_MOGRAINE
    ) {
        ctx.state.flag_bits |= 1 << 1;
    }
}
