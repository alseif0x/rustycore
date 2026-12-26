// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Zone `SpellScript` + `AuraScript` implementations (Shard A3 of A1..A3):
//! all `14` Kalimdor `ScriptName` registrations (`zone_ashenvale.cpp`,
//! `zone_azuremyst_isle.cpp`, `zone_bloodmyst_isle.cpp`, `zone_durotar.cpp`,
//! `zone_dustwallow_marsh.cpp`, `zone_felwood.cpp`, `zone_silithus.cpp`).

use rand::Rng;
use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_entities::{
    TRIGGERED_FULL_MASK_LIKE_CPP, TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
};

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::zones_a1::{
    ZONE_STATE_CREATURE_TALK_BIT, ZONE_STATE_DESPAWN_BIT, pick_random_u32, roll_chance_i32,
    spell_cast_with_flags,
};

// `zone_ashenvale.cpp:374-377` — Destroy Karang's Banner (`20783`).
const GO_BANNER: u32 = 178_205;
const DELETE_GAMEOBJECT_BIT: u32 = 1 << 0;

// `zone_azuremyst_isle.cpp:638-642` — Quest 9452: Red Snapper - Very Tasty!
const SPELL_FISHED_UP_RED_SNAPPER: u32 = 29_867;
const SPELL_FISHED_UP_MURLOC: u32 = 29_869;

// `zone_bloodmyst_isle.cpp:750-769` — Quest 9670: They're Alive! Maybe...
const COCOON_SUMMON_SPELLS: [u32; 10] = [
    30_954, 30_955, 30_956, 30_957, 30_958, 30_959, 30_960, 30_961, 30_962, 30_963,
];
const SPELL_FREE_WEBBED_11: u32 = 31_010;

// `zone_durotar.cpp:116-125` — Voodoo (`17009`).
const SPELL_BREW: u32 = 16_712;
const SPELL_GHOSTLY: u32 = 16_713;
const VOODOO_HEX_SPELLS: [u32; 3] = [16_707, 16_708, 16_709];
const SPELL_GROW: u32 = 16_711;
const SPELL_LAUNCH: u32 = 16_716;

// `zone_dustwallow_marsh.cpp:23-28,124-128` — Ooze Zap & Recover the Cargo!
const SPELL_OOZE_CHANNEL_CREDIT: u32 = 42_486;
const SPELL_ENERGIZED: u32 = 42_492;
const KILL_TARGET_BIT: u32 = 1 << 0;
const QUEST_NOT_INCOMPLETE_BIT: u32 = 1 << 0;
const QUEST_FILTER_GUID_BIT: u32 = 1 << 1;
const SPELL_SUMMON_LOCKBOX: u32 = 42_288;
const SPELL_SUMMON_BURROWER: u32 = 42_289;

// `zone_felwood.cpp:115-120` — Swipe Honey (`88254`).
const NPC_HONEY_BUNNY: u32 = 47_308;
const ITEM_HONEY_GLOB: i32 = 62_820;
const SPELL_BEES: u32 = 94_064;
const HONEY_BUNNY_RANGE: f32 = 5.0_f32;
const ADD_ITEM_BIT: u32 = 1 << 0;

// `zone_felwood.cpp:169-173` — Bees! BEES! (`94064`).
const BOSS_EMOTE_BEES: i32 = 0;
const SPELL_BEES_BEES: u32 = 88_425;

// `zone_felwood.cpp:210-218` — Ruumbo's Silly Dance (`88665`).
const NPC_DRIZZLE: u32 = 47_556;
const NPC_FERLI: u32 = 47_558;
const MAP_KALIMDOR: u16 = 1;
const EMOTE_STATE_DANCE: i32 = 10;
const EMOTE_APPLIED_BIT: u32 = 1 << 0;
const DRIZZLE_SPAWN_POS: (f32, f32, f32, f32) = (3_852.52, -1_321.92, 213.3353, 5.724_68);
const FERLI_SPAWN_POS: (f32, f32, f32, f32) = (3_850.44, -1_323.34, 213.2113, 5.637_414);
const RUUMBO_SUMMON_DESPAWN_MS: u32 = 20_000;

/// Register all `14` Kalimdor `ScriptName` bindings into `reg`.
pub(super) fn register_a3(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_destroy_karangs_banner",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterCast], handle_destroy_karangs_banner),
    );
    reg.register_aura_script(
        "spell_inoculate_nestlewood",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_inoculate_nestlewood),
    );
    reg.register_spell_script(
        "spell_azuremyst_isle_cast_fishing_net",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_cast_fishing_net),
    );
    reg.register_spell_script(
        "spell_free_webbed",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_free_webbed),
    );
    reg.register_spell_script(
        "spell_free_webbed_on_quest",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_free_webbed_on_quest),
    );
    reg.register_spell_script(
        "spell_voodoo",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_voodoo),
    );
    reg.register_spell_script(
        "spell_ooze_zap",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast, Sh::EffectHitTarget], handle_ooze_zap),
    );
    reg.register_spell_script(
        "spell_ooze_zap_channel_end",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_ooze_zap_channel_end),
    );
    reg.register_spell_script(
        "spell_energize_aoe",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_energize_aoe,
        ),
    );
    reg.register_spell_script(
        "spell_dustwallow_marsh_salvage_wreckage",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_salvage_wreckage),
    );
    reg.register_spell_script(
        "spell_swipe_honey",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast, Sh::EffectHitTarget], handle_swipe_honey),
    );
    reg.register_spell_script(
        "spell_beesbees",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_beesbees),
    );
    reg.register_spell_script(
        "spell_ruumbos_silly_dance",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_ruumbos_silly_dance),
    );
    reg.register_aura_script(
        "spell_silithus_summon_cultist_periodic",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectPeriodic],
            handle_silithus_summon_cultist_periodic,
        ),
    );
}

/// `20783` - Destroy Karang's Banner (`zone_ashenvale.cpp:380-403`).
fn handle_destroy_karangs_banner(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterCast || ctx.caster.guid.is_empty() {
        return;
    }
    let max_range = ctx.state.f32_slots[0];
    let distance = ctx.state.f32_slots[1];
    if max_range > 0.0_f32 && distance > max_range {
        return;
    }
    let banner_guid = ctx
        .target_list
        .iter()
        .copied()
        .find(|guid| guid.is_game_object() && guid.entry() == GO_BANNER)
        .or_else(|| {
            ctx.target
                .as_ref()
                .filter(|target| {
                    !target.guid.is_empty()
                        && ((target.guid.is_game_object() && target.guid.entry() == GO_BANNER)
                            || target.entry == GO_BANNER)
                })
                .map(|target| target.guid)
        });
    if let Some(go_guid) = banner_guid {
        ctx.state.guid_slot = Some(go_guid);
        ctx.state.i32_slots[0] = i32::try_from(GO_BANNER).unwrap_or(0);
        ctx.state.flag_bits |= DELETE_GAMEOBJECT_BIT;
    }
}

/// `29528` - Inoculate Nestlewood Owlkin (`zone_azuremyst_isle.cpp:620-632`).
fn handle_inoculate_nestlewood(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    if !ctx.owner.is_creature {
        ctx.prevent_default_action();
    }
}

/// `29866` - Cast Fishing Net (`zone_azuremyst_isle.cpp:645-661`).
fn handle_cast_fishing_net(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let spell_id = if roll_chance_i32(66) {
        SPELL_FISHED_UP_RED_SNAPPER
    } else {
        SPELL_FISHED_UP_MURLOC
    };
    spell_cast_with_flags(ctx, caster_guid, caster_guid, spell_id, 0);
}

/// `30950` - Free Webbed Creature (`zone_bloodmyst_isle.cpp:772-788`).
fn handle_free_webbed(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    ctx.cast_triggered(
        caster_guid,
        caster_guid,
        pick_random_u32(&COCOON_SUMMON_SPELLS),
    );
}

/// `31009` - Free Webbed Creature (`zone_bloodmyst_isle.cpp:791-815`).
fn handle_free_webbed_on_quest(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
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
    if roll_chance_i32(66) {
        ctx.cast_triggered(
            caster_guid,
            caster_guid,
            pick_random_u32(&COCOON_SUMMON_SPELLS),
        );
    } else {
        ctx.cast_triggered(target_guid, caster_guid, SPELL_FREE_WEBBED_11);
    }
}

/// `17009` - Voodoo (`zone_durotar.cpp:128-146`).
fn handle_voodoo(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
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
    let spell_id = match rand::thread_rng().gen_range(0_u8..5_u8) {
        0 => SPELL_BREW,
        1 => SPELL_GHOSTLY,
        2 => pick_random_u32(&VOODOO_HEX_SPELLS),
        3 => SPELL_GROW,
        _ => SPELL_LAUNCH,
    };
    spell_cast_with_flags(ctx, caster_guid, target_guid, spell_id, 0);
}

/// `42489` - Cast Ooze Zap When Energized (`zone_dustwallow_marsh.cpp:31-62`).
fn handle_ooze_zap(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let required_aura = u32::try_from(ctx.effect_value)
                .ok()
                .filter(|&id| id > 0)
                .or_else(|| {
                    u32::try_from(ctx.state.i32_slots[0])
                        .ok()
                        .filter(|&id| id > 0)
                })
                .unwrap_or(SPELL_ENERGIZED);
            if !ctx.caster.has_aura(required_aura) {
                ctx.reject_cast(SpellCastResult::CantDoThatRightNow as u8);
                return;
            }
            if ctx
                .target
                .as_ref()
                .is_none_or(|target| target.guid.is_empty())
            {
                ctx.reject_cast(SpellCastResult::BadTargets as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 0 => {
            ctx.prevent_hit_default_effect();
            let caster_guid = ctx.caster.guid;
            if caster_guid.is_empty() {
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
            let trigger_spell = u32::try_from(ctx.effect_value)
                .ok()
                .filter(|&id| id > 0)
                .or_else(|| ctx.args.spell_id());
            if let Some(spell_id) = trigger_spell {
                ctx.cast_triggered(caster_guid, target_guid, spell_id);
            }
        }
        _ => {}
    }
}

/// `42485` - End of Ooze Channel (`zone_dustwallow_marsh.cpp:65-84`).
fn handle_ooze_zap_channel_end(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let caster_guid = ctx.caster.guid;
    if ctx.caster.is_player && !caster_guid.is_empty() {
        ctx.cast_triggered(caster_guid, caster_guid, SPELL_OOZE_CHANNEL_CREDIT);
    }
    let Some((target_guid, target_health)) = ctx
        .target
        .as_ref()
        .filter(|target| !target.guid.is_empty())
        .map(|target| (target.guid, target.health))
    else {
        return;
    };
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= KILL_TARGET_BIT;
    let kill_delta = -i64::try_from(target_health.max(1)).unwrap_or(i64::MAX);
    ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
        target: target_guid,
        delta: kill_delta,
    });
}

/// `42492` - Cast Energized (`zone_dustwallow_marsh.cpp:87-118`).
fn handle_energize_aoe(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect if matches!(ctx.effect_index, 0 | 1) => {
            if (ctx.state.flag_bits & QUEST_NOT_INCOMPLETE_BIT) != 0 {
                ctx.target_list.clear();
            } else if (ctx.state.flag_bits & QUEST_FILTER_GUID_BIT) != 0 {
                let allowed = ctx.state.guid_slot;
                ctx.target_list
                    .retain(|guid| guid.is_player() && Some(*guid) == allowed);
            } else {
                ctx.target_list.retain(ObjectGuid::is_player);
            }
            if !ctx.caster.guid.is_empty() {
                ctx.target_list.push(ctx.caster.guid);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 0 => {
            ctx.prevent_hit_default_effect();
            let caster_guid = ctx.caster.guid;
            if caster_guid.is_empty() {
                return;
            }
            if let Ok(spell_id) = u32::try_from(ctx.effect_value)
                && spell_id > 0
            {
                ctx.cast_triggered(caster_guid, caster_guid, spell_id);
            }
        }
        _ => {}
    }
}

/// `42287` - Salvage Wreckage (`zone_dustwallow_marsh.cpp:131-147`).
fn handle_salvage_wreckage(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let spell_id = if roll_chance_i32(50) {
        SPELL_SUMMON_LOCKBOX
    } else {
        SPELL_SUMMON_BURROWER
    };
    spell_cast_with_flags(ctx, caster_guid, caster_guid, spell_id, 0);
}

fn find_nearby_honey_bunny(ctx: &SpellScriptCtxLikeCpp<'_>) -> Option<ObjectGuid> {
    if let Some(target) = ctx.target.as_ref()
        && target.is_creature
        && target.is_alive
        && !target.guid.is_empty()
        && target.entry == NPC_HONEY_BUNNY
        && ctx.caster.distance_3d(target.x, target.y, target.z) <= HONEY_BUNNY_RANGE
    {
        return Some(target.guid);
    }
    if ctx.state.f32_slots[0] > HONEY_BUNNY_RANGE {
        return None;
    }
    ctx.target_list
        .iter()
        .copied()
        .find(|guid| guid.is_any_type_creature() && guid.entry() == NPC_HONEY_BUNNY)
}

/// `88254` - Swipe Honey (`zone_felwood.cpp:122-163`).
fn handle_swipe_honey(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            if find_nearby_honey_bunny(ctx).is_none() {
                ctx.reject_cast(SpellCastResult::OutOfRange as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 0 => {
            let caster_guid = ctx.caster.guid;
            if !ctx.caster.is_player || caster_guid.is_empty() {
                return;
            }
            let Some(honey_guid) = find_nearby_honey_bunny(ctx) else {
                return;
            };
            ctx.state.i32_slots[0] = ITEM_HONEY_GLOB;
            ctx.state.i32_slots[1] = 1;
            ctx.state.flag_bits |= ADD_ITEM_BIT;
            if rand::thread_rng().gen_range(1_u32..=100_u32) < 30 {
                spell_cast_with_flags(ctx, honey_guid, caster_guid, SPELL_BEES, 0);
            } else {
                ctx.state.guid_slot = Some(honey_guid);
                ctx.state.flag_bits |= ZONE_STATE_DESPAWN_BIT;
            }
        }
        _ => {}
    }
}

/// `94064` - Bees! BEES! (`zone_felwood.cpp:175-204`).
fn handle_beesbees(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_creature
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let Some(player_guid) = ctx
        .target
        .as_ref()
        .filter(|target| target.is_player && !target.guid.is_empty())
        .map(|target| target.guid)
    else {
        return;
    };
    ctx.state.guid_slot = Some(caster_guid);
    ctx.state.i32_slots[0] = BOSS_EMOTE_BEES;
    ctx.state.flag_bits |= ZONE_STATE_CREATURE_TALK_BIT | ZONE_STATE_DESPAWN_BIT;
    spell_cast_with_flags(ctx, caster_guid, player_guid, SPELL_BEES_BEES, 0);
}

/// `88665` - Ruumbo's Silly Dance (`zone_felwood.cpp:220-250`).
fn handle_ruumbos_silly_dance(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((player_guid, map_id)) = ctx
        .target
        .as_ref()
        .filter(|target| target.is_player && !target.guid.is_empty())
        .map(|target| (target.guid, target.map_id))
    else {
        return;
    };
    ctx.state.guid_slot = Some(player_guid);
    ctx.state.i32_slots[0] = EMOTE_STATE_DANCE;
    ctx.state.flag_bits |= EMOTE_APPLIED_BIT;
    if map_id != MAP_KALIMDOR {
        return;
    }
    for (entry, (x, y, z, o)) in [
        (NPC_DRIZZLE, DRIZZLE_SPAWN_POS),
        (NPC_FERLI, FERLI_SPAWN_POS),
    ] {
        ctx.push_action(ScriptActionLikeCpp::SummonCreature {
            summoner: player_guid,
            entry,
            map_id: MAP_KALIMDOR,
            x,
            y,
            z,
            o,
            despawn_ms: RUUMBO_SUMMON_DESPAWN_MS,
        });
    }
}

/// `24745`..=`24793`, `46595` - Summon Cultist Periodic (`zone_silithus.cpp:1449-1469`).
fn handle_silithus_summon_cultist_periodic(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    let trigger_spell = ctx
        .args
        .spell_id()
        .or_else(|| u32::try_from(ctx.amount).ok().filter(|&id| id > 0));
    let Some(spell_id) = trigger_spell else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: owner_guid,
        target: ObjectGuid::EMPTY,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP
            & !TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id: Some(ctx.spell_id),
        cast_item_guid: None,
    });
}
