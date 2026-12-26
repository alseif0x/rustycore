// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Quest `SpellScript` + `AuraScript` implementations (part 4 of 4):
//! `spell_q13400_illidan_kill_master` through
//! `spell_q14386_call_attack_mastiffs` (`15` `ScriptName`s from
//! `spell_quest.cpp:1370-1895`).

use rand::Rng;
use wow_constants::Race;

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_EXPIRE, QUEST_STATE_CREATURE_TALK_BIT, QUEST_STATE_DESPAWN_BIT,
    QUEST_STATE_QUEST_ACTIVE_BIT, QUEST_STATE_QUEST_INACTIVE_BIT, QUEST_STATE_SET_CREATOR_BIT,
    cast_spell_action, cast_triggered_aura,
};

// `spell_q13400_illidan_kill_master` (`spell_quest.cpp:1370-1373`).
const SPELL_ILLIDAN_KILL_CREDIT: u32 = 61_748;

// `spell_q14100_q14111_make_player_destroy_totems` (`spell_quest.cpp:1397-1400`).
const SPELL_TOTEM_OF_THE_EARTHEN_RING: u32 = 66_747;

// `spell_q10929_fumping` (`spell_quest.cpp:1422-1426`).
const SPELL_SUMMON_SAND_GNOME: u32 = 39_240;
const SPELL_SUMMON_BONE_SLICER: u32 = 39_241;

// `spell_q28813_*` (`spell_quest.cpp:1451-1455`).
const SPELL_RENEWED_LIFE: u32 = 93_097;
const NPC_INJURED_STORMWIND_INFANTRY: u32 = 50_047;
const INJURED_INFANTRY_SEARCH_RANGE: f32 = 5.0;

// `spell_q11306_*` (`spell_quest.cpp:1553-1565`).
const SPELL_SPURTS_AND_SMOKE: u32 = 38_594;
const SPELL_FAILED_MIX_1: u32 = 43_376;
const SPELL_FAILED_MIX_2: u32 = 43_378;
const SPELL_FAILED_MIX_3: u32 = 43_970;
const SPELL_SUCCESSFUL_MIX: u32 = 43_377;
const CREATURE_GENERIC_TRIGGER_LAB: u32 = 24_042;
const LAB_TRIGGER_SEARCH_RANGE: f32 = 100.0;
const TALK_0: i32 = 0;
const TALK_1: i32 = 1;

// `spell_quest_uther_grom_tribute` (`spell_quest.cpp:1803-1815`).
const SPELL_GROMS_TROLL_TRIBUTE: u32 = 24_101;
const SPELL_GROMS_TAUREN_TRIBUTE: u32 = 24_102;
const SPELL_GROMS_UNDEAD_TRIBUTE: u32 = 24_103;
const SPELL_GROMS_ORC_TRIBUTE: u32 = 24_104;
const SPELL_GROMS_BLOODELF_TRIBUTE: u32 = 69_530;
const SPELL_UTHERS_HUMAN_TRIBUTE: u32 = 24_105;
const SPELL_UTHERS_GNOME_TRIBUTE: u32 = 24_106;
const SPELL_UTHERS_DWARF_TRIBUTE: u32 = 24_107;
const SPELL_UTHERS_NIGHTELF_TRIBUTE: u32 = 24_108;
const SPELL_UTHERS_DRAENEI_TRIBUTE: u32 = 69_533;

// `spell_q14386_call_attack_mastiffs` (`spell_quest.cpp:1869-1895`).
const NPC_ATTACK_MASTIFF: u32 = 36_405;
const ATTACK_MASTIFF_DESPAWN_MS: u32 = 1_000;
const ATTACK_MASTIFF_SPAWNS: [(f32, f32, f32, f32); 9] = [
    (-1944.573, 2657.402, 0.994_939, 1.691_919),
    (-2005.65, 2663.526, -2.086_935, 0.594_235_5),
    (-1996.506, 2651.347, -1.011_707, 0.818_535_2),
    (-1972.352, 2640.07, 1.080_288, 1.217_854),
    (-1949.322, 2642.76, 1.242_482, 1.580_74),
    (-1993.94, 2672.535, -2.322_549, 0.576_620_9),
    (-1982.724, 2662.8, -1.773_986, 0.862_805_5),
    (-1973.301, 2655.475, -0.783_104_9, 1.098_415),
    (-1956.509, 2650.655, 1.350_571, 1.441_473),
];

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    register_batch_a(reg);
    register_batch_b(reg);
}

fn register_batch_a(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_q13400_illidan_kill_master",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q13400_illidan_kill_master),
    );
    reg.register_spell_script(
        "spell_q14100_q14111_make_player_destroy_totems",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q14100_q14111_make_player_destroy_totems,
        ),
    );
    reg.register_aura_script(
        "spell_q10929_fumping",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectRemove], handle_q10929_fumping),
    );
    reg.register_spell_script(
        "spell_q28813_get_our_boys_back_dummy",
        SpellScriptHandlerLikeCpp::new(&[Sh::OnCast], handle_q28813_get_our_boys_back_dummy),
    );
    reg.register_spell_script(
        "spell_q28813_set_health_random",
        SpellScriptHandlerLikeCpp::new(&[Sh::OnCast], handle_q28813_set_health_random),
    );
    reg.register_spell_script(
        "spell_q12414_hand_over_reins",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q12414_hand_over_reins),
    );
    reg.register_spell_script(
        "spell_q13665_q13790_bested_trigger",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q13665_q13790_bested_trigger),
    );
    reg.register_spell_script(
        "spell_q11306_mixing_blood",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_q11306_mixing_blood),
    );
}

fn register_batch_b(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_q11306_mixing_vrykul_blood",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q11306_mixing_vrykul_blood),
    );
    reg.register_spell_script(
        "spell_q11306_failed_mix_43376",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_q11306_failed_mix_43376),
    );
    reg.register_spell_script(
        "spell_q11306_failed_mix_43378",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_q11306_failed_mix_43378),
    );
    reg.register_aura_script(
        "spell_quest_taming_the_beast",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_quest_taming_the_beast),
    );
    reg.register_spell_script(
        "spell_quest_portal_with_condition",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_quest_portal_with_condition),
    );
    reg.register_spell_script(
        "spell_quest_uther_grom_tribute",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_quest_uther_grom_tribute),
    );
    reg.register_spell_script(
        "spell_q14386_call_attack_mastiffs",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_q14386_call_attack_mastiffs),
    );
}

/// `61752` - Illidan Kill Credit Master (`spell_quest.cpp:1376-1395`).
fn handle_q13400_illidan_kill_master(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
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
        .or(ctx.original_caster_guid)
        .or_else(|| ctx.target.as_ref().map(|t| t.guid))
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    ctx.cast_triggered(passenger_guid, passenger_guid, SPELL_ILLIDAN_KILL_CREDIT);
}

/// `66744` - Make Player Destroy Totems (`spell_quest.cpp:1403-1420`).
fn handle_q14100_q14111_make_player_destroy_totems(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_player)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_player))
    else {
        return;
    };
    if is_player {
        ctx.cast_triggered(target_guid, target_guid, SPELL_TOTEM_OF_THE_EARTHEN_RING);
    }
}

/// `39238` - Fumping (`spell_quest.cpp:1429-1449`).
fn handle_q10929_fumping(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove
        || ctx.effect_index != 0
        || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE
        || ctx.caster_guid.is_empty()
    {
        return;
    }
    let spell_id = rand::thread_rng().gen_range(SPELL_SUMMON_SAND_GNOME..=SPELL_SUMMON_BONE_SLICER);
    let caster = ctx.caster_guid;
    ctx.push_action(cast_triggered_aura(caster, caster, spell_id));
}

/// `93072` - Get Our Boys Back Dummy (`spell_quest.cpp:1458-1491`).
fn handle_q28813_get_our_boys_back_dummy(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::OnCast {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .filter(|t| {
            t.is_creature
                && t.is_alive
                && !t.guid.is_empty()
                && t.entry == NPC_INJURED_STORMWIND_INFANTRY
                && ctx.caster.distance_3d(t.x, t.y, t.z) <= INJURED_INFANTRY_SEARCH_RANGE
        })
        .map(|t| t.guid)
    else {
        return;
    };
    ctx.state.guid_slot = Some(ctx.caster.guid);
    ctx.state.flag_bits |= QUEST_STATE_SET_CREATOR_BIT;
    ctx.cast_triggered(target_guid, target_guid, SPELL_RENEWED_LIFE);
}

/// Pure helper computing `CountPctFromMaxHealth(roll_3_to_5 * 10)` for
/// `spell_q28813_set_health_random` (`spell_quest.cpp:1504`).
pub(crate) fn compute_random_health_target(max_health: u64, roll_3_to_5: u32) -> u64 {
    let pct = u128::from(roll_3_to_5.clamp(3, 5).saturating_mul(10));
    let val = u128::from(max_health).saturating_mul(pct) / 100;
    u64::try_from(val).unwrap_or(u64::MAX)
}

/// `53034` - Set Health Random (`spell_quest.cpp:1494-1517`).
fn handle_q28813_set_health_random(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::OnCast || ctx.caster.max_health == 0 {
        return;
    }
    let roll = rand::thread_rng().gen_range(3u32..=5u32);
    let target_health = compute_random_health_target(ctx.caster.max_health, roll);
    let delta_i128 = i128::from(target_health) - i128::from(ctx.caster.health);
    let delta = delta_i128.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
    ctx.state.u64_slots[0] = target_health;
    ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
        target: ctx.caster.guid,
        delta,
    });
}

/// `49285` - Hand Over Reins (`spell_quest.cpp:1520-1535`).
fn handle_q12414_hand_over_reins(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let target_info = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| t.vehicle_guid);
    if let Some(target_vehicle_guid) = target_info {
        let vehicle_guid = target_vehicle_guid
            .filter(|g| !g.is_empty())
            .unwrap_or(ctx.caster.guid);
        if !vehicle_guid.is_empty() {
            ctx.push_action(ScriptActionLikeCpp::EjectVehiclePassenger {
                vehicle_guid,
                seat_id: None,
            });
        }
    }
    if ctx.caster.is_creature && !ctx.caster.guid.is_empty() {
        ctx.state.guid_slot = Some(ctx.caster.guid);
        ctx.state.i32_slots[1] = 0;
        ctx.state.flag_bits |= QUEST_STATE_DESPAWN_BIT;
    }
}

/// Among the Champions / The Grand Melee (`spell_quest.cpp:1539-1551`).
fn handle_q13665_q13790_bested_trigger(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(hit_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let effective_target = ctx
        .state
        .guid_slot
        .filter(|g| !g.is_empty())
        .unwrap_or(hit_guid);
    if let Ok(spell_id) = u32::try_from(ctx.effect_value)
        && spell_id != 0
    {
        ctx.cast_triggered(effective_target, effective_target, spell_id);
    }
}

/// `43972` - Mixing Blood (`spell_quest.cpp:1568-1581`).
fn handle_q11306_mixing_blood(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 1 {
        return;
    }
    let Some(trigger_guid) = ctx
        .target
        .as_ref()
        .filter(|t| {
            t.is_creature
                && !t.guid.is_empty()
                && t.entry == CREATURE_GENERIC_TRIGGER_LAB
                && ctx.caster.distance_3d(t.x, t.y, t.z) <= LAB_TRIGGER_SEARCH_RANGE
        })
        .map(|t| t.guid)
    else {
        return;
    };
    ctx.push_action(cast_spell_action(
        trigger_guid,
        trigger_guid,
        SPELL_SPURTS_AND_SMOKE,
        None,
        0,
        None,
        None,
        None,
    ));
}

/// Pure probability table for `spell_q11306_mixing_vrykul_blood`
/// (`spell_quest.cpp:1590-1601`): 30%/30%/30% failure spells, 10% success.
pub(crate) const fn select_mixing_vrykul_blood_spell(chance_0_to_99: u8) -> u32 {
    if chance_0_to_99 < 30 {
        SPELL_FAILED_MIX_1
    } else if chance_0_to_99 < 60 {
        SPELL_FAILED_MIX_2
    } else if chance_0_to_99 < 90 {
        SPELL_FAILED_MIX_3
    } else {
        SPELL_SUCCESSFUL_MIX
    }
}

/// `43375` - Mixing Vrykul Blood (`spell_quest.cpp:1584-1611`).
fn handle_q11306_mixing_vrykul_blood(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    if ctx.caster.guid.is_empty() {
        return;
    }
    let chance = rand::thread_rng().gen_range(0u8..100u8);
    let spell_id = select_mixing_vrykul_blood_spell(chance);
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

fn record_lab_trigger_talk(ctx: &mut SpellScriptCtxLikeCpp<'_>, talk_id: i32) {
    let Some(trigger_guid) = ctx
        .target
        .as_ref()
        .filter(|t| {
            t.is_creature
                && !t.guid.is_empty()
                && t.entry == CREATURE_GENERIC_TRIGGER_LAB
                && ctx.caster.distance_3d(t.x, t.y, t.z) <= LAB_TRIGGER_SEARCH_RANGE
        })
        .map(|t| t.guid)
    else {
        return;
    };
    ctx.state.guid_slot = Some(trigger_guid);
    ctx.state.i32_slots[0] = talk_id;
    ctx.state.flag_bits |= QUEST_STATE_CREATURE_TALK_BIT;
}

/// `43376` - Failed Mix (`spell_quest.cpp:1614-1627`).
fn handle_q11306_failed_mix_43376(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 1 {
        return;
    }
    record_lab_trigger_talk(ctx, TALK_0);
}

/// `43378` - Failed Mix (`spell_quest.cpp:1630-1643`).
fn handle_q11306_failed_mix_43378(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 2 {
        return;
    }
    record_lab_trigger_talk(ctx, TALK_1);
}

/// Exact 18-entry mapping from C++ `spell_quest_taming_the_beast::OnRemove`
/// (`spell_quest.cpp:1665-1761`).
pub(crate) const fn taming_the_beast_final_spell(spell_id: u32) -> Option<u32> {
    match spell_id {
        19_548 => Some(19_597),
        19_674 => Some(19_677),
        19_687 => Some(19_676),
        19_688 => Some(19_678),
        19_689 => Some(19_679),
        19_692 => Some(19_680),
        19_693 => Some(19_684),
        19_694 => Some(19_681),
        19_696 => Some(19_682),
        19_697 => Some(19_683),
        19_699 => Some(19_685),
        19_700 => Some(19_686),
        30_646 => Some(30_647),
        30_653 => Some(30_648),
        30_654 => Some(30_652),
        30_099 => Some(30_100),
        30_102 => Some(30_103),
        30_105 => Some(30_104),
        _ => None,
    }
}

/// Taming the Beast (`spell_quest.cpp:1705-1771`).
fn handle_quest_taming_the_beast(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 1
        || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE
        || ctx.caster_guid.is_empty()
        || !ctx.owner.is_alive
    {
        return;
    }
    if ctx.target.as_ref().is_some_and(|caster| !caster.is_alive) {
        return;
    }
    if let Some(final_spell_id) = taming_the_beast_final_spell(ctx.spell_id) {
        ctx.push_action(cast_triggered_aura(
            ctx.caster_guid,
            ctx.owner.guid,
            final_spell_id,
        ));
    }
}

/// `53099`, `57896`, `58418`, `58420`, `59064`, `59065`, `59439`, `60900`, `60940`
/// (`spell_quest.cpp:1774-1801`).
///
/// Caller/test contract:
/// - `ctx.effect_value`: portal spell ID from `EFFECT_0`.
/// - `ctx.state.i32_slots[0]`: required quest ID from `EFFECT_1` when supplied.
/// - `QUEST_STATE_QUEST_INACTIVE_BIT` / `QUEST_STATE_QUEST_ACTIVE_BIT` control
///   the `IsActiveQuest(questId)` gate.
fn handle_quest_portal_with_condition(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_player)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_player))
    else {
        return;
    };
    if !is_player {
        return;
    }
    let Ok(portal_spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if portal_spell_id == 0 {
        return;
    }
    let flags = ctx.state.flag_bits;
    if (flags & QUEST_STATE_QUEST_INACTIVE_BIT) != 0 {
        return;
    }
    if ctx.state.i32_slots[0] > 0 && (flags & QUEST_STATE_QUEST_ACTIVE_BIT) == 0 {
        return;
    }
    ctx.cast_triggered(target_guid, target_guid, portal_spell_id);
}

/// Exact 10-race mapping from C++ `spell_quest_uther_grom_tribute::HandleScript`
/// (`spell_quest.cpp:1840-1853`).
pub(crate) const fn uther_grom_tribute_spell_for_race(race_id: u8) -> Option<u32> {
    const RACE_HUMAN: u8 = Race::Human as u8;
    const RACE_ORC: u8 = Race::Orc as u8;
    const RACE_DWARF: u8 = Race::Dwarf as u8;
    const RACE_NIGHT_ELF: u8 = Race::NightElf as u8;
    const RACE_UNDEAD: u8 = Race::Undead as u8;
    const RACE_TAUREN: u8 = Race::Tauren as u8;
    const RACE_GNOME: u8 = Race::Gnome as u8;
    const RACE_TROLL: u8 = Race::Troll as u8;
    const RACE_BLOOD_ELF: u8 = Race::BloodElf as u8;
    const RACE_DRAENEI: u8 = Race::Draenei as u8;

    match race_id {
        RACE_TROLL => Some(SPELL_GROMS_TROLL_TRIBUTE),
        RACE_TAUREN => Some(SPELL_GROMS_TAUREN_TRIBUTE),
        RACE_UNDEAD => Some(SPELL_GROMS_UNDEAD_TRIBUTE),
        RACE_ORC => Some(SPELL_GROMS_ORC_TRIBUTE),
        RACE_BLOOD_ELF => Some(SPELL_GROMS_BLOODELF_TRIBUTE),
        RACE_HUMAN => Some(SPELL_UTHERS_HUMAN_TRIBUTE),
        RACE_GNOME => Some(SPELL_UTHERS_GNOME_TRIBUTE),
        RACE_DWARF => Some(SPELL_UTHERS_DWARF_TRIBUTE),
        RACE_NIGHT_ELF => Some(SPELL_UTHERS_NIGHTELF_TRIBUTE),
        RACE_DRAENEI => Some(SPELL_UTHERS_DRAENEI_TRIBUTE),
        _ => None,
    }
}

/// `24194` / `24195` - Uther's Tribute / Grom's Tribute
/// (`spell_quest.cpp:1819-1863`).
fn handle_quest_uther_grom_tribute(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 || !ctx.caster.is_player {
        return;
    }
    if let Some(tribute_spell) = uther_grom_tribute_spell_for_race(ctx.caster.race_id) {
        let caster = ctx.caster.guid;
        ctx.push_action(cast_spell_action(
            caster,
            caster,
            tribute_spell,
            None,
            0,
            None,
            None,
            None,
        ));
    }
}

/// `68682` - Call Attack Mastiffs (`spell_quest.cpp:1875-1895`).
fn handle_q14386_call_attack_mastiffs(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 1 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    let map_id = ctx.caster.map_id;
    for (x, y, z, o) in ATTACK_MASTIFF_SPAWNS {
        ctx.push_action(ScriptActionLikeCpp::SummonCreature {
            summoner: caster_guid,
            entry: NPC_ATTACK_MASTIFF,
            map_id,
            x,
            y,
            z,
            o,
            despawn_ms: ATTACK_MASTIFF_DESPAWN_MS,
        });
    }
}
