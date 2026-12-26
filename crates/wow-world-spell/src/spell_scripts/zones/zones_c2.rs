// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone `SpellScript` + `AuraScript` implementations (Shard C2 of
//! C1..C3): all `11` registrations from `Northrend/zone_howling_fjord.cpp` and
//! all `7` registrations from `Northrend/zone_icecrown.cpp` (`18` total).

use wow_constants::{ChatMsg, SpellCastResult, UnitStandStateType};
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::zones_c1::{
    AURA_REMOVE_BY_DEFAULT, aura_cast_action, pick_random_u32, roll_chance_i32, spell_cast_unit,
};

// `zone_howling_fjord.cpp:209-215` — `enum SomeAssemblyRequired`.
const SPELL_MINDLESS_ABOMINATION_CONTROL: u32 = 42_168;
const SPELL_RANDOM_CIRCUMFERENCE_POINT_POISON: u32 = 42_266;
const SPELL_RANDOM_CIRCUMFERENCE_POINT_BONE: u32 = 42_267;
const SPELL_RANDOM_CIRCUMFERENCE_POINT_BONE_2: u32 = 42_274;

// `zone_howling_fjord.cpp:273-302` — `enum RivenwoodCaptives`.
const COCOON_SUMMON_SPELLS: [u32; 11] = [
    43_275, // SPELL_SUMMON_BABY_RIVEN_WIDOWS
    43_276, // SPELL_SUMMON_DARKCLAW_BAT
    43_277, // SPELL_SUMMON_FANGGORE_WORG
    43_278, // SPELL_SUMMON_GJALERBRON_RUNECASTER
    43_279, // SPELL_SUMMON_GJALERBRON_SLEEPWATCHER
    43_280, // SPELL_SUMMON_GJALERBRON_WARRIOR
    43_281, // SPELL_SUMMON_PUTRID_HORROR
    43_282, // SPELL_SUMMON_WINTERSKORN_BERSERKER
    43_283, // SPELL_SUMMON_WINTERSKORN_WOODSMAN
    43_284, // SPELL_SUMMON_WINTERSKORN_TRIBESMAN
    43_285, // SPELL_SUMMON_WINTERSKORN_ORACLE
];
const SPELL_SUMMON_FREED_MIST_WHISPER_SCOUT: u32 = 43_289;

// `zone_howling_fjord.cpp:352-361` — `enum TheCleansing`.
const SPELL_CLEANSING_SOUL: u32 = 43_351;
const SPELL_SUMMON_INNER_TURMOIL: u32 = 50_167;
const SPELL_RECENT_MEDITATION: u32 = 61_720;
const SPELL_MIRROR_IMAGE_AURA: u32 = 50_218;
const QUEST_THE_CLEANSING_H: i32 = 11_317;
const QUEST_THE_CLEANSING_A: i32 = 11_322;
const CLEANSING_QUEST_INCOMPLETE_BIT: u32 = 1 << 0;
const CLEANSING_STAND_STATE_BIT: u32 = 1 << 0;

// `zone_howling_fjord.cpp:472-476` — `enum TheWayToHisHeart`.
const SPELL_CREATE_TASTY_REEF_FISH: u32 = 12_602;
const SPELL_FISHED_UP_REEF_SHARK: u32 = 20_713;

// `zone_icecrown.cpp:760` — `spell_icecrown_summon_tualiq_proxy`.
const TUALIQ_PROXY_Z_OFFSET: f32 = 30.0_f32;

// `zone_icecrown.cpp:774-778` — `enum BreakfastOfChampions`.
const SPELL_SUMMON_DEEP_JORMUNGAR: u32 = 66_510;
const SPELL_STORMFORGED_MOLE_MACHINE: u32 = 66_492;

// `zone_icecrown.cpp:803-817` — `enum ChumTheWaterSummons`.
const CHUM_THE_WATER_SUMMON_SPELLS: [u32; 4] = [
    66_737, // SPELL_SUMMON_ANGRY_KVALDIR
    66_738, // SPELL_SUMMON_NORTH_SEA_MAKO
    66_739, // SPELL_SUMMON_NORTH_SEA_THRESHER
    66_740, // SPELL_SUMMON_NORTH_SEA_BLUE_SHARK
];

// `zone_icecrown.cpp:843-849` — `enum ThroughTheEye`.
const SPELL_SUMMON_IMAGE_OF_VARDMADRA: u32 = 57_891;
const SPELL_SUMMON_IMAGE_OF_SHADOW_CULTIST: u32 = 57_885;
const SPELL_USING_THE_EYE_OF_THE_LK: u32 = 57_889;
const TEXT_USING_THE_EYE_OF_THE_LK: i32 = 31_493;
const EYE_LK_WHISPER_BIT: u32 = 1 << 0;

/// Register all `18` Shard-C2 Northrend Zone `ScriptName` bindings into `reg`.
pub(super) fn register_c2(reg: &mut SpellScriptRegistryLikeCpp) {
    register_howling_fjord_scripts(reg);
    register_icecrown_scripts(reg);
}

fn register_howling_fjord_scripts(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_fjord_mindless_abomination_ping_master",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_fjord_mindless_abomination_ping_master,
        ),
    );
    reg.register_spell_script(
        "spell_fjord_mindless_abomination_explosion_fx_master",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHit],
            handle_fjord_mindless_abomination_explosion_fx_master,
        ),
    );
    reg.register_spell_script(
        "spell_fjord_rivenwood_captives_not_on_quest",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_fjord_rivenwood_captives_not_on_quest,
        ),
    );
    reg.register_spell_script(
        "spell_fjord_rivenwood_captives_on_quest",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_fjord_rivenwood_captives_on_quest,
        ),
    );
    reg.register_spell_script(
        "spell_fjord_the_cleansing_shrine_cast",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::CheckCast, Sh::EffectHitTarget],
            handle_fjord_the_cleansing_shrine_cast,
        ),
    );
    reg.register_aura_script(
        "spell_fjord_the_cleansing_cleansing_soul",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_fjord_the_cleansing_cleansing_soul,
        ),
    );
    reg.register_spell_script(
        "spell_fjord_the_cleansing_mirror_image_script_effect",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_fjord_the_cleansing_mirror_image_script_effect,
        ),
    );
    reg.register_spell_script(
        "spell_fjord_the_cleansing_on_death_cast_on_master",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHit],
            handle_fjord_the_cleansing_on_death_cast_on_master,
        ),
    );
    reg.register_spell_script(
        "spell_fjord_the_way_to_his_heart_anuniaq_net",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHit],
            handle_fjord_the_way_to_his_heart_anuniaq_net,
        ),
    );
    reg.register_spell_script(
        "spell_fjord_the_way_to_his_heart_reverse_cast",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_fjord_the_way_to_his_heart_reverse_cast,
        ),
    );
    reg.register_spell_script(
        "spell_fjord_the_way_to_his_heart_quest_complete",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHit],
            handle_fjord_the_way_to_his_heart_quest_complete,
        ),
    );
}

fn register_icecrown_scripts(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_icecrown_the_ocular_on_death",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_icecrown_the_ocular_on_death),
    );
    reg.register_spell_script(
        "spell_icecrown_summon_tualiq_proxy",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::DestinationTargetSelect],
            handle_icecrown_summon_tualiq_proxy,
        ),
    );
    reg.register_spell_script(
        "spell_icecrown_pound_drum",
        SpellScriptHandlerLikeCpp::new(&[Sh::OnCast], handle_icecrown_pound_drum),
    );
    reg.register_spell_script(
        "spell_icecrown_chum_the_water",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_icecrown_chum_the_water),
    );
    reg.register_aura_script(
        "spell_icecrown_through_the_eye_the_eye_of_the_lk",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_icecrown_through_the_eye_lk,
        ),
    );
    reg.register_spell_script(
        "spell_icecrown_through_the_eye_kill_credit_to_master",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_icecrown_through_the_eye_kill_credit_to_master,
        ),
    );
    reg.register_spell_script(
        "spell_icecrown_summon_freed_crusader",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_icecrown_summon_freed_crusader,
        ),
    );
}

// ============================================================================
// `zone_howling_fjord.cpp` (11)
// ============================================================================

/// `43393` - Ping Master (`zone_howling_fjord.cpp:218-234`).
fn handle_fjord_mindless_abomination_ping_master(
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
    spell_cast_unit(
        ctx,
        target_guid,
        target_guid,
        SPELL_MINDLESS_ABOMINATION_CONTROL,
        0,
    );
}

/// `42268` - Quest - Mindless Abomination Explosion FX Master
/// (`zone_howling_fjord.cpp:237-267`).
fn handle_fjord_mindless_abomination_explosion_fx_master(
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
    for (count, spell_id) in [
        (11_u8, SPELL_RANDOM_CIRCUMFERENCE_POINT_POISON),
        (6_u8, SPELL_RANDOM_CIRCUMFERENCE_POINT_BONE),
        (4_u8, SPELL_RANDOM_CIRCUMFERENCE_POINT_BONE_2),
    ] {
        for _ in 0..count {
            spell_cast_unit(ctx, caster_guid, caster_guid, spell_id, 0);
        }
    }
}

/// `43288` - Rivenwood Captives: Player Not On Quest
/// (`zone_howling_fjord.cpp:305-321`).
fn handle_fjord_rivenwood_captives_not_on_quest(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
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
    let caster_guid = ctx.caster.guid;
    let spell_id = pick_random_u32(&COCOON_SUMMON_SPELLS);
    ctx.cast_triggered(target_guid, caster_guid, spell_id);
}

/// `43287` - Rivenwood Captives: Player On Quest
/// (`zone_howling_fjord.cpp:324-346`).
fn handle_fjord_rivenwood_captives_on_quest(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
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
    let caster_guid = ctx.caster.guid;
    let spell_id = if roll_chance_i32(80) {
        pick_random_u32(&COCOON_SUMMON_SPELLS)
    } else {
        SPELL_SUMMON_FREED_MIST_WHISPER_SCOUT
    };
    ctx.cast_triggered(target_guid, caster_guid, spell_id);
}

/// `43365` - The Cleansing: Shrine Cast (`zone_howling_fjord.cpp:364-398`).
fn handle_fjord_the_cleansing_shrine_cast(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let Some(has_meditation) = ctx
                .target
                .as_ref()
                .filter(|t| t.is_player && !t.guid.is_empty())
                .map(|t| t.has_aura(SPELL_RECENT_MEDITATION))
            else {
                return;
            };
            let on_cleansing_quest = (ctx.state.flag_bits & CLEANSING_QUEST_INCOMPLETE_BIT) != 0
                || matches!(
                    ctx.state.i32_slots[0],
                    QUEST_THE_CLEANSING_H | QUEST_THE_CLEANSING_A
                );
            if has_meditation || !on_cleansing_quest {
                ctx.reject_cast(SpellCastResult::Fizzle as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 0 => {
            let Some(target_guid) = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty())
            else {
                return;
            };
            ctx.cast_triggered(target_guid, target_guid, SPELL_CLEANSING_SOUL);
        }
        _ => {}
    }
}

/// `43351` - Cleansing Soul (`zone_howling_fjord.cpp:401-426`).
fn handle_fjord_the_cleansing_cleansing_soul(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            let sit = i32::from(UnitStandStateType::Sit as u8);
            ctx.amount = sit;
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = sit;
                st.flag_bits |= CLEANSING_STAND_STATE_BIT;
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let stand = i32::from(UnitStandStateType::Stand as u8);
            ctx.amount = stand;
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = stand;
                st.flag_bits |= CLEANSING_STAND_STATE_BIT;
            });
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_SUMMON_INNER_TURMOIL,
                TRIGGERED_FULL_MASK_LIKE_CPP,
            ));
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_RECENT_MEDITATION,
                TRIGGERED_FULL_MASK_LIKE_CPP,
            ));
        }
        _ => {}
    }
}

/// `50217` - The Cleansing: Script Effect Player Cast Mirror Image
/// (`zone_howling_fjord.cpp:429-445`).
fn handle_fjord_the_cleansing_mirror_image_script_effect(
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

/// `50238` - The Cleansing: Your Inner Turmoil's On Death Cast on Master
/// (`zone_howling_fjord.cpp:448-466`).
fn handle_fjord_the_cleansing_on_death_cast_on_master(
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
    let Some(summoner_guid) = ctx
        .original_caster_guid
        .or(ctx.state.guid_slot)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
        return;
    }
    spell_cast_unit(ctx, summoner_guid, summoner_guid, spell_id, 0);
}

/// `21014` - Anuniaq's Net (`zone_howling_fjord.cpp:479-496`).
fn handle_fjord_the_way_to_his_heart_anuniaq_net(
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
    let spell_id = if roll_chance_i32(75) {
        SPELL_CREATE_TASTY_REEF_FISH
    } else {
        SPELL_FISHED_UP_REEF_SHARK
    };
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

/// `44455` - The Way to His Heart...: Character Script Effect Reverse Cast
/// (`zone_howling_fjord.cpp:499-515`).
fn handle_fjord_the_way_to_his_heart_reverse_cast(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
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
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(target_guid, caster_guid, spell_id);
}

/// `44462` - The Way to His Heart...: Cast Quest Complete on Master
/// (`zone_howling_fjord.cpp:518-536`).
fn handle_fjord_the_way_to_his_heart_quest_complete(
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
    let Some(summoner_guid) = ctx
        .original_caster_guid
        .or(ctx.state.guid_slot)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
        return;
    }
    ctx.cast_triggered(summoner_guid, summoner_guid, spell_id);
}

// ============================================================================
// `zone_icecrown.cpp` (7)
// ============================================================================

/// `55288` - It's All Fun and Games: The Ocular On Death
/// (`zone_icecrown.cpp:732-749`).
fn handle_icecrown_the_ocular_on_death(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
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
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
        return;
    }
    spell_cast_unit(ctx, target_guid, target_guid, spell_id, 0);
}

/// `66411` - Summon Tualiq Proxy (`zone_icecrown.cpp:756-768`).
fn handle_icecrown_summon_tualiq_proxy(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::DestinationTargetSelect || ctx.effect_index != 0 {
        return;
    }
    let (x, y, z) =
        ctx.hit_dest
            .or(ctx.expl_dest)
            .unwrap_or((ctx.caster.x, ctx.caster.y, ctx.caster.z));
    ctx.hit_dest = Some((x, y, z + TUALIQ_PROXY_Z_OFFSET));
}

/// `66512` - Pound Drum (`zone_icecrown.cpp:781-797`).
fn handle_icecrown_pound_drum(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnCast || ctx.caster.guid.is_empty() {
        return;
    }
    let caster_guid = ctx.caster.guid;
    let spell_id = if roll_chance_i32(50) {
        SPELL_SUMMON_DEEP_JORMUNGAR
    } else {
        SPELL_STORMFORGED_MOLE_MACHINE
    };
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

/// `66741` - Chum the Water (`zone_icecrown.cpp:820-837`).
fn handle_icecrown_chum_the_water(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    let spell_id = pick_random_u32(&CHUM_THE_WATER_SUMMON_SPELLS);
    spell_cast_unit(ctx, caster_guid, caster_guid, spell_id, 0);
}

/// `25732` - Through the Eye: Eye of the Lich King
/// (`zone_icecrown.cpp:852-878`).
fn handle_icecrown_through_the_eye_lk(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            if ctx.owner.is_player {
                ctx.with_runtime_state_mut(|st| {
                    st.i32_slots[0] = TEXT_USING_THE_EYE_OF_THE_LK;
                    st.i32_slots[1] = i32::from(ChatMsg::RaidBossWhisper as i8);
                    st.guid_slots[0] = Some(owner_guid);
                    st.flag_bits |= EYE_LK_WHISPER_BIT;
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let _ = cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid);
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_SUMMON_IMAGE_OF_VARDMADRA,
                TRIGGERED_FULL_MASK_LIKE_CPP,
            ));
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_SUMMON_IMAGE_OF_SHADOW_CULTIST,
                TRIGGERED_FULL_MASK_LIKE_CPP,
            ));
        }
        _ => {}
    }
}

/// `57884` - Through the Eye: Kill Credit to Master
/// (`zone_icecrown.cpp:881-897`).
fn handle_icecrown_through_the_eye_kill_credit_to_master(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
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
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: target_guid,
        spell_id: SPELL_USING_THE_EYE_OF_THE_LK,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `56515` - Summon Freed Crusader (`zone_icecrown.cpp:904-920`).
fn handle_icecrown_summon_freed_crusader(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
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
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(target_guid, caster_guid, spell_id);
}
