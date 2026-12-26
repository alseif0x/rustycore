// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Zone `SpellScript` + `AuraScript` implementations (Shard B3: all `14`
//! registrations from `Northrend/zone_dragonblight.cpp`).

use rand::Rng;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptDispatchFnLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::zones_b1::{
    AURA_REMOVE_BY_DEFAULT, ZONE_STATE_CREATURE_TALK_BIT, pick_random_i32, record_unit_say,
    resolve_summoner_guid, spell_cast_unit, spell_remove_default, unit_aura_count,
};

// `SpellCastScriptStateLikeCpp::flag_bits` markers specific to Dragonblight scripts.
const TARGET_FEMALE_FLAG: u32 = 1 << 0;
const ZONE_STATE_DESPAWN_BIT: u32 = 1 << 4;
const ZONE_STATE_REMOVE_SPELLCLICK_BIT: u32 = 1 << 5;
const ZONE_STATE_HOSTILE_ATTACK_BIT: u32 = 1 << 6;

// Quest 12096 / 12092: Strengthen the Ancients (`zone_dragonblight.cpp:366-431`).
const SAY_WALKER_FRIENDLY: i32 = 0;
const SAY_WALKER_ENEMY: i32 = 1;
const SAY_LOTHALOR: i32 = 0;
const SPELL_CREATE_ITEM_BARK: u32 = 47_550;
const SPELL_CONFUSED: u32 = 47_044;
const NPC_LOTHALOR: u32 = 26_321;
const FACTION_MONSTER: i32 = 14;
const WALKER_DESPAWN_MS: i32 = 1_000;
const LOTHALOR_DESPAWN_MS: i32 = 4_000;

// Quest 12053: The Might of the Horde (`zone_dragonblight.cpp:548-583`).
const WARSONG_STANDARD_TAUNTS: [i32; 7] = [25_888, 25_889, 25_890, 25_891, 25_892, 25_893, 25_894];

// Quest 12470 / 13343: Mystery of the Infinite (`zone_dragonblight.cpp:589-632`).
const SPELL_MIRROR_IMAGE_AURA: u32 = 49_889;

// Quest 12457: The Chain Gun And You (`zone_dragonblight.cpp:638-664`).
const CALL_OUT_SOLDIER_TEXTS: [i32; 2] = [27_083, 27_084];

// Quest 12252: Torture the Torturer (`zone_dragonblight.cpp:670-733`).
const SPELL_TORTURER_KILL_CREDIT: u32 = 48_607;
const SPELL_BRANDING_IRON_IMPACT: u32 = 48_614;

// Quest 12260: The Perfect Dissemblance (`zone_dragonblight.cpp:739-761`).
const SPELL_BANSHEES_MAGIC_MIRROR: u32 = 48_648;

// Quest 12274: A Fall From Grace (`zone_dragonblight.cpp:767-811`).
const SPELL_PRIEST_IMAGE_FEMALE: u32 = 48_761;
const SPELL_PRIEST_IMAGE_MALE: u32 = 48_763;

// Quest 12232: Bombard the Ballistae (`zone_dragonblight.cpp:817-858`).
const BALLISTA_FX_SPELLS: [u32; 8] = [
    48_351, // SPELL_BALLISTA_BOW
    48_352, // SPELL_BALLISTA_FRAME
    48_353, // SPELL_BALLISTA_MISSILE
    48_354, // SPELL_BALLISTA_WHEEL (x4)
    48_354, 48_354, 48_354, 52_687, // SPELL_BALLISTA_KNOCKBACK
];

// Quest 12060 / 12061: Projections and Plans (`zone_dragonblight.cpp:864-901`).
const SPELL_TELE_MOONREST_GARDENS: u32 = 47_324;
const SPELL_TELE_SURGE_NEEDLE: u32 = 47_325;
const AREA_SURGE_NEEDLE: u32 = 4_156;
const AREA_MOONREST_GARDENS: u32 = 4_157;

// `47447` Corrosive Spit canonical `EFFECT_0.CalcValue()` (`Undigestible`).
const SPELL_UNDIGESTIBLE: u32 = 47_430;

const SPELL_SCRIPTS_B3: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    (
        "spell_q12096_q12092_dummy",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_q12096_q12092_dummy,
    ),
    (
        "spell_q12096_q12092_bark",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_q12096_q12092_bark,
    ),
    (
        "spell_dragonblight_warsong_battle_standard",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_dragonblight_warsong_battle_standard,
    ),
    (
        "spell_dragonblight_moti_mirror_image_script_effect",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_dragonblight_moti_mirror_image_script_effect,
    ),
    (
        "spell_dragonblight_moti_hourglass_cast_see_invis_on_master",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_dragonblight_moti_hourglass_see_invis,
    ),
    (
        "spell_dragonblight_call_out_injured_soldier",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_dragonblight_call_out_injured_soldier,
    ),
    (
        "spell_dragonblight_high_executor_branding_iron",
        &[SpellHookKindLikeCpp::AfterHit],
        handle_dragonblight_high_executor_branding_iron,
    ),
    (
        "spell_dragonblight_cancel_banshees_magic_mirror",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_dragonblight_cancel_banshees_magic_mirror,
    ),
    (
        "spell_dragonblight_scarlet_raven_priest_image_master",
        &[SpellHookKindLikeCpp::AfterHit],
        handle_dragonblight_scarlet_raven_priest_image_master,
    ),
    (
        "spell_dragonblight_cancel_scarlet_raven_priest_image",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_dragonblight_cancel_scarlet_raven_priest_image,
    ),
    (
        "spell_dragonblight_bombard_the_ballistae_fx_master",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_dragonblight_bombard_the_ballistae_fx_master,
    ),
    (
        "spell_dragonblight_surge_needle_teleporter",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_dragonblight_surge_needle_teleporter,
    ),
    (
        "spell_dragonblight_fill_blood_unholy_frost_gem",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_dragonblight_fill_blood_unholy_frost_gem,
    ),
];

/// Register all `14` Dragonblight `ScriptName` bindings into `reg`.
pub(super) fn register_b3(reg: &mut SpellScriptRegistryLikeCpp) {
    for &(name, hooks, f) in SPELL_SCRIPTS_B3 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }
    reg.register_aura_script(
        "spell_dragonblight_corrosive_spit",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::AfterEffectApply,
                AuraHookKindLikeCpp::OnEffectPeriodic,
            ],
            handle_dragonblight_corrosive_spit,
        ),
    );
}

/// `47575` — `spell_q12096_q12092_dummy` (`zone_dragonblight.cpp:379-411`).
fn handle_q12096_q12092_dummy(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some(tree_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    let player_guid = ctx.caster.guid;
    ctx.state.guid_slot = Some(tree_guid);
    ctx.state.flag_bits |= ZONE_STATE_REMOVE_SPELLCLICK_BIT | ZONE_STATE_CREATURE_TALK_BIT;

    if rand::thread_rng().gen_range(0_u8..2_u8) == 1 {
        spell_cast_unit(ctx, tree_guid, player_guid, SPELL_CREATE_ITEM_BARK, 0);
        ctx.state.i32_slots[0] = SAY_WALKER_FRIENDLY;
        ctx.state.i32_slots[1] = WALKER_DESPAWN_MS;
        ctx.state.flag_bits |= ZONE_STATE_DESPAWN_BIT;
    } else {
        ctx.state.i32_slots[0] = SAY_WALKER_ENEMY;
        ctx.state.i32_slots[2] = FACTION_MONSTER;
        ctx.state.flag_bits |= ZONE_STATE_HOSTILE_ATTACK_BIT;
        ctx.push_action(ScriptActionLikeCpp::AddThreat {
            creature: tree_guid,
            target: player_guid,
            amount: 1.0_f32,
        });
    }
}

/// `47530` — `spell_q12096_q12092_bark` (`zone_dragonblight.cpp:414-431`).
fn handle_q12096_q12092_bark(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(lothalor_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && t.entry == NPC_LOTHALOR && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    ctx.state.guid_slot = Some(lothalor_guid);
    ctx.state.i32_slots[0] = SAY_LOTHALOR;
    ctx.state.i32_slots[1] = LOTHALOR_DESPAWN_MS;
    ctx.state.flag_bits |= ZONE_STATE_CREATURE_TALK_BIT | ZONE_STATE_DESPAWN_BIT;
    spell_remove_default(ctx, lothalor_guid, SPELL_CONFUSED);
}

/// `47304` — `spell_dragonblight_warsong_battle_standard`
/// (`zone_dragonblight.cpp:560-583`).
fn handle_dragonblight_warsong_battle_standard(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 1
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let speaker = ctx.caster.guid;
    let text_id = pick_random_i32(&WARSONG_STANDARD_TAUNTS);
    record_unit_say(ctx, speaker, text_id);
}

/// `49686` — `spell_dragonblight_moti_mirror_image_script_effect`
/// (`zone_dragonblight.cpp:595-611`).
fn handle_dragonblight_moti_mirror_image_script_effect(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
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
    spell_cast_unit(ctx, target_guid, target_guid, SPELL_MIRROR_IMAGE_AURA, 0);
}

/// `50020` — `spell_dragonblight_moti_hourglass_cast_see_invis_on_master`
/// (`zone_dragonblight.cpp:614-632`).
fn handle_dragonblight_moti_hourglass_see_invis(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || !ctx.caster.is_creature
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
        return;
    }
    let Some(summoner_guid) = resolve_summoner_guid(ctx) else {
        return;
    };
    spell_cast_unit(ctx, summoner_guid, summoner_guid, spell_id, 0);
}

/// `49550` — `spell_dragonblight_call_out_injured_soldier`
/// (`zone_dragonblight.cpp:646-664`).
fn handle_dragonblight_call_out_injured_soldier(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some(passenger_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
        .or_else(|| ctx.state.guid_slot.filter(|g| !g.is_empty()))
    else {
        return;
    };
    let text_id = pick_random_i32(&CALL_OUT_SOLDIER_TEXTS);
    record_unit_say(ctx, passenger_guid, text_id);
}

/// `48603` — `spell_dragonblight_high_executor_branding_iron`
/// (`zone_dragonblight.cpp:684-733`).
fn handle_dragonblight_high_executor_branding_iron(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterHit || !ctx.caster.is_player || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    spell_cast_unit(ctx, target_guid, target_guid, SPELL_BRANDING_IRON_IMPACT, 0);

    let stacks = unit_aura_count(&ctx.caster, ctx.spell_id);
    if (1..=6).contains(&stacks) {
        ctx.state.i32_slots[0] = i32::from(stacks);
        ctx.state.guid_slot = Some(target_guid);
        ctx.state.flag_bits |= ZONE_STATE_CREATURE_TALK_BIT;
        if stacks == 5 {
            spell_cast_unit(ctx, target_guid, caster_guid, SPELL_TORTURER_KILL_CREDIT, 0);
        }
    }
}

/// `48692` — `spell_dragonblight_cancel_banshees_magic_mirror`
/// (`zone_dragonblight.cpp:745-761`).
fn handle_dragonblight_cancel_banshees_magic_mirror(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    spell_remove_default(ctx, caster_guid, SPELL_BANSHEES_MAGIC_MIRROR);
}

/// `48762` — `spell_dragonblight_scarlet_raven_priest_image_master`
/// (`zone_dragonblight.cpp:774-791`).
fn handle_dragonblight_scarlet_raven_priest_image_master(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    let spell_id = if (ctx.state.flag_bits & TARGET_FEMALE_FLAG) != 0 {
        SPELL_PRIEST_IMAGE_FEMALE
    } else {
        SPELL_PRIEST_IMAGE_MALE
    };
    spell_cast_unit(ctx, target_guid, target_guid, spell_id, 0);
}

/// `48769` — `spell_dragonblight_cancel_scarlet_raven_priest_image`
/// (`zone_dragonblight.cpp:794-811`).
fn handle_dragonblight_cancel_scarlet_raven_priest_image(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    spell_remove_default(ctx, caster_guid, SPELL_PRIEST_IMAGE_FEMALE);
    spell_remove_default(ctx, caster_guid, SPELL_PRIEST_IMAGE_MALE);
}

/// `48347` — `spell_dragonblight_bombard_the_ballistae_fx_master`
/// (`zone_dragonblight.cpp:827-858`).
fn handle_dragonblight_bombard_the_ballistae_fx_master(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    for spell_id in BALLISTA_FX_SPELLS {
        spell_cast_unit(ctx, caster_guid, caster_guid, spell_id, 0);
    }
}

/// `47097` — `spell_dragonblight_surge_needle_teleporter`
/// (`zone_dragonblight.cpp:874-901`).
fn handle_dragonblight_surge_needle_teleporter(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let tele_spell = match ctx.caster.area_id {
        AREA_SURGE_NEEDLE => SPELL_TELE_MOONREST_GARDENS,
        AREA_MOONREST_GARDENS => SPELL_TELE_SURGE_NEEDLE,
        _ => return,
    };
    let caster_guid = ctx.caster.guid;
    spell_cast_unit(ctx, caster_guid, caster_guid, tele_spell, 0);
}

/// `47703` / `47724` / `50252` — `spell_dragonblight_fill_blood_unholy_frost_gem`
/// (`zone_dragonblight.cpp:910-926`).
fn handle_dragonblight_fill_blood_unholy_frost_gem(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    spell_cast_unit(ctx, caster_guid, caster_guid, spell_id, 0);
}

/// `47447` — `spell_dragonblight_corrosive_spit`
/// (`zone_dragonblight.cpp:929-956`).
fn handle_dragonblight_corrosive_spit(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let protect_aura_id = get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid)
        .and_then(|st| u32::try_from(st.i32_slots[0]).ok())
        .filter(|&id| id != 0)
        .unwrap_or(SPELL_UNDIGESTIBLE);

    if !ctx.owner.has_aura(protect_aura_id) {
        return;
    }
    if hook == AuraHookKindLikeCpp::OnEffectPeriodic {
        ctx.prevent_default_action();
    }
    if matches!(
        hook,
        AuraHookKindLikeCpp::AfterEffectApply | AuraHookKindLikeCpp::OnEffectPeriodic
    ) {
        let caster_filter = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: owner_guid,
            spell_id: ctx.spell_id,
            caster_filter,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}
