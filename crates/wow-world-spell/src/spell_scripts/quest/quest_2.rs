// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Quest `SpellScript` + `AuraScript` implementations (part 2 of 4):
//! `spell_q13280_13283_jump_jets` through `spell_q13086_cannons_target`
//! (`16` `ScriptName`s from `spell_quest.cpp:578-917`).

use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEFAULT, QUEST_STATE_DESPAWN_BIT, QUEST_STATE_HAS_FLY_AURA_BIT,
    TRIGGERED_IGNORE_CASTER_MOUNTED_OR_ON_VEHICLE, cast_spell_action, unit_has_flying_aura,
};

// `spell_q13280_13283_jump_jets` (`spell_quest.cpp:547`).
const SPELL_JUMP_ROCKET_BLAST: u32 = 4_340;

// `spell_q12066_bunny_kill_credit` (`spell_quest.cpp:595-598`).
const SPELL_BUNNY_CREDIT_BEAM: u32 = 47_390;

// `spell_q12372_*` (`spell_quest.cpp:615-639`).
const SPELL_SUMMON_WYRMREST_DEFENDER: u32 = 49_207;
const NPC_WYRMREST_TEMPLE_CREDIT: u32 = 27_698;

// `spell_q11010_q11102_q11023_*` (`spell_quest.cpp:661-669`).
const SPELL_FLAK_CANNON_TRIGGER: u32 = 40_110;
const SPELL_CHOOSE_LOC: u32 = 40_056;
const SPELL_AGGRO_CHECK: u32 = 40_112;
const NPC_FEL_CANNON2: u32 = 23_082;
const FEL_CANNON_SCAN_RANGE: f32 = 65.0;

// `spell_q12527_zuldrak_rat` (`spell_quest.cpp:763-766`).
const SPELL_SUMMON_GORGED_LURKING_BASILISK: u32 = 50_928;
const ZULDRAK_RAT_DEFAULT_MAX_STACKS: u8 = 5;

// `spell_q12730_quenching_mist` (`spell_quest.cpp:808-811`).
const SPELL_FLICKERING_FLAMES: u32 = 53_504;

// `spell_q13291_q13292_q13239_q13261_*` (`spell_quest.cpp:833-840`).
const SPELL_RIDE_SKYTALON: u32 = 59_319;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    register_batch_a(reg);
    register_batch_b(reg);
}

fn register_batch_a(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_q13280_13283_jump_jets",
        SpellScriptHandlerLikeCpp::new(&[Sh::OnCast], handle_q13280_13283_jump_jets),
    );
    reg.register_spell_script(
        "spell_q12066_bunny_kill_credit",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q12066_bunny_kill_credit),
    );
    reg.register_spell_script(
        "spell_q12372_cast_from_gossip_trigger",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q12372_cast_from_gossip_trigger,
        ),
    );
    reg.register_spell_script(
        "spell_q12372_destabilize_azure_dragonshrine_dummy",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q12372_destabilize_azure_dragonshrine_dummy,
        ),
    );
    reg.register_aura_script(
        "spell_q11010_q11102_q11023_aggro_check_aura",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectPeriodic],
            handle_q11010_q11102_q11023_aggro_check_aura,
        ),
    );
    reg.register_spell_script(
        "spell_q11010_q11102_q11023_aggro_check",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q11010_q11102_q11023_aggro_check,
        ),
    );
    reg.register_aura_script(
        "spell_q11010_q11102_q11023_aggro_burst",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectPeriodic],
            handle_q11010_q11102_q11023_aggro_burst,
        ),
    );
    reg.register_spell_script(
        "spell_q11010_q11102_q11023_choose_loc",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_q11010_q11102_q11023_choose_loc),
    );
}

fn register_batch_b(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_q11010_q11102_q11023_q11008_check_fly_mount",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::CheckCast],
            handle_q11010_q11102_q11023_q11008_check_fly_mount,
        ),
    );
    reg.register_spell_script(
        "spell_q12527_zuldrak_rat",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q12527_zuldrak_rat),
    );
    reg.register_spell_script(
        "spell_q12661_q12669_q12676_q12677_q12713_summon_stefan",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::DestinationTargetSelect],
            handle_summon_dest_z_offset_20,
        ),
    );
    reg.register_aura_script(
        "spell_q12730_quenching_mist",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_q12730_quenching_mist),
    );
    reg.register_spell_script(
        "spell_q13291_q13292_q13239_q13261_frostbrood_skytalon_grab_decoy",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q13291_frostbrood_skytalon_grab_decoy,
        ),
    );
    reg.register_spell_script(
        "spell_q13291_q13292_q13239_q13261_armored_decoy_summon_skytalon",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::DestinationTargetSelect],
            handle_summon_dest_z_offset_20,
        ),
    );
    reg.register_spell_script(
        "spell_q12847_summon_soul_moveto_bunny",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::DestinationTargetSelect],
            handle_q12847_summon_soul_moveto_bunny,
        ),
    );
    reg.register_spell_script(
        "spell_q13086_cannons_target",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_q13086_cannons_target),
    );
}

/// `4336` - Jump Jets (`spell_quest.cpp:579-593`).
fn handle_q13280_13283_jump_jets(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnCast {
        return;
    }
    let caster_is_vehicle = ctx.caster.guid.is_vehicle() || ctx.caster.vehicle_guid.is_some();
    if !caster_is_vehicle {
        return;
    }
    let rocket_bunny = ctx
        .state
        .guid_slot
        .or_else(|| ctx.target.as_ref().map(|t| t.guid))
        .filter(|g| !g.is_empty());
    if let Some(bunny_guid) = rocket_bunny {
        ctx.cast_triggered(bunny_guid, bunny_guid, SPELL_JUMP_ROCKET_BLAST);
    }
}

/// `50546` - The Focus on the Beach: Ley Line Focus Control Ring Effect
/// (`spell_quest.cpp:601-613`).
fn handle_q12066_bunny_kill_credit(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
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
    if is_creature {
        ctx.push_action(cast_spell_action(
            target_guid,
            ctx.caster.guid,
            SPELL_BUNNY_CREDIT_BEAM,
            None,
            0,
            None,
            None,
            None,
        ));
    }
}

/// `49213` - Defending Wyrmrest Temple: Character Script Cast From Gossip
/// (`spell_quest.cpp:621-632`).
fn handle_q12372_cast_from_gossip_trigger(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, caster_guid, SPELL_SUMMON_WYRMREST_DEFENDER);
}

/// `49370` - Wyrmrest Defender: Destabilize Azure Dragonshrine Effect
/// (`spell_quest.cpp:642-658`).
fn handle_q12372_destabilize_azure_dragonshrine_dummy(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let hit_is_creature = ctx
        .target
        .as_ref()
        .is_some_and(|t| t.is_creature && !t.guid.is_empty());
    if !hit_is_creature {
        return;
    }
    let Some(orig_caster) = ctx.original_caster_guid.filter(|g| !g.is_empty()) else {
        return;
    };
    let orig_is_vehicle = orig_caster.is_vehicle() || ctx.caster.vehicle_guid == Some(orig_caster);
    if !orig_is_vehicle {
        return;
    }
    let seat0_player = ctx
        .state
        .guid_slot
        .filter(ObjectGuid::is_player)
        .or_else(|| {
            (ctx.caster.is_player && ctx.caster.vehicle_guid == Some(orig_caster))
                .then_some(ctx.caster.guid)
        });
    if let Some(player_guid) = seat0_player {
        ctx.push_action(ScriptActionLikeCpp::KillCredit {
            player: player_guid,
            creature_entry: NPC_WYRMREST_TEMPLE_CREDIT,
        });
    }
}

/// `40113` - Knockdown Fel Cannon: The Aggro Check Aura (`spell_quest.cpp:672-685`).
fn handle_q11010_q11102_q11023_aggro_check_aura(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    if !ctx.owner.guid.is_empty() {
        let owner = ctx.owner.guid;
        ctx.push_action(cast_spell_action(
            owner,
            owner,
            SPELL_AGGRO_CHECK,
            None,
            0,
            None,
            None,
            None,
        ));
    }
}

/// `40112` - Knockdown Fel Cannon: The Aggro Check (`spell_quest.cpp:688-702`).
fn handle_q11010_q11102_q11023_aggro_check(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let flags = ctx.state.flag_bits;
    let Some((target_guid, is_player, is_flying)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_player, unit_has_flying_aura(t, flags)))
    else {
        return;
    };
    if is_player && is_flying {
        ctx.push_action(cast_spell_action(
            target_guid,
            target_guid,
            SPELL_FLAK_CANNON_TRIGGER,
            None,
            TRIGGERED_IGNORE_CASTER_MOUNTED_OR_ON_VEHICLE,
            None,
            None,
            None,
        ));
    }
}

/// `40119` - Knockdown Fel Cannon: The Aggro Burst (`spell_quest.cpp:705-718`).
fn handle_q11010_q11102_q11023_aggro_burst(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    if !ctx.owner.guid.is_empty() {
        let owner = ctx.owner.guid;
        ctx.push_action(cast_spell_action(
            owner,
            owner,
            SPELL_CHOOSE_LOC,
            None,
            0,
            None,
            None,
            None,
        ));
    }
}

/// `40056` - Knockdown Fel Cannon: Choose Loc (`spell_quest.cpp:721-742`).
fn handle_q11010_q11102_q11023_choose_loc(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let flags = ctx.state.flag_bits;
    let summon_pos = if let Some(target) = ctx.target.as_ref() {
        let in_range =
            ctx.caster.distance_3d(target.x, target.y, target.z) <= FEL_CANNON_SCAN_RANGE;
        (target.is_player
            && !target.guid.is_empty()
            && in_range
            && unit_has_flying_aura(target, flags))
        .then_some((target.map_id, target.x, target.y, target.z))
    } else {
        ctx.hit_dest
            .or(ctx.expl_dest)
            .filter(|&(x, y, z)| {
                (flags & QUEST_STATE_HAS_FLY_AURA_BIT) != 0
                    && ctx.caster.distance_3d(x, y, z) <= FEL_CANNON_SCAN_RANGE
            })
            .map(|(x, y, z)| (ctx.caster.map_id, x, y, z))
    };

    if let Some((map_id, x, y, z)) = summon_pos {
        ctx.push_action(ScriptActionLikeCpp::SummonCreature {
            summoner: ctx.caster.guid,
            entry: NPC_FEL_CANNON2,
            map_id,
            x,
            y,
            z,
            o: 0.0,
            despawn_ms: 0,
        });
    }
}

/// `39844` / `40160` - Skyguard Blasting Charge / Throw Bomb
/// (`spell_quest.cpp:746-761`).
fn handle_q11010_q11102_q11023_q11008_check_fly_mount(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    if !unit_has_flying_aura(&ctx.caster, ctx.state.flag_bits) {
        ctx.reject_cast(SpellCastResult::CantDoThatRightNow as u8);
    }
}

/// `50894` - Zul'Drak Rat (`spell_quest.cpp:769-790`).
fn handle_q12527_zuldrak_rat(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let required_stacks = u8::try_from(ctx.state.i32_slots[0])
        .ok()
        .filter(|&v| v > 0)
        .unwrap_or(ZULDRAK_RAT_DEFAULT_MAX_STACKS);
    let spell_id = ctx.spell_id;
    let Some((target_guid, is_creature, stacks)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_creature, t.aura_stacks(spell_id)))
    else {
        return;
    };
    if stacks >= required_stacks {
        ctx.cast_triggered(
            target_guid,
            ObjectGuid::EMPTY,
            SPELL_SUMMON_GORGED_LURKING_BASILISK,
        );
        if is_creature {
            ctx.state.guid_slot = Some(target_guid);
            ctx.state.i32_slots[1] = 0;
            ctx.state.flag_bits |= QUEST_STATE_DESPAWN_BIT;
        }
    }
}

/// `55368` (Summon Stefan, `spell_quest.cpp:793-806`) and `59303` (Summon Frost
/// Wyrm, `spell_quest.cpp:866-879`): offsets `EFFECT_0` destination by `+20.0` Z.
fn handle_summon_dest_z_offset_20(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::DestinationTargetSelect || ctx.effect_index != 0 {
        return;
    }
    let (x, y, z) =
        ctx.hit_dest
            .or(ctx.expl_dest)
            .unwrap_or((ctx.caster.x, ctx.caster.y, ctx.caster.z));
    ctx.hit_dest = Some((x, y, z + 20.0));
}

/// `53350` - Quenching Mist (`spell_quest.cpp:814-830`).
fn handle_q12730_quenching_mist(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    if !ctx.owner.guid.is_empty() {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: ctx.owner.guid,
            spell_id: SPELL_FLICKERING_FLAMES,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// `59318` - Grab Fake Soldier (`spell_quest.cpp:843-863`).
fn handle_q13291_frostbrood_skytalon_grab_decoy(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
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
    if is_creature {
        ctx.cast_triggered(target_guid, ctx.caster.guid, SPELL_RIDE_SKYTALON);
    }
}

/// `12601` - Second Chances: Summon Landgren's Soul Moveto Target Bunny
/// (`spell_quest.cpp:882-895`).
fn handle_q12847_summon_soul_moveto_bunny(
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
    ctx.hit_dest = Some((x, y, z + 2.5));
}

/// `57385` / `57412` - Argent Cannon / Reckoning Bomb (`spell_quest.cpp:899-917`).
fn handle_q13086_cannons_target(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let Some(dest) = ctx.expl_dest else {
        return;
    };
    let Ok(trigger_spell) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if trigger_spell == 0 {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: ctx.caster.guid,
        target: ObjectGuid::EMPTY,
        spell_id: trigger_spell,
        dest: Some(dest),
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: ctx.original_caster_guid,
        triggering_aura_spell_id: None,
        cast_item_guid: ctx.cast_item_guid,
    });
}
