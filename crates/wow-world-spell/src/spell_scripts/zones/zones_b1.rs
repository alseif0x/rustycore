// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Zone `SpellScript` + `AuraScript` implementations (Shard B1: `10` Outland
//! registrations across `zone_blades_edge_mountains.cpp`,
//! `zone_hellfire_peninsula.cpp`, `zone_nagrand.cpp`, `zone_netherstorm.cpp`,
//! and `zone_shadowmoon_valley.cpp`, together with `SCRIPT_NAMES_B`,
//! `register_b`, and shared Shard B helpers).

use rand::Rng;
use wow_constants::ChatMsg;
use wow_core::ObjectGuid;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp, get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptDispatchFnLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All `44` exact `ScriptName` registrations from Shard B of C++
/// `src/server/scripts/{Outland,Northrend}/zone_*.cpp` (Outland `16`,
/// Borean Tundra `14`, Dragonblight `14`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_B: &[&str] = &[
    // Outland/zone_blades_edge_mountains.cpp (1)
    "spell_oscillating_field",
    // Outland/zone_hellfire_peninsula.cpp (2)
    "spell_hellfire_peninsula_send_vengeance",
    "spell_hellfire_peninsula_send_vengeance_to_player",
    // Outland/zone_nagrand.cpp (3)
    "spell_nagrand_fire_bomb_target_summon_trigger",
    "spell_nagrand_fire_bomb_target_summon_effect",
    "spell_nagrand_fire_bomb_damage_missile",
    // Outland/zone_netherstorm.cpp (1)
    "spell_detonate_teleporter",
    // Outland/zone_shadowmoon_valley.cpp (3)
    "spell_unlocking_zuluheds_chains",
    "spell_shadowmoon_illidari_agent_illusion",
    "spell_shadowmoon_quest_credit_crazed_colossus",
    // Outland/zone_terokkar_forest.cpp (6)
    "spell_skyguard_flare",
    "spell_terokkar_free_webbed",
    "spell_terokkar_free_webbed_on_quest",
    "spell_terokkar_shadowy_disguise_cast_from_questgiver",
    "spell_terokkar_shadowy_disguise",
    "spell_terokkar_cancel_shadowy_disguise",
    // Northrend/zone_borean_tundra.cpp (14)
    "spell_arcane_chains_character_force_cast",
    "spell_red_dragonblood",
    "spell_windsoul_totem_aura",
    "spell_q11719_bloodspore_ruination_45997",
    "spell_q11653_shortening_blaster",
    "spell_borean_tundra_nerubar_web_random_unit_not_on_quest",
    "spell_borean_tundra_nerubar_web_random_unit_not_on_quest_dummy",
    "spell_borean_tundra_nerubar_web_random_unit_on_quest_dummy",
    "spell_borean_tundra_dispel_freed_soldier_debuff",
    "spell_borean_tundra_deliver_kodo",
    "spell_borean_tundra_kodo_delivered",
    "spell_borean_tundra_neural_needle",
    "spell_borean_tundra_prototype_neural_needle",
    "spell_borean_tundra_arcane_prisoner_rescue",
    // Northrend/zone_dragonblight.cpp (14)
    "spell_q12096_q12092_dummy",
    "spell_q12096_q12092_bark",
    "spell_dragonblight_warsong_battle_standard",
    "spell_dragonblight_moti_mirror_image_script_effect",
    "spell_dragonblight_moti_hourglass_cast_see_invis_on_master",
    "spell_dragonblight_call_out_injured_soldier",
    "spell_dragonblight_high_executor_branding_iron",
    "spell_dragonblight_cancel_banshees_magic_mirror",
    "spell_dragonblight_scarlet_raven_priest_image_master",
    "spell_dragonblight_cancel_scarlet_raven_priest_image",
    "spell_dragonblight_bombard_the_ballistae_fx_master",
    "spell_dragonblight_surge_needle_teleporter",
    "spell_dragonblight_fill_blood_unholy_frost_gem",
    "spell_dragonblight_corrosive_spit",
];

// C++ `AuraRemoveMode` (`SpellAuraDefines.h:66-70`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
pub(super) const AURA_REMOVE_BY_EXPIRE: u8 = 5;

// Shared `SpellCastScriptStateLikeCpp::flag_bits` markers across Shard B.
const ZONE_STATE_QUEST_NOT_INCOMPLETE_BIT: u32 = 1 << 0;
pub(super) const ZONE_STATE_CREATURE_TALK_BIT: u32 = 1 << 1;
pub(super) const ZONE_STATE_UNIT_SAY_BIT: u32 = 1 << 2;

// `AuraScriptRuntimeStateLikeCpp::flag_bits` hint for `GetNativeGender() == GENDER_FEMALE`.
const AURA_TARGET_FEMALE_BIT: u32 = 1 << 0;

// Blade's Edge Mountains (`zone_blades_edge_mountains.cpp:918-924`).
const SPELL_OSCILLATION_FIELD: u32 = 37_408;
const QUEST_GAUGING_THE_RESONANT_FREQUENCY: u32 = 10_594;

// Hellfire Peninsula (`zone_hellfire_peninsula.cpp:799-803`).
const SPELL_SEND_VENGEANCE_TO_PLAYER: u32 = 39_202;
const SPELL_SUMMON_FEL_SPIRIT: u32 = 39_206;

// Nagrand (`zone_nagrand.cpp:715-721`).
const SPELL_FIRE_BOMB_TARGET_SUMMON_EFFECT: u32 = 31_960;
const SPELL_FIRE_BOMB_DAMAGE_MISSILE: u32 = 31_961;
const SPELL_FIRE_BOMB_SUMMON_CATAPULT_BLAZE: u32 = 31_963;
const SPELL_FIRE_BOMB_FLAMES: u32 = 34_658;

// Netherstorm (`zone_netherstorm.cpp:465-473`).
const SPELL_TELEPORTER_KILL_CREDIT_1: u32 = 38_982;
const SPELL_TELEPORTER_KILL_CREDIT_2: u32 = 38_983;
const SPELL_TELEPORTER_KILL_CREDIT_3: u32 = 38_984;
const NPC_WESTERN_TELEPORTER_CREDIT: u32 = 22_348;
const NPC_EASTERN_TELEPORTER_CREDIT: u32 = 22_351;
const NPC_CENTRAL_TELEPORTER_CREDIT: u32 = 22_350;

// Shadowmoon Valley (`zone_shadowmoon_valley.cpp:1489-1587`).
const NPC_KARYNAKU: u32 = 22_112;
const KARYNAKU_SEARCH_DIST: f32 = 15.0_f32;
const SPELL_ILLIDARI_DISGUISE_MALE: u32 = 38_225;
const SPELL_ILLIDARI_DISGUISE_FEMALE: u32 = 38_227;
const SPELL_KILL_CREDIT_CRAZED_COLOSSUS: u32 = 38_228;

const SPELL_SCRIPTS_B1: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    (
        "spell_oscillating_field",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_oscillating_field,
    ),
    (
        "spell_hellfire_peninsula_send_vengeance",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_hellfire_peninsula_send_vengeance,
    ),
    (
        "spell_hellfire_peninsula_send_vengeance_to_player",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_hellfire_peninsula_send_vengeance_to_player,
    ),
    (
        "spell_nagrand_fire_bomb_target_summon_trigger",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_nagrand_fire_bomb_target_summon_trigger,
    ),
    (
        "spell_nagrand_fire_bomb_target_summon_effect",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_nagrand_fire_bomb_target_summon_effect,
    ),
    (
        "spell_nagrand_fire_bomb_damage_missile",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_nagrand_fire_bomb_damage_missile,
    ),
    (
        "spell_detonate_teleporter",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_detonate_teleporter,
    ),
    (
        "spell_unlocking_zuluheds_chains",
        &[SpellHookKindLikeCpp::AfterHit],
        handle_unlocking_zuluheds_chains,
    ),
    (
        "spell_shadowmoon_quest_credit_crazed_colossus",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_shadowmoon_quest_credit_crazed_colossus,
    ),
];

/// Register all `44` Zone Shard B `ScriptName` bindings (`zones_b1` +
/// `zones_b2` + `zones_b3`).
pub(crate) fn register_b(reg: &mut SpellScriptRegistryLikeCpp) {
    for &(name, hooks, f) in SPELL_SCRIPTS_B1 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }
    reg.register_aura_script(
        "spell_shadowmoon_illidari_agent_illusion",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::AfterEffectApply,
                AuraHookKindLikeCpp::AfterEffectRemove,
            ],
            handle_shadowmoon_illidari_agent_illusion,
        ),
    );

    super::zones_b2::register_b2(reg);
    super::zones_b3::register_b3(reg);
}

/// Effective stack count for `spell_id` on `unit`, falling back to `1` when
/// `active_aura_spell_ids` records presence without an explicit stack entry.
pub(super) fn unit_aura_count(unit: &UnitScriptSnapshotLikeCpp, spell_id: u32) -> u8 {
    let stacks = unit.aura_stacks(spell_id);
    if stacks > 0 {
        stacks
    } else if unit.has_aura(spell_id) {
        1
    } else {
        0
    }
}

/// Emit a unit-targeted `CastSpell` from a `SpellScript` hook with explicit
/// `triggered_flags`.
pub(super) fn spell_cast_unit(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
) {
    let original_caster = ctx.original_caster_guid;
    let cast_item_guid = ctx.cast_item_guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [None; 3],
        original_caster,
        triggering_aura_spell_id: None,
        cast_item_guid,
    });
}

/// Emit a default-mode `RemoveAura` from a `SpellScript` hook.
pub(super) fn spell_remove_default(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    target: ObjectGuid,
    spell_id: u32,
) {
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target,
        spell_id,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// Emit a unit-targeted `CastSpell` from an `AuraScript` hook with explicit
/// `triggered_flags`.
pub(super) fn aura_cast_unit(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    });
}

/// Emit a default-mode `RemoveAura` from an `AuraScript` hook.
fn aura_remove_default(ctx: &mut AuraScriptCtxLikeCpp, target: ObjectGuid, spell_id: u32) {
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target,
        spell_id,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// Select a uniform random `u32` from a non-empty pool.
pub(super) fn pick_random_u32(pool: &[u32]) -> u32 {
    let idx = rand::thread_rng().gen_range(0..pool.len());
    pool[idx]
}

/// Select a uniform random `i32` from a non-empty pool.
pub(super) fn pick_random_i32(pool: &[i32]) -> i32 {
    let idx = rand::thread_rng().gen_range(0..pool.len());
    pool[idx]
}

/// C++ `roll_chance_i(chance)` (`0..=100`).
pub(super) fn roll_chance_i32(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    rand::thread_rng().gen_range(0..100) < chance
}

/// Resolve a `TempSummon::GetSummonerUnit()` GUID carried in `ctx.state.guid_slot`
/// or `ctx.original_caster_guid`.
pub(super) fn resolve_summoner_guid(ctx: &SpellScriptCtxLikeCpp<'_>) -> Option<ObjectGuid> {
    ctx.state
        .guid_slot
        .filter(|g| !g.is_empty())
        .or_else(|| ctx.original_caster_guid.filter(|g| !g.is_empty()))
}

/// Resolve a nearby creature matching `entry` within `max_dist` yards (mirrors
/// `caster->FindNearestCreature(entry, max_dist)` over snapshot / state hints).
pub(super) fn find_nearby_creature_guid(
    ctx: &SpellScriptCtxLikeCpp<'_>,
    entry: u32,
    max_dist: f32,
) -> Option<ObjectGuid> {
    if let Some(target) = ctx.target.as_ref()
        && target.is_creature
        && target.entry == entry
        && !target.guid.is_empty()
        && ctx.caster.distance_3d(target.x, target.y, target.z) <= max_dist
    {
        return Some(target.guid);
    }
    if let Some(guid) = ctx.state.guid_slot.filter(|g| {
        !g.is_empty() && g.is_creature_or_vehicle() && (g.entry() == entry || g.entry() == 0)
    }) {
        return Some(guid);
    }
    ctx.target_list
        .iter()
        .copied()
        .find(|g| !g.is_empty() && g.is_creature_or_vehicle() && g.entry() == entry)
}

/// Record a `Unit::Say(broadcastTextId, speaker)` emission in `ctx.state`.
pub(super) fn record_unit_say(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    speaker: ObjectGuid,
    broadcast_text_id: i32,
) {
    ctx.state.i32_slots[0] = broadcast_text_id;
    ctx.state.i32_slots[1] = i32::from(ChatMsg::Say as u8);
    ctx.state.guid_slot = Some(speaker);
    ctx.state.flag_bits |= ZONE_STATE_UNIT_SAY_BIT;
}

/// Shared gender-disguise aura implementation for `38224` and `32756`.
pub(super) fn handle_gender_disguise_aura(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
    male_spell: u32,
    female_spell: u32,
) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            if !ctx.owner.is_player {
                return;
            }
            let is_female = ctx.amount == 1
                || get_aura_script_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid)
                    .is_some_and(|st| (st.flag_bits & AURA_TARGET_FEMALE_BIT) != 0);
            let disguise_spell = if is_female { female_spell } else { male_spell };
            aura_cast_unit(ctx, owner, owner, disguise_spell, 0);
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let _ = cleanup_aura_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid);
            aura_remove_default(ctx, owner, male_spell);
            aura_remove_default(ctx, owner, female_spell);
        }
        _ => {}
    }
}

/// `37408` — `spell_oscillating_field` (`zone_blades_edge_mountains.cpp:984-1008`).
fn handle_oscillating_field(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if (ctx.state.flag_bits & ZONE_STATE_QUEST_NOT_INCOMPLETE_BIT) != 0 {
        return;
    }
    let Some((player_guid, count)) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| (t.guid, unit_aura_count(t, SPELL_OSCILLATION_FIELD)))
    else {
        return;
    };
    if count == 5 {
        ctx.push_action(ScriptActionLikeCpp::AreaExploredOrEventHappens {
            player: player_guid,
            quest_id: QUEST_GAUGING_THE_RESONANT_FREQUENCY,
        });
    }
}

/// `39190` — `spell_hellfire_peninsula_send_vengeance`
/// (`zone_hellfire_peninsula.cpp:806-824`).
fn handle_hellfire_peninsula_send_vengeance(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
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
    let Some(summoner_guid) = resolve_summoner_guid(ctx) else {
        return;
    };
    ctx.cast_triggered(target_guid, summoner_guid, SPELL_SEND_VENGEANCE_TO_PLAYER);
}

/// `39202` — `spell_hellfire_peninsula_send_vengeance_to_player`
/// (`zone_hellfire_peninsula.cpp:827-843`).
fn handle_hellfire_peninsula_send_vengeance_to_player(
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
    ctx.cast_triggered(target_guid, target_guid, SPELL_SUMMON_FEL_SPIRIT);
}

/// `31959` — `spell_nagrand_fire_bomb_target_summon_trigger`
/// (`zone_nagrand.cpp:724-742`).
fn handle_nagrand_fire_bomb_target_summon_trigger(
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
    let Some(summoner_guid) = resolve_summoner_guid(ctx) else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    spell_cast_unit(
        ctx,
        caster_guid,
        summoner_guid,
        SPELL_FIRE_BOMB_TARGET_SUMMON_EFFECT,
        0,
    );
}

/// `31960` — `spell_nagrand_fire_bomb_target_summon_effect`
/// (`zone_nagrand.cpp:745-761`).
fn handle_nagrand_fire_bomb_target_summon_effect(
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
    spell_cast_unit(
        ctx,
        target_guid,
        caster_guid,
        SPELL_FIRE_BOMB_DAMAGE_MISSILE,
        0,
    );
}

/// `31961` — `spell_nagrand_fire_bomb_damage_missile` (`zone_nagrand.cpp:764-782`).
fn handle_nagrand_fire_bomb_damage_missile(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 2 {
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
        SPELL_FIRE_BOMB_SUMMON_CATAPULT_BLAZE,
        0,
    );
    spell_cast_unit(ctx, target_guid, target_guid, SPELL_FIRE_BOMB_FLAMES, 0);
}

/// `38920` — `spell_detonate_teleporter` (`zone_netherstorm.cpp:476-528`).
fn handle_detonate_teleporter(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 2
        || !ctx.caster.is_creature
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some(target_entry) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && !t.guid.is_empty())
        .map(|t| t.entry)
    else {
        return;
    };
    let Some(player_guid) = ctx
        .original_caster_guid
        .or(ctx.state.guid_slot)
        .filter(|g| g.is_player() && !g.is_empty())
    else {
        return;
    };
    let credit_spell = match target_entry {
        NPC_WESTERN_TELEPORTER_CREDIT => SPELL_TELEPORTER_KILL_CREDIT_1,
        NPC_EASTERN_TELEPORTER_CREDIT => SPELL_TELEPORTER_KILL_CREDIT_2,
        NPC_CENTRAL_TELEPORTER_CREDIT => SPELL_TELEPORTER_KILL_CREDIT_3,
        _ => return,
    };
    spell_cast_unit(ctx, player_guid, player_guid, credit_spell, 0);
}

/// `38790` — `spell_unlocking_zuluheds_chains`
/// (`zone_shadowmoon_valley.cpp:1495-1519`).
fn handle_unlocking_zuluheds_chains(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterHit || !ctx.caster.is_player || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some(karynaku_guid) = find_nearby_creature_guid(ctx, NPC_KARYNAKU, KARYNAKU_SEARCH_DIST)
    else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    ctx.state.guid_slot = Some(karynaku_guid);
    ctx.push_action(ScriptActionLikeCpp::KillCredit {
        player: caster_guid,
        creature_entry: NPC_KARYNAKU,
    });
}

/// `38224` — `spell_shadowmoon_illidari_agent_illusion`
/// (`zone_shadowmoon_valley.cpp:1590-1616`).
fn handle_shadowmoon_illidari_agent_illusion(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    handle_gender_disguise_aura(
        ctx,
        hook,
        SPELL_ILLIDARI_DISGUISE_MALE,
        SPELL_ILLIDARI_DISGUISE_FEMALE,
    );
}

/// `38223` — `spell_shadowmoon_quest_credit_crazed_colossus`
/// (`zone_shadowmoon_valley.cpp:1619-1641`).
fn handle_shadowmoon_quest_credit_crazed_colossus(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Ok(req_aura) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if req_aura == 0 {
        return;
    }
    let Some((target_guid, has_aura)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.has_aura(req_aura)))
    else {
        return;
    };
    if has_aura {
        spell_cast_unit(
            ctx,
            target_guid,
            target_guid,
            SPELL_KILL_CREDIT_CRAZED_COLOSSUS,
            0,
        );
    }
}
