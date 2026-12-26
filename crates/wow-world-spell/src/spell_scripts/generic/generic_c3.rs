// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Generic `SpellScript` + `AuraScript` implementations (Shard C3:
//! `spell_generic.cpp` lines 4748–5361, 22 `ScriptName` registrations from
//! `spell_summon_battle_pet` through `spell_gen_random_aggro_taunt`, including
//! all 6 `spell_gen_bloodlust` `WithArgs` bindings and
//! `spell_gen_spirit_heal_channel` via
//! `DelayedScriptEventLikeCpp::RecastSpiritHealChannel`).

use rand::Rng;
use wow_core::ObjectGuid;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp, get_aura_script_state_like_cpp,
};
use crate::spell_scripts::delayed_events::DelayedScriptEventLikeCpp;
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::generic_c1::{AURA_REMOVE_BY_EXPIRE, calculate_pct_i32};

// C++ `BattlePets::SPELL_REVIVE_BATTLE_PETS` (`BattlePetMgr.h:37`).
const SPELL_REVIVE_BATTLE_PETS: u32 = 125_439;

// C++ `enum AncestralCallSpells` (`spell_generic.cpp:4866-4872`).
const SPELL_RICTUS_OF_THE_LAUGHING_SKULL: u32 = 274_739;
const SPELL_ZEAL_OF_THE_BURNING_BLADE: u32 = 274_740;
const SPELL_FEROCITY_OF_THE_FROSTWOLF: u32 = 274_741;
const SPELL_MIGHT_OF_THE_BLACKROCK: u32 = 274_742;
const ANCESTRAL_CALL_BUFFS: [u32; 4] = [
    SPELL_RICTUS_OF_THE_LAUGHING_SKULL,
    SPELL_ZEAL_OF_THE_BURNING_BLADE,
    SPELL_FEROCITY_OF_THE_FROSTWOLF,
    SPELL_MIGHT_OF_THE_BLACKROCK,
];

// C++ `enum SkinningLearningSpell` (`spell_generic.cpp:4963-4976`) & `SharedDefines.h`.
const SPELL_OUTLAND_SKINNING: u32 = 265_858;
const SPELL_NORTHREND_SKINNING: u32 = 265_860;
const SPELL_CATACLYSM_SKINNING: u32 = 265_862;
const SPELL_PANDARIA_SKINNING: u32 = 265_864;
const SPELL_DRAENOR_SKINNING: u32 = 265_866;
const SPELL_KUL_TIRAN_SKINNING: u32 = 265_870;
const SPELL_ZANDALARI_SKINNING: u32 = 265_872;
const SPELL_SHADOWLANDS_SKINNING: u32 = 308_570;
const SPELL_DRAGON_ISLES_SKINNING: u32 = 366_263;

const SKILL_KUL_TIRAN_SKINNING: u32 = 2_557;
const SKILL_DRAENOR_SKINNING: u32 = 2_559;
const SKILL_PANDARIA_SKINNING: u32 = 2_560;
const SKILL_CATACLYSM_SKINNING: u32 = 2_561;
const SKILL_NORTHREND_SKINNING: u32 = 2_562;
const SKILL_OUTLAND_SKINNING: u32 = 2_563;
const SKILL_SHADOWLANDS_SKINNING: u32 = 2_762;
const SKILL_DRAGON_ISLES_SKINNING: u32 = 2_834;

// C++ `enum BloodlustExhaustionSpell` (`spell_generic.cpp:5043-5050`).
const SPELL_SHAMAN_SATED: u32 = 57_724;
const SPELL_SHAMAN_EXHAUSTION: u32 = 57_723;
const SPELL_MAGE_TEMPORAL_DISPLACEMENT: u32 = 80_354;
const SPELL_HUNTER_FATIGUED: u32 = 264_689;
const SPELL_EVOKER_EXHAUSTION: u32 = 390_435;

// C++ Spirit Heal & Waiting to Resurrect (`spell_generic.cpp:5113-5215`, `Battleground.h:99`).
const SPELL_WAITING_TO_RESURRECT: u32 = 2_584;
const SPELL_SPIRIT_HEAL_CHANNEL_AOE: u32 = 22_011;
const SPELL_SPIRIT_HEAL_EFFECT: u32 = 156_763;
const SPIRIT_HEAL_RECAST_DELAY_MS: u32 = 1_000;

// C++ `enum MajorHealingCooldownSpell` (`spell_generic.cpp:5217-5228`).
const SPELL_DRUID_TRANQUILITY: u32 = 740;
const SPELL_DRUID_TRANQUILITY_HEAL: u32 = 157_982;
const SPELL_PRIEST_DIVINE_HYMN: u32 = 64_843;
const SPELL_PRIEST_DIVINE_HYMN_HEAL: u32 = 64_844;
const SPELL_PRIEST_LUMINOUS_BARRIER: u32 = 271_466;
const SPELL_SHAMAN_HEALING_TIDE_TOTEM: u32 = 108_280;
const SPELL_SHAMAN_HEALING_TIDE_TOTEM_HEAL: u32 = 114_942;
const SPELL_MONK_REVIVAL: u32 = 115_310;
const SPELL_EVOKER_REWIND: u32 = 363_534;
const DEFAULT_MAJOR_HEALING_NON_RAID_PCT: i32 = 100;
const MAJOR_HEALING_RAID_SUPPRESSED_BIT: u32 = 1 << 0;

/// Register all 22 Generic Shard C3 `ScriptName` bindings into `reg`.
pub(super) fn register_c3(reg: &mut SpellScriptRegistryLikeCpp) {
    register_c3_utility(reg);
    register_c3_bloodlust_and_healing(reg);
}

fn register_c3_utility(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_summon_battle_pet",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_summon_battle_pet),
    );
    reg.register_aura_script(
        "spell_gen_trainer_heal_cooldown",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectApply], handle_trainer_heal_cooldown),
    );
    reg.register_spell_script(
        "spell_gen_anchor_here",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_anchor_here),
    );
    reg.register_aura_script(
        "spell_gen_mount_check_aura",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_mount_check_aura),
    );
    reg.register_spell_script(
        "spell_gen_ancestral_call",
        SpellScriptHandlerLikeCpp::new(&[Sh::OnCast], handle_ancestral_call),
    );
    reg.register_spell_script(
        "spell_gen_eject_passengers_3_8",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_eject_passengers_3_8),
    );
    reg.register_spell_script(
        "spell_gen_reverse_cast_target_to_caster_triggered",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_reverse_cast_target_to_caster_triggered,
        ),
    );
    reg.register_spell_script(
        "spell_gen_despawn_all_summons_owned_by_caster",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_despawn_all_summons_owned_by_caster,
        ),
    );
    reg.register_spell_script(
        "spell_gen_skinning",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_skinning),
    );
}

fn register_c3_bloodlust_and_healing(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    let bloodlust_handler = SpellScriptHandlerLikeCpp::new(
        &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
        handle_bloodlust,
    );
    for (name, debuff_id) in [
        ("spell_sha_bloodlust", SPELL_SHAMAN_SATED),
        ("spell_sha_heroism", SPELL_SHAMAN_EXHAUSTION),
        ("spell_mage_time_warp", SPELL_MAGE_TEMPORAL_DISPLACEMENT),
        ("spell_hun_primal_rage", SPELL_HUNTER_FATIGUED),
        ("spell_evo_fury_of_the_aspects", SPELL_EVOKER_EXHAUSTION),
        ("spell_item_bloodlust_drums", SPELL_SHAMAN_EXHAUSTION),
    ] {
        reg.register_spell_script_with_args(
            name,
            bloodlust_handler,
            ScriptArgsLikeCpp::SpellId(debuff_id),
        );
    }

    reg.register_spell_script(
        "spell_gen_spirit_heal_aoe",
        SpellScriptHandlerLikeCpp::new(&[Sh::ObjectAreaTargetSelect], handle_spirit_heal_aoe),
    );
    reg.register_aura_script(
        "spell_gen_spirit_heal_personal",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_spirit_heal_personal),
    );
    reg.register_aura_script(
        "spell_gen_spirit_heal_channel",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_spirit_heal_channel),
    );
    reg.register_aura_script(
        "spell_gen_waiting_to_resurrect",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_waiting_to_resurrect),
    );
    reg.register_spell_script(
        "spell_gen_major_healing_cooldown_modifier",
        SpellScriptHandlerLikeCpp::new(&[Sh::CalcHealing], handle_major_healing_cooldown_modifier),
    );
    reg.register_aura_script(
        "spell_gen_major_healing_cooldown_modifier_aura",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoEffectCalcDamageAndHealing],
            handle_major_healing_cooldown_modifier_aura,
        ),
    );
    reg.register_spell_script(
        "spell_gen_random_aggro_taunt",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_random_aggro_taunt,
        ),
    );
}

/// `118301` — Summon Battle Pet (`spell_summon_battle_pet`, `spell_generic.cpp:4748-4772`).
fn handle_summon_battle_pet(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let Ok(creature_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if creature_id == 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let (x, y, z) =
        ctx.hit_dest
            .or(ctx.expl_dest)
            .unwrap_or((ctx.caster.x, ctx.caster.y, ctx.caster.z));
    ctx.state.i32_slots[0] = ctx.effect_value;
    ctx.state.flag_bits |= 1;
    ctx.push_action(ScriptActionLikeCpp::SummonCreature {
        summoner: ctx.caster.guid,
        entry: creature_id,
        map_id: ctx.caster.map_id,
        x,
        y,
        z,
        o: ctx.caster.o,
        despawn_ms: 0,
    });
}

/// `132334` — Trainer Heal Cooldown (`spell_gen_trainer_heal_cooldown`,
/// `spell_generic.cpp:4774-4812`).
fn handle_trainer_heal_cooldown(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectApply || ctx.effect_index != 0 || !ctx.owner.is_player {
        return;
    }
    let expected_cooldown_ms = if ctx.max_duration_ms > 0 {
        ctx.max_duration_ms
    } else {
        ctx.duration_ms
    };
    if expected_cooldown_ms <= 0 {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::ModifyCooldown {
        target: ctx.owner.guid,
        spell_id: SPELL_REVIVE_BATTLE_PETS,
        delta_ms: expected_cooldown_ms,
    });
}

/// `45313` — Anchor Here (`spell_gen_anchor_here`, `spell_generic.cpp:4814-4827`).
fn handle_anchor_here(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((creature_guid, x, y)) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && !t.guid.is_empty())
        .map(|t| (t.guid, t.x, t.y))
    else {
        return;
    };
    ctx.state.guid_slot = Some(creature_guid);
    ctx.state.f32_slots[0] = x;
    ctx.state.f32_slots[1] = y;
    ctx.state.flag_bits |= 1;
}

/// `147066` — Generic Mount Check Aura (`spell_gen_mount_check_aura`,
/// `spell_generic.cpp:4829-4864`).
fn handle_mount_check_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic
        || ctx.effect_index != 0
        || !ctx.owner.is_creature
    {
        return;
    }
    let Some(summoner) = ctx.target.as_ref().filter(|t| t.is_player) else {
        return;
    };
    let summoner_mounted =
        ctx.amount > 0 || summoner.vehicle_guid.is_some() || summoner.shapeshift_form != 0;
    let flying_override = ctx.charges > 0;
    let desired_display_id = if summoner_mounted && (!summoner.is_in_combat || flying_override) {
        ctx.amount.max(0)
    } else {
        0
    };
    ctx.with_runtime_state_mut(|st| {
        if st.i32_slots[0] != desired_display_id {
            st.i32_slots[0] = desired_display_id;
            st.flag_bits |= 1;
        }
    });
}

/// `274738` — Ancestral Call (`spell_gen_ancestral_call`, `spell_generic.cpp:4866-4902`).
fn handle_ancestral_call(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnCast || ctx.caster.guid.is_empty() {
        return;
    }
    let idx = rand::thread_rng().gen_range(0..ANCESTRAL_CALL_BUFFS.len());
    let buff_spell = ANCESTRAL_CALL_BUFFS[idx];
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, buff_spell);
}

/// `83477` — Eject Passengers 3-8 (`spell_gen_eject_passengers_3_8`,
/// `spell_generic.cpp:4904-4924`).
fn handle_eject_passengers_3_8(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(vehicle_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    for seat_id in 2_i8..8_i8 {
        ctx.push_action(ScriptActionLikeCpp::EjectVehiclePassenger {
            vehicle_guid,
            seat_id: Some(seat_id),
        });
    }
}

/// `83781` — Reverse Cast Ride Vehicle (`spell_gen_reverse_cast_target_to_caster_triggered`,
/// `spell_generic.cpp:4926-4938`).
fn handle_reverse_cast_target_to_caster_triggered(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Ok(trigger_spell) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if trigger_spell == 0 || ctx.caster.guid.is_empty() {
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
    ctx.cast_triggered(target_guid, caster, trigger_spell);
}

/// `84065` / `83935` / `160938` — Despawn All Summons
/// (`spell_gen_despawn_all_summons_owned_by_caster`, `spell_generic.cpp:4940-4961`).
fn handle_despawn_all_summons_owned_by_caster(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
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
    let owned_by_caster = match ctx.original_caster_guid {
        Some(owner) => owner == ctx.caster.guid,
        None => ctx.caster.pet_guid == Some(creature_guid),
    };
    if owned_by_caster {
        ctx.state.guid_slot = Some(creature_guid);
        ctx.state.flag_bits |= 1;
    }
}

const fn skinning_learning_spell_for_skill(skill_id: u32, team_is_horde: bool) -> Option<u32> {
    match skill_id {
        SKILL_OUTLAND_SKINNING => Some(SPELL_OUTLAND_SKINNING),
        SKILL_NORTHREND_SKINNING => Some(SPELL_NORTHREND_SKINNING),
        SKILL_CATACLYSM_SKINNING => Some(SPELL_CATACLYSM_SKINNING),
        SKILL_PANDARIA_SKINNING => Some(SPELL_PANDARIA_SKINNING),
        SKILL_DRAENOR_SKINNING => Some(SPELL_DRAENOR_SKINNING),
        SKILL_KUL_TIRAN_SKINNING => Some(if team_is_horde {
            SPELL_ZANDALARI_SKINNING
        } else {
            SPELL_KUL_TIRAN_SKINNING
        }),
        SKILL_SHADOWLANDS_SKINNING => Some(SPELL_SHADOWLANDS_SKINNING),
        SKILL_DRAGON_ISLES_SKINNING => Some(SPELL_DRAGON_ISLES_SKINNING),
        // Classic (2564, trainer only) and Legion (2558, quest only) return None.
        _ => None,
    }
}

/// `8613` — Skinning (`spell_gen_skinning`, `spell_generic.cpp:4963-5041`).
fn handle_skinning(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
        || ctx.target.is_none()
    {
        return;
    }
    let Ok(skinning_skill) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if skinning_skill == 0 {
        return;
    }
    let Some(learn_spell) =
        skinning_learning_spell_for_skill(skinning_skill, ctx.caster.team_is_horde)
    else {
        return;
    };
    if ctx.caster.has_known_spell(learn_spell) || ctx.caster.has_known_spell(skinning_skill) {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, ObjectGuid::EMPTY, learn_spell);
}

fn has_bloodlust_exhaustion(unit: &UnitScriptSnapshotLikeCpp) -> bool {
    unit.has_aura(SPELL_SHAMAN_SATED)
        || unit.has_aura(SPELL_SHAMAN_EXHAUSTION)
        || unit.has_aura(SPELL_MAGE_TEMPORAL_DISPLACEMENT)
        || unit.has_aura(SPELL_HUNTER_FATIGUED)
        || unit.has_aura(SPELL_EVOKER_EXHAUSTION)
}

/// Bloodlust / Heroism / Time Warp / Primal Rage / Fury of the Aspects / Drums
/// (`spell_gen_bloodlust`, `spell_generic.cpp:5043-5111`).
fn handle_bloodlust(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            if ctx.effect_index > 1 {
                return;
            }
            ctx.target_list.retain(|g| g.is_unit());
            if has_bloodlust_exhaustion(&ctx.caster) {
                let caster_guid = ctx.caster.guid;
                ctx.target_list.retain(|&g| g != caster_guid);
            }
            let exhausted_target = ctx
                .target
                .as_ref()
                .filter(|t| has_bloodlust_exhaustion(t))
                .map(|t| t.guid);
            if let Some(excluded) = exhausted_target {
                ctx.target_list.retain(|&g| g != excluded);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != 0 {
                return;
            }
            let Some((target_guid, is_exhausted)) = ctx
                .target
                .as_ref()
                .map(|t| (t.guid, has_bloodlust_exhaustion(t)))
            else {
                return;
            };
            if target_guid.is_empty() {
                return;
            }
            if is_exhausted {
                ctx.prevent_hit_aura();
                return;
            }
            let Some(exhaustion_spell) = ctx.args.spell_id() else {
                return;
            };
            ctx.cast_triggered(target_guid, target_guid, exhaustion_spell);
        }
        _ => {}
    }
}

fn assigned_area_spirit_healer(player_guid: ObjectGuid) -> Option<ObjectGuid> {
    get_aura_script_state_like_cpp(player_guid, SPELL_WAITING_TO_RESURRECT, ObjectGuid::EMPTY)
        .and_then(|st| st.guid_slots[0])
}

/// `22012` — Spirit Heal AoE (`spell_gen_spirit_heal_aoe`, `spell_generic.cpp:5113-5133`).
fn handle_spirit_heal_aoe(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    let caster = ctx.caster.guid;
    if caster.is_empty() {
        ctx.target_list.clear();
        return;
    }
    ctx.target_list
        .retain(|&g| g.is_player() && assigned_area_spirit_healer(g) == Some(caster));
}

/// `156758` — Spirit Heal Personal (`spell_gen_spirit_heal_personal`,
/// `spell_generic.cpp:5135-5162`).
fn handle_spirit_heal_personal(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 0
        || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE
        || !ctx.owner.is_player
        || ctx.caster_guid.is_empty()
    {
        return;
    }
    let can_accept = match assigned_area_spirit_healer(ctx.owner.guid) {
        Some(assigned) => assigned == ctx.caster_guid,
        None => !ctx.owner.is_alive && ctx.owner.has_aura(SPELL_WAITING_TO_RESURRECT),
    };
    if !can_accept {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: ctx.caster_guid,
        target: ctx.owner.guid,
        spell_id: SPELL_SPIRIT_HEAL_EFFECT,
        dest: None,
        triggered_flags: 0,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id: Some(ctx.spell_id),
        cast_item_guid: None,
    });
}

/// `22011` — Spirit Heal Channel (`spell_gen_spirit_heal_channel`,
/// `spell_generic.cpp:5164-5197`), scheduling
/// `DelayedScriptEventLikeCpp::RecastSpiritHealChannel` at `1s` offset.
fn handle_spirit_heal_channel(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 0
        || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let owner_guid = ctx.owner.guid;
    ctx.push_action(ScriptActionLikeCpp::ScheduleDelayedEvent {
        owner_guid,
        delay_ms: SPIRIT_HEAL_RECAST_DELAY_MS,
        event: DelayedScriptEventLikeCpp::RecastSpiritHealChannel {
            caster_guid: owner_guid,
            spell_id: SPELL_SPIRIT_HEAL_CHANNEL_AOE,
        },
    });
}

/// `2584` — Waiting to Resurrect (`spell_gen_waiting_to_resurrect`,
/// `spell_generic.cpp:5199-5215`).
fn handle_waiting_to_resurrect(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 0
        || !ctx.owner.is_player
    {
        return;
    }
    cleanup_aura_state_like_cpp(
        ctx.owner.guid,
        SPELL_WAITING_TO_RESURRECT,
        ObjectGuid::EMPTY,
    );
}

const fn major_healing_bonus_spell(spell_id: u32) -> Option<u32> {
    match spell_id {
        SPELL_DRUID_TRANQUILITY_HEAL => Some(SPELL_DRUID_TRANQUILITY),
        SPELL_PRIEST_DIVINE_HYMN_HEAL => Some(SPELL_PRIEST_DIVINE_HYMN),
        SPELL_PRIEST_LUMINOUS_BARRIER => Some(SPELL_PRIEST_LUMINOUS_BARRIER),
        SPELL_SHAMAN_HEALING_TIDE_TOTEM_HEAL => Some(SPELL_SHAMAN_HEALING_TIDE_TOTEM),
        SPELL_MONK_REVIVAL => Some(SPELL_MONK_REVIVAL),
        SPELL_EVOKER_REWIND => Some(SPELL_EVOKER_REWIND),
        _ => None,
    }
}

fn major_healing_bonus_pct(caster: &UnitScriptSnapshotLikeCpp, spell_id: u32) -> i32 {
    let Some(bonus_spell) = major_healing_bonus_spell(spell_id) else {
        return 0;
    };
    if let Some(st) = get_aura_script_state_like_cpp(caster.guid, bonus_spell, caster.guid) {
        if (st.flag_bits & MAJOR_HEALING_RAID_SUPPRESSED_BIT) != 0 {
            return 0;
        }
        if st.i32_slots[0] > 0 {
            return st.i32_slots[0];
        }
    }
    DEFAULT_MAJOR_HEALING_NON_RAID_PCT
}

/// `157982` / `64844` / `114942` / `115310` — Major Healing Cooldown Modifier
/// (`spell_gen_major_healing_cooldown_modifier`, `spell_generic.cpp:5279-5305`).
fn handle_major_healing_cooldown_modifier(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::CalcHealing || ctx.hit_heal <= 0 {
        return;
    }
    if (ctx.state.flag_bits & MAJOR_HEALING_RAID_SUPPRESSED_BIT) != 0 {
        return;
    }
    let pct = major_healing_bonus_pct(&ctx.caster, ctx.spell_id);
    if pct != 0 {
        let bonus = calculate_pct_i32(ctx.hit_heal, pct);
        ctx.hit_heal = ctx.hit_heal.saturating_add(bonus);
    }
}

/// `157982` / `271466` / `363534` — Major Healing Cooldown Modifier Aura
/// (`spell_gen_major_healing_cooldown_modifier_aura`, `spell_generic.cpp:5307-5332`).
fn handle_major_healing_cooldown_modifier_aura(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcDamageAndHealing
        || ctx.caster_guid.is_empty()
        || ctx.amount <= 0
    {
        return;
    }
    let caster_snap = if ctx.caster_guid == ctx.owner.guid {
        &ctx.owner
    } else {
        ctx.target.as_ref().unwrap_or(&ctx.owner)
    };
    let pct = major_healing_bonus_pct(caster_snap, ctx.spell_id);
    if pct != 0 {
        let bonus = calculate_pct_i32(ctx.amount, pct);
        ctx.damage_bonus = ctx.damage_bonus.saturating_add(bonus);
    }
}

/// `50230` — Random Aggro (Taunt) (`spell_gen_random_aggro_taunt`,
/// `spell_generic.cpp:5334-5360`).
fn handle_random_aggro_taunt(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            if ctx.effect_index != 0 || ctx.target_list.len() <= 1 {
                return;
            }
            let idx = rand::thread_rng().gen_range(0..ctx.target_list.len());
            let chosen = ctx.target_list[idx];
            ctx.target_list.clear();
            ctx.target_list.push(chosen);
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != 0 || ctx.caster.guid.is_empty() {
                return;
            }
            let Ok(taunt_spell) = u32::try_from(ctx.effect_value) else {
                return;
            };
            if taunt_spell == 0 {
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
            ctx.cast_triggered(target_guid, caster, taunt_spell);
        }
        _ => {}
    }
}
