// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Quest `SpellScript` + `AuraScript` implementations (part 3 of 4):
//! `spell_q13264_q13276_q13288_q13289_burst_at_the_seams_59576` through
//! `spell_q12919_gymers_throw` (`15` `ScriptName`s from
//! `spell_quest.cpp:919-1368` + `1645-1663`).

use std::f32::consts::PI;

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    ABOM_FLAG_DESPAWNED_BIT, ABOM_FLAG_FAKE_DEAD_BIT, ABOM_FLAG_FEIGN_DEATH_BIT,
    ABOM_FLAG_REACT_PASSIVE_BIT, AURA_REMOVE_BY_DEFAULT, QUEST_STATE_DESPAWN_BIT,
    QUEST_STATE_QUEST_NOT_INCOMPLETE_BIT, QUEST_STATE_STOP_BIND_SIGHT_BIT,
    QUEST_STATE_STOP_CHARM_BIT, cast_spell_action, cast_triggered_aura, effective_self_caster,
};

// `spell_q13264_*` / `spell_q12690_*` (`spell_quest.cpp:919-953`).
const AREA_THE_BROKEN_FRONT: u32 = 4_507;
const AREA_MORD_RETHAR_THE_DEATH_GATE: u32 = 4_508;
const NPC_ICY_GHOUL: u32 = 31_142;
const NPC_VICIOUS_GEIST: u32 = 31_147;
const NPC_RISEN_ALLIANCE_SOLDIERS: u32 = 31_205;
const SPELL_BLOATED_ABOMINATION_FEIGN_DEATH: u32 = 52_593;
const SPELL_BURST_AT_THE_SEAMS_BONE: u32 = 52_516;
const SPELL_EXPLODE_ABOMINATION_MEAT: u32 = 52_520;
const SPELL_EXPLODE_ABOMINATION_BLOODY_MEAT: u32 = 52_523;
const SPELL_TROLL_EXPLOSION: u32 = 52_565;
const SPELL_EXPLODE_TROLL_MEAT: u32 = 52_578;
const SPELL_EXPLODE_TROLL_BLOODY_MEAT: u32 = 52_580;
const SPELL_BURST_AT_THE_SEAMS_59579: u32 = 59_579;
const SPELL_BURST_AT_THE_SEAMS_52508: u32 = 52_508;
const SPELL_BURST_AT_THE_SEAMS_59580: u32 = 59_580;
const SPELL_ASSIGN_GHOUL_KILL_CREDIT_TO_MASTER: u32 = 59_590;
const SPELL_ASSIGN_GEIST_KILL_CREDIT_TO_MASTER: u32 = 60_041;
const SPELL_ASSIGN_SKELETON_KILL_CREDIT_TO_MASTER: u32 = 60_039;
const SPELL_DRAKKARI_SKULLCRUSHER_CREDIT: u32 = 52_590;
const SPELL_SUMMON_DRAKKARI_CHIEFTAIN: u32 = 52_616;
const BURST_52510_DESPAWN_MS: i32 = 2_000;

// `spell_q12308_escape_from_silverbrook*` (`spell_quest.cpp:1161-1164`).
const SPELL_SUMMON_WORGEN: u32 = 48_681;
const DEFAULT_SILVERBROOK_WORGEN_RADIUS: f32 = 15.0;

// `spell_q12641_death_comes_from_on_high` (`spell_quest.cpp:1203-1214`).
const SPELL_FORGE_CREDIT: u32 = 51_974;
const SPELL_TOWN_HALL_CREDIT: u32 = 51_977;
const SPELL_SCARLET_HOLD_CREDIT: u32 = 51_980;
const SPELL_CHAPEL_CREDIT: u32 = 51_982;
const NPC_NEW_AVALON_FORGE: u32 = 28_525;
const NPC_NEW_AVALON_TOWN_HALL: u32 = 28_543;
const NPC_SCARLET_HOLD: u32 = 28_542;
const NPC_CHAPEL_OF_THE_CRIMSON_FLAME: u32 = 28_544;

// `spell_q12641_recall_eye_of_acherus` (`spell_quest.cpp:1261-1264`).
const SPELL_THE_EYE_OF_ACHERUS: u32 = 51_852;

// `spell_q12619_emblazon_runeblade` (`spell_quest.cpp:1285-1301`).
const SPELL_EMBLAZON_RUNEBLADE_TRIGGER: u32 = 51_770;

// `spell_q12919_gymers_*` (`spell_quest.cpp:1315-1348`).
const SPELL_RIDE_GYMER: u32 = 43_671;
const SPELL_GRABBED: u32 = 55_424;
const SPELL_VARGUL_EXPLOSION: u32 = 55_569;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    register_batch_a(reg);
    register_batch_b(reg);
}

fn register_batch_a(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_q13264_q13276_q13288_q13289_burst_at_the_seams_59576",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q13264_burst_at_the_seams_59576,
        ),
    );
    reg.register_aura_script(
        "spell_q13264_q13276_q13288_q13289_burst_at_the_seams_59579",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_q13264_burst_at_the_seams_59579,
        ),
    );
    reg.register_aura_script(
        "spell_q13264_q13276_q13288_q13289_bloated_abom_feign_death",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_q13264_bloated_abom_feign_death,
        ),
    );
    reg.register_spell_script(
        "spell_q13264_q13276_q13288_q13289_area_restrict_abom",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q13264_area_restrict_abom),
    );
    reg.register_spell_script(
        "spell_q13264_q13276_q13288_q13289_assign_credit_to_master",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q13264_assign_credit_to_master,
        ),
    );
    reg.register_spell_script(
        "spell_q12690_burst_at_the_seams_52510",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q12690_burst_at_the_seams_52510,
        ),
    );
    reg.register_spell_script(
        "spell_q11896_weakness_to_lightning_46444",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q11896_weakness_to_lightning_46444,
        ),
    );
    reg.register_spell_script(
        "spell_q12308_escape_from_silverbrook_summon_worgen",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::DestinationTargetSelect],
            handle_q12308_escape_from_silverbrook_summon_worgen,
        ),
    );
}

fn register_batch_b(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_q12308_escape_from_silverbrook",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_q12308_escape_from_silverbrook),
    );
    reg.register_spell_script(
        "spell_q12641_death_comes_from_on_high",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q12641_death_comes_from_on_high,
        ),
    );
    reg.register_spell_script(
        "spell_q12641_recall_eye_of_acherus",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q12641_recall_eye_of_acherus),
    );
    reg.register_aura_script(
        "spell_q12619_emblazon_runeblade",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_q12619_emblazon_runeblade),
    );
    reg.register_spell_script(
        "spell_q12619_emblazon_runeblade_effect",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_q12619_emblazon_runeblade_effect),
    );
    reg.register_spell_script(
        "spell_q12919_gymers_grab",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q12919_gymers_grab),
    );
    reg.register_spell_script(
        "spell_q12919_gymers_throw",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q12919_gymers_throw),
    );
}

/// `59576` - Burst at the Seams (`spell_quest.cpp:956-991`).
fn handle_q13264_burst_at_the_seams_59576(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster.is_creature || ctx.caster.guid.is_empty() {
        return;
    }
    let creature_guid = ctx.caster.guid;
    for spell_id in [
        SPELL_BLOATED_ABOMINATION_FEIGN_DEATH,
        SPELL_BURST_AT_THE_SEAMS_59579,
        SPELL_BURST_AT_THE_SEAMS_BONE,
        SPELL_BURST_AT_THE_SEAMS_BONE,
        SPELL_BURST_AT_THE_SEAMS_BONE,
        SPELL_EXPLODE_ABOMINATION_MEAT,
        SPELL_EXPLODE_ABOMINATION_BLOODY_MEAT,
        SPELL_EXPLODE_ABOMINATION_BLOODY_MEAT,
        SPELL_EXPLODE_ABOMINATION_BLOODY_MEAT,
    ] {
        ctx.cast_triggered(creature_guid, creature_guid, spell_id);
    }
}

/// `59579` - Burst at the Seams (`spell_quest.cpp:994-1033`).
fn handle_q13264_burst_at_the_seams_59579(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let target_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            for spell_id in [
                SPELL_TROLL_EXPLOSION,
                SPELL_EXPLODE_ABOMINATION_MEAT,
                SPELL_EXPLODE_TROLL_MEAT,
                SPELL_EXPLODE_TROLL_MEAT,
                SPELL_EXPLODE_TROLL_BLOODY_MEAT,
                SPELL_BURST_AT_THE_SEAMS_BONE,
            ] {
                ctx.push_action(cast_triggered_aura(target_guid, target_guid, spell_id));
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            if !ctx.caster_guid.is_empty() {
                let credit_spell = match ctx.owner.entry {
                    NPC_ICY_GHOUL => Some(SPELL_ASSIGN_GHOUL_KILL_CREDIT_TO_MASTER),
                    NPC_VICIOUS_GEIST => Some(SPELL_ASSIGN_GEIST_KILL_CREDIT_TO_MASTER),
                    NPC_RISEN_ALLIANCE_SOLDIERS => {
                        Some(SPELL_ASSIGN_SKELETON_KILL_CREDIT_TO_MASTER)
                    }
                    _ => None,
                };
                if let Some(spell_id) = credit_spell {
                    ctx.push_action(cast_triggered_aura(target_guid, ctx.caster_guid, spell_id));
                }
            }
            ctx.push_action(cast_triggered_aura(
                target_guid,
                target_guid,
                SPELL_BURST_AT_THE_SEAMS_59580,
            ));
        }
        _ => {}
    }
}

/// `52593` - Bloated Abomination Feign Death (`spell_quest.cpp:1036-1060`).
fn handle_q13264_bloated_abom_feign_death(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let caster_key = effective_self_caster(ctx);
    let is_creature = ctx.owner.is_creature;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
                st.flag_bits |= ABOM_FLAG_FAKE_DEAD_BIT | ABOM_FLAG_FEIGN_DEATH_BIT;
                if is_creature {
                    st.flag_bits |= ABOM_FLAG_REACT_PASSIVE_BIT;
                }
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove if is_creature => {
            with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
                st.flag_bits |= ABOM_FLAG_DESPAWNED_BIT;
            });
        }
        _ => {}
    }
}

/// `76245` - Area Restrict Abom (`spell_quest.cpp:1063-1078`).
fn handle_q13264_area_restrict_abom(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_creature, area_id)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_creature, t.area_id))
    else {
        return;
    };
    if is_creature && area_id != AREA_THE_BROKEN_FRONT && area_id != AREA_MORD_RETHAR_THE_DEATH_GATE
    {
        ctx.state.guid_slot = Some(target_guid);
        ctx.state.i32_slots[1] = 0;
        ctx.state.flag_bits |= QUEST_STATE_DESPAWN_BIT;
    }
}

/// `59590` / `60039` / `60041` - Assign Kill Credit to Master
/// (`spell_quest.cpp:1083-1100`).
fn handle_q13264_assign_credit_to_master(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if ctx.target.as_ref().is_none_or(|t| t.guid.is_empty()) {
        return;
    }
    let Some(owner_guid) = ctx
        .state
        .guid_slot
        .or(ctx.original_caster_guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    if let Ok(spell_id) = u32::try_from(ctx.effect_value)
        && spell_id != 0
    {
        ctx.cast_triggered(owner_guid, owner_guid, spell_id);
    }
}

/// `52510` - Burst at the Seams (`spell_quest.cpp:1103-1159`).
///
/// Caller/test contract for `EFFECT_1` (`SPELL_EFFECT_KNOCK_BACK`):
/// - `ctx.original_caster_guid` or `ctx.state.guid_slot`: charmer/owner player GUID.
/// - `ctx.state.flag_bits & QUEST_STATE_QUEST_NOT_INCOMPLETE_BIT`: suppresses the
///   quest-incomplete credit/explosion branch when set.
/// - `ctx.state.i32_slots[0]`: current `QUEST_FUEL_FOR_THE_FIRE` kill count
///   (summons Drakkari Chieftain `52616` whenever `count % 20 == 0`).
fn handle_q12690_burst_at_the_seams_52510(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || !ctx.caster.is_creature {
        return;
    }
    match ctx.effect_index {
        0 => {
            ctx.state.guid_slot = Some(ctx.caster.guid);
            ctx.state.i32_slots[1] = BURST_52510_DESPAWN_MS;
            ctx.state.flag_bits |= QUEST_STATE_DESPAWN_BIT;
        }
        1 => {
            let Some((target_guid, is_creature)) = ctx
                .target
                .as_ref()
                .filter(|t| !t.guid.is_empty())
                .map(|t| (t.guid, t.is_creature))
            else {
                return;
            };
            if !is_creature || (ctx.state.flag_bits & QUEST_STATE_QUEST_NOT_INCOMPLETE_BIT) != 0 {
                return;
            }
            let Some(player_guid) = ctx
                .original_caster_guid
                .or(ctx.state.guid_slot)
                .filter(ObjectGuid::is_player)
            else {
                return;
            };
            for spell_id in [
                SPELL_BURST_AT_THE_SEAMS_BONE,
                SPELL_EXPLODE_ABOMINATION_MEAT,
                SPELL_EXPLODE_ABOMINATION_BLOODY_MEAT,
                SPELL_BURST_AT_THE_SEAMS_52508,
                SPELL_BURST_AT_THE_SEAMS_59580,
            ] {
                ctx.cast_triggered(target_guid, target_guid, spell_id);
            }
            ctx.cast_triggered(player_guid, player_guid, SPELL_DRAKKARI_SKULLCRUSHER_CREDIT);
            let kill_count = ctx.state.i32_slots[0].max(0);
            if kill_count % 20 == 0 {
                ctx.cast_triggered(player_guid, player_guid, SPELL_SUMMON_DRAKKARI_CHIEFTAIN);
            }
        }
        _ => {}
    }
}

/// `46444` - Weakness to Lightning: Cast on Master Script Effect
/// (`spell_quest.cpp:1646-1663`).
fn handle_q11896_weakness_to_lightning_46444(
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
    let Some(owner_guid) = ctx
        .state
        .guid_slot
        .or(ctx.original_caster_guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    if let Ok(spell_id) = u32::try_from(ctx.effect_value)
        && spell_id != 0
    {
        ctx.cast_triggered(target_guid, owner_guid, spell_id);
    }
}

/// Pure `GetNearPosition(dist, rel_angle)` geometry helper matching C++
/// `WorldObject::GetNearPosition` (`spell_quest.cpp:1193`).
pub(crate) fn compute_near_position(
    cx: f32,
    cy: f32,
    cz: f32,
    co: f32,
    dist: f32,
    rel_angle: f32,
) -> (f32, f32, f32) {
    let abs_angle = co + rel_angle;
    (cx + dist * abs_angle.cos(), cy + dist * abs_angle.sin(), cz)
}

/// `48681` - Summon Silverbrook Worgen (`spell_quest.cpp:1186-1201`).
fn handle_q12308_escape_from_silverbrook_summon_worgen(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::DestinationTargetSelect || ctx.effect_index != 0 {
        return;
    }
    let dist = if ctx.state.f32_slots[0] > 0.0 {
        ctx.state.f32_slots[0]
    } else {
        DEFAULT_SILVERBROOK_WORGEN_RADIUS
    };
    let angle = rand::thread_rng().gen_range(0.75_f32..=1.25_f32) * PI;
    ctx.hit_dest = Some(compute_near_position(
        ctx.caster.x,
        ctx.caster.y,
        ctx.caster.z,
        ctx.caster.o,
        dist,
        angle,
    ));
}

/// `48682` - Escape from Silverbrook - Periodic Dummy (`spell_quest.cpp:1167-1183`).
fn handle_q12308_escape_from_silverbrook(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, caster_guid, SPELL_SUMMON_WORGEN);
}

/// `51858` - Siphon of Acherus (`spell_quest.cpp:1217-1259`).
fn handle_q12641_death_comes_from_on_high(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((is_creature, entry)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.is_creature, t.entry))
    else {
        return;
    };
    if !is_creature {
        return;
    }
    let credit_spell = match entry {
        NPC_NEW_AVALON_FORGE => SPELL_FORGE_CREDIT,
        NPC_NEW_AVALON_TOWN_HALL => SPELL_TOWN_HALL_CREDIT,
        NPC_SCARLET_HOLD => SPELL_SCARLET_HOLD_CREDIT,
        NPC_CHAPEL_OF_THE_CRIMSON_FLAME => SPELL_CHAPEL_CREDIT,
        _ => return,
    };
    ctx.cast_triggered(ctx.caster.guid, ObjectGuid::EMPTY, credit_spell);
}

/// `52694` - Recall Eye of Acherus (`spell_quest.cpp:1267-1283`).
fn handle_q12641_recall_eye_of_acherus(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let player_guid = ctx
        .original_caster_guid
        .or(ctx.state.guid_slot)
        .filter(ObjectGuid::is_player)
        .or_else(|| {
            ctx.target
                .as_ref()
                .filter(|t| t.is_player && !t.guid.is_empty())
                .map(|t| t.guid)
        });
    let Some(player_guid) = player_guid else {
        return;
    };
    ctx.state.guid_slot = Some(player_guid);
    ctx.state.flag_bits |= QUEST_STATE_STOP_CHARM_BIT | QUEST_STATE_STOP_BIND_SIGHT_BIT;
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: player_guid,
        spell_id: SPELL_THE_EYE_OF_ACHERUS,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `51769` - Emblazon Runeblade (`spell_quest.cpp:1286-1299`).
fn handle_q12619_emblazon_runeblade(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    if ctx.caster_guid.is_empty() {
        return;
    }
    let trigger_spell = u32::try_from(ctx.amount)
        .ok()
        .filter(|&id| id != 0)
        .unwrap_or(SPELL_EMBLAZON_RUNEBLADE_TRIGGER);
    let caster = ctx.caster_guid;
    ctx.push_action(cast_spell_action(
        caster,
        caster,
        trigger_spell,
        None,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        Some(ctx.spell_id),
        None,
    ));
}

/// `51770` - Emblazon Runeblade (`spell_quest.cpp:1302-1313`).
fn handle_q12619_emblazon_runeblade_effect(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    if let Ok(spell_id) = u32::try_from(ctx.effect_value)
        && spell_id != 0
    {
        let caster = ctx.caster.guid;
        ctx.push_action(cast_spell_action(
            caster, caster, spell_id, None, 0, None, None, None,
        ));
    }
}

/// `55516` - Gymer's Grab (`spell_quest.cpp:1322-1343`).
fn handle_q12919_gymers_grab(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_creature)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_creature))
    else {
        return;
    };
    if !is_creature {
        return;
    }
    ctx.push_action(cast_spell_action(
        target_guid,
        ctx.caster.guid,
        SPELL_RIDE_GYMER,
        None,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        Some(2),
        None,
        None,
    ));
    ctx.cast_triggered(target_guid, target_guid, SPELL_GRABBED);
}

/// `55421` - Gymer's Throw (`spell_quest.cpp:1351-1368`).
fn handle_q12919_gymers_throw(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster_is_vehicle = ctx.caster.guid.is_vehicle() || ctx.caster.vehicle_guid.is_some();
    if !caster_is_vehicle {
        return;
    }
    let Some(passenger_guid) = ctx
        .state
        .guid_slot
        .or_else(|| ctx.target.as_ref().map(|t| t.guid))
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let vehicle_guid = ctx.caster.guid;
    ctx.push_action(ScriptActionLikeCpp::EjectVehiclePassenger {
        vehicle_guid,
        seat_id: Some(1),
    });
    ctx.cast_triggered(vehicle_guid, passenger_guid, SPELL_VARGUL_EXPLOSION);
}
