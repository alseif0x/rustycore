// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone `SpellScript` + `AuraScript` implementations (Shard C3 of
//! C1..C3): all `10` registrations from `Northrend/zone_sholazar_basin.cpp`.

use rand::Rng;
use wow_constants::{ChatMsg, SpellCastResult};
use wow_core::ObjectGuid;

use crate::spell_scripts::context::SpellScriptCtxLikeCpp;
use crate::spell_scripts::hooks::{
    ScriptActionLikeCpp, SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::zones_c1::{AURA_REMOVE_BY_DEFAULT, spell_cast_unit};

// `zone_sholazar_basin.cpp:36-56,118,157` — `enum EngineerHelice`.
const SPELL_EXPLOSION: u32 = 46_419;
const SAY_WP_4: i32 = 3;
const SPAWN_GROUP_FLAMES_1: i32 = 67;
const SPAWN_GROUP_FLAMES_2: i32 = 68;
const DETONATE_FLAMES_DESPAWN_MS: i32 = 20_000;
const DETONATE_SPAWN_GROUP_FLAMES_BIT: u32 = 1 << 0;
const DETONATE_TALK_BIT: u32 = 1 << 1;

// `zone_sholazar_basin.cpp:371-384` — `enum MiscLifewarden`.
const NPC_PRESENCE: u32 = 28_563;
const NPC_SABOTEUR: u32 = 28_538;
const NPC_SERVANT: u32 = 28_320;
const WHISPER_ACTIVATE: i32 = 0;
const SPELL_FREYA_DUMMY: u32 = 51_318;
const SPELL_LIFEFORCE: u32 = 51_395;
const SPELL_FREYA_DUMMY_TRIGGER: u32 = 51_335;
const SPELL_LASHER_EMERGE: u32 = 48_195;
const SPELL_WILD_GROWTH: u32 = 52_948;
const LIFEWARDEN_PRESENCE_RANGE: f32 = 50.0_f32;
const LIFEWARDEN_TALK_BIT: u32 = 1 << 0;
const LIFEWARDEN_REVIVE_SERVANTS_BIT: u32 = 1 << 1;

// `zone_sholazar_basin.cpp:439-460` & `SharedDefines.h:1824` — `enum KickWhatKick`.
const NPC_LUCKY_WILHELM: u32 = 28_054;
const NPC_APPLE: u32 = 28_053;
const NPC_DROSTAN: u32 = 28_328;
const NPC_CRUNCHY: u32 = 28_346;
const NPC_THICKBIRD: u32 = 28_093;
const SPELL_HIT_APPLE: u32 = 51_331;
const SPELL_MISS_APPLE: u32 = 51_332;
const SPELL_MISS_BIRD_APPLE: u32 = 51_366;
const SPELL_APPLE_FALL: u32 = 51_371;
const SPELL_BIRD_FALL: u32 = 51_369;
const EVENT_MISS: i32 = 0;
const EVENT_HIT: i32 = 1;
const EVENT_MISS_BIRD: i32 = 2;
const SAY_WILHELM_MISS: i32 = 0;
const SAY_WILHELM_HIT: i32 = 1;
const SAY_DROSTAN_REPLY_MISS: i32 = 0;
const SPELL_CUSTOM_ERROR_MUST_TARGET_WILHELM: u32 = 27;
const RJR_WILHELM_TALK_BIT: u32 = 1 << 0;
const RJR_DROSTAN_TALK_BIT: u32 = 1 << 1;
const RJR_BIRD_KILLED_BIT: u32 = 1 << 2;
const RJR_CRUNCHY_MOVE_BIT: u32 = 1 << 3;

// `zone_sholazar_basin.cpp:578-583` — `enum ReturnedSevenfold`.
const SPELL_FREYAS_WARD: u32 = 51_845;
const SPELL_SEVENFOLD_RETRIBUTION: u32 = 51_856;
const SPELL_DEATHBOLT: u32 = 51_855;

// `zone_sholazar_basin.cpp:619-622` — `enum BurningToHelp`.
const SPELL_SPUTUM_COLLECTED: u32 = 52_306;
const SPELL_HYDRA_SPUTUM: u32 = 52_307;

// `zone_sholazar_basin.cpp:679-688` — `enum ACleansingSong`.
const SPELL_SUMMON_SPIRIT_ATHA: u32 = 52_954;
const SPELL_SUMMON_SPIRIT_HAKHALAN: u32 = 52_958;
const SPELL_SUMMON_SPIRIT_KOOSU: u32 = 52_959;
const AREA_BITTERTIDE_LAKE: u32 = 4_385;
const AREA_RIVERS_HEART: u32 = 4_290;
const AREA_WINTERGRASP_RIVER: u32 = 4_388;

// `zone_sholazar_basin.cpp:732-735` — `enum StrengthOfTheTempest`.
const SPELL_CREATE_POWER_OF_THE_TEMPEST: u32 = 53_067;

// `zone_sholazar_basin.cpp:761-780` — `spell_sholazar_flight_to_sholazar`.
const FLIGHT_TO_SHOLAZAR_SAY_BIT: u32 = 1 << 0;

/// Register all `10` Shard-C3 Northrend Zone `ScriptName` bindings into `reg`.
pub(super) fn register_c3(reg: &mut SpellScriptRegistryLikeCpp) {
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_q12688_detonate_1",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget, Sh::AfterHit],
            handle_q12688_detonate_1,
        ),
    );
    reg.register_spell_script(
        "spell_q12688_detonate_2",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q12688_detonate_2),
    );
    reg.register_spell_script(
        "spell_q12620_the_lifewarden_wrath",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_q12620_the_lifewarden_wrath),
    );
    reg.register_spell_script(
        "spell_q12589_shoot_rjr",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::CheckCast, Sh::EffectHitTarget],
            handle_q12589_shoot_rjr,
        ),
    );
    reg.register_spell_script(
        "spell_q12611_deathbolt",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q12611_deathbolt),
    );
    reg.register_spell_script(
        "spell_sholazar_take_sputum_sample",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::CheckCast, Sh::EffectHit],
            handle_sholazar_take_sputum_sample,
        ),
    );
    reg.register_spell_script(
        "spell_sholazar_sputum_collected",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_sholazar_sputum_collected),
    );
    reg.register_spell_script(
        "spell_sholazar_song_of_cleansing",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_sholazar_song_of_cleansing),
    );
    reg.register_spell_script(
        "spell_sholazar_lightning_strike",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_sholazar_lightning_strike),
    );
    reg.register_spell_script(
        "spell_sholazar_flight_to_sholazar",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_sholazar_flight_to_sholazar),
    );
}

fn handle_q12688_detonate_dummy(ctx: &mut SpellScriptCtxLikeCpp<'_>, spawn_group_id: i32) {
    if ctx.effect_index != 0 {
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
    spell_cast_unit(ctx, target_guid, target_guid, SPELL_EXPLOSION, 0);
    ctx.state.i32_slots[0] = spawn_group_id;
    ctx.state.i32_slots[1] = DETONATE_FLAMES_DESPAWN_MS;
    ctx.state.flag_bits |= DETONATE_SPAWN_GROUP_FLAMES_BIT;
}

/// `52369` - Detonate 1 (`zone_sholazar_basin.cpp:116-153`).
fn handle_q12688_detonate_1(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::EffectHitTarget => {
            handle_q12688_detonate_dummy(ctx, SPAWN_GROUP_FLAMES_1);
        }
        SpellHookKindLikeCpp::AfterHit => {
            if ctx.caster.is_creature && !ctx.caster.guid.is_empty() {
                ctx.state.guid_slot = Some(ctx.caster.guid);
                ctx.state.i32_slots[2] = SAY_WP_4;
                ctx.state.flag_bits |= DETONATE_TALK_BIT;
            }
        }
        _ => {}
    }
}

/// `52371` - Detonate 2 (`zone_sholazar_basin.cpp:155-185`).
fn handle_q12688_detonate_2(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook == SpellHookKindLikeCpp::EffectHitTarget {
        handle_q12688_detonate_dummy(ctx, SPAWN_GROUP_FLAMES_2);
    }
}

/// `51957` - Call of the Lifewarden (`zone_sholazar_basin.cpp:387-433`).
fn handle_q12620_the_lifewarden_wrath(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    if ctx.caster.guid.is_empty() {
        return;
    }

    let presence_guid = ctx
        .target
        .as_ref()
        .filter(|t| {
            t.is_creature
                && !t.guid.is_empty()
                && t.entry == NPC_PRESENCE
                && ctx.caster.distance_3d(t.x, t.y, t.z) <= LIFEWARDEN_PRESENCE_RANGE
        })
        .map(|t| t.guid)
        .or_else(|| find_creature_in_target_list(&ctx.target_list, NPC_PRESENCE));
    let Some(presence_guid) = presence_guid else {
        return;
    };

    ctx.state.guid_slot = Some(presence_guid);
    ctx.state.i32_slots[0] = WHISPER_ACTIVATE;
    ctx.state.flag_bits |= LIFEWARDEN_TALK_BIT;
    ctx.cast_triggered(presence_guid, presence_guid, SPELL_FREYA_DUMMY);

    let mut servants = Vec::new();
    let mut saboteurs = Vec::new();
    for &guid in &ctx.target_list {
        if !guid.is_creature_or_vehicle() {
            continue;
        }
        match guid.entry() {
            NPC_SERVANT => servants.push(guid),
            NPC_SABOTEUR => saboteurs.push(guid),
            _ => {}
        }
    }

    let first_saboteur = saboteurs.first().copied();
    if !servants.is_empty() {
        ctx.state.i32_slots[1] = i32::try_from(servants.len()).unwrap_or(i32::MAX);
        ctx.state.flag_bits |= LIFEWARDEN_REVIVE_SERVANTS_BIT;
    }
    for servant_guid in servants {
        ctx.cast_triggered(servant_guid, servant_guid, SPELL_FREYA_DUMMY_TRIGGER);
        spell_cast_unit(ctx, servant_guid, servant_guid, SPELL_LASHER_EMERGE, 0);
        spell_cast_unit(ctx, servant_guid, servant_guid, SPELL_WILD_GROWTH, 0);
        if let Some(enemy_guid) = first_saboteur {
            ctx.push_action(ScriptActionLikeCpp::AddThreat {
                creature: servant_guid,
                target: enemy_guid,
                amount: 1.0_f32,
            });
        }
    }
    for saboteur_guid in saboteurs {
        spell_cast_unit(ctx, presence_guid, saboteur_guid, SPELL_LIFEFORCE, 0);
    }
}

fn find_creature_in_target_list(target_list: &[ObjectGuid], entry: u32) -> Option<ObjectGuid> {
    target_list
        .iter()
        .copied()
        .find(|g| g.is_creature_or_vehicle() && g.entry() == entry)
}

fn handle_shoot_rjr_dummy(ctx: &mut SpellScriptCtxLikeCpp<'_>) {
    if ctx.effect_index != 0 || ctx.caster.guid.is_empty() {
        return;
    }
    let Some(wilhelm_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    let Some(apple_guid) = find_creature_in_target_list(&ctx.target_list, NPC_APPLE) else {
        return;
    };
    if find_creature_in_target_list(&ctx.target_list, NPC_DROSTAN).is_none() {
        return;
    }

    let shooter_guid = ctx.caster.guid;
    let shooter_is_player = ctx.caster.is_player;
    let roll = rand::thread_rng().gen_range(1_u32..=100_u32);
    let event = if roll <= 50 {
        EVENT_MISS
    } else if roll <= 83 {
        EVENT_HIT
    } else {
        EVENT_MISS_BIRD
    };

    if event == EVENT_MISS_BIRD
        && let (Some(crunchy_guid), Some(bird_guid)) = (
            find_creature_in_target_list(&ctx.target_list, NPC_CRUNCHY),
            find_creature_in_target_list(&ctx.target_list, NPC_THICKBIRD),
        )
    {
        spell_cast_unit(ctx, shooter_guid, bird_guid, SPELL_MISS_BIRD_APPLE, 0);
        spell_cast_unit(ctx, bird_guid, bird_guid, SPELL_BIRD_FALL, 0);
        ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
            target: bird_guid,
            delta: -i64::from(u32::MAX),
        });
        ctx.state.i32_slots[0] = EVENT_MISS_BIRD;
        ctx.state.i32_slots[1] = SAY_WILHELM_MISS;
        ctx.state.i32_slots[2] = SAY_DROSTAN_REPLY_MISS;
        ctx.state.guid_slot = Some(crunchy_guid);
        ctx.state.flag_bits |= RJR_WILHELM_TALK_BIT
            | RJR_DROSTAN_TALK_BIT
            | RJR_BIRD_KILLED_BIT
            | RJR_CRUNCHY_MOVE_BIT;
        return;
    }

    if event == EVENT_HIT {
        spell_cast_unit(ctx, shooter_guid, apple_guid, SPELL_HIT_APPLE, 0);
        spell_cast_unit(ctx, apple_guid, apple_guid, SPELL_APPLE_FALL, 0);
        ctx.state.i32_slots[0] = EVENT_HIT;
        ctx.state.i32_slots[1] = SAY_WILHELM_HIT;
        ctx.state.flag_bits |= RJR_WILHELM_TALK_BIT;
        if shooter_is_player {
            ctx.push_action(ScriptActionLikeCpp::KillCredit {
                player: shooter_guid,
                creature_entry: NPC_APPLE,
            });
        }
        return;
    }

    spell_cast_unit(ctx, shooter_guid, wilhelm_guid, SPELL_MISS_APPLE, 0);
    ctx.state.i32_slots[0] = EVENT_MISS;
    ctx.state.i32_slots[1] = SAY_WILHELM_MISS;
    ctx.state.i32_slots[2] = SAY_DROSTAN_REPLY_MISS;
    ctx.state.flag_bits |= RJR_WILHELM_TALK_BIT | RJR_DROSTAN_TALK_BIT;
}

/// `51330` - Shoot RJR (`zone_sholazar_basin.cpp:463-541`).
fn handle_q12589_shoot_rjr(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let targets_wilhelm = ctx
                .target
                .as_ref()
                .is_some_and(|t| !t.guid.is_empty() && t.entry == NPC_LUCKY_WILHELM);
            if !targets_wilhelm {
                ctx.set_custom_cast_result_message(SPELL_CUSTOM_ERROR_MUST_TARGET_WILHELM);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => handle_shoot_rjr_dummy(ctx),
        _ => {}
    }
}

/// `51854` - Deathbolt (`zone_sholazar_basin.cpp:586-613`).
fn handle_q12611_deathbolt(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some((target_guid, has_ward)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.has_aura(SPELL_FREYAS_WARD)))
    else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    if has_ward {
        ctx.cast_triggered(target_guid, caster_guid, SPELL_SEVENFOLD_RETRIBUTION);
    } else {
        ctx.cast_triggered(caster_guid, target_guid, SPELL_DEATHBOLT);
    }
}

/// `52308` - Take Sputum Sample (`zone_sholazar_basin.cpp:625-654`).
fn handle_sholazar_take_sputum_sample(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let required_aura = u32::try_from(ctx.state.i32_slots[0])
                .ok()
                .filter(|&id| id != 0)
                .unwrap_or(SPELL_HYDRA_SPUTUM);
            if !ctx.caster.has_aura(required_aura) {
                ctx.reject_cast(SpellCastResult::CasterAurastate as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHit if ctx.effect_index == 0 && !ctx.caster.guid.is_empty() => {
            if ctx.effect_value < 0 {
                return;
            }
            let spell_id = u32::try_from(ctx.effect_value)
                .ok()
                .filter(|&id| id != 0)
                .unwrap_or(SPELL_SPUTUM_COLLECTED);
            let caster_guid = ctx.caster.guid;
            spell_cast_unit(ctx, caster_guid, caster_guid, spell_id, 0);
        }
        _ => {}
    }
}

/// `52306` - Sputum Collected (`zone_sholazar_basin.cpp:657-673`).
fn handle_sholazar_sputum_collected(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 1
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: caster_guid,
        spell_id: SPELL_HYDRA_SPUTUM,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `52941` - Song of Cleansing (`zone_sholazar_basin.cpp:691-726`).
fn handle_sholazar_song_of_cleansing(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let summon_spell = match ctx.caster.area_id {
        AREA_BITTERTIDE_LAKE => SPELL_SUMMON_SPIRIT_ATHA,
        AREA_RIVERS_HEART => SPELL_SUMMON_SPIRIT_HAKHALAN,
        AREA_WINTERGRASP_RIVER => SPELL_SUMMON_SPIRIT_KOOSU,
        _ => return,
    };
    let caster_guid = ctx.caster.guid;
    spell_cast_unit(ctx, caster_guid, caster_guid, summon_spell, 0);
}

/// `53062` - Lightning Strike (`zone_sholazar_basin.cpp:738-754`).
fn handle_sholazar_lightning_strike(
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
        SPELL_CREATE_POWER_OF_THE_TEMPEST,
        0,
    );
}

/// `51071` - Flight to Sholazar (Missile Warning)
/// (`zone_sholazar_basin.cpp:761-780`).
fn handle_sholazar_flight_to_sholazar(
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
    let Ok(broadcast_text_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if broadcast_text_id == 0 {
        return;
    }
    ctx.state.guid_slot = Some(ctx.caster.guid);
    ctx.state.i32_slots[0] = ctx.effect_value;
    ctx.state.i32_slots[1] = i32::from(ChatMsg::MonsterSay as i8);
    ctx.state.flag_bits |= FLIGHT_TO_SHOLAZAR_SAY_BIT;
}
