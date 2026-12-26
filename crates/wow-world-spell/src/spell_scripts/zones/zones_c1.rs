// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone `SpellScript` + `AuraScript` implementations (Shard C1 of
//! C1..C3): all `6` registrations from `Northrend/zone_grizzly_hills.cpp`, plus
//! `SCRIPT_NAMES_C` (`34` exact names), `register_c`, and shared Shard-C
//! helpers.

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

// C++ `AuraRemoveMode::AURA_REMOVE_BY_DEFAULT` (`SpellAuraDefines.h:66`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;

// `zone_grizzly_hills.cpp:698-701` — `enum ShredderDelivery`.
const NPC_BROKEN_DOWN_SHREDDER: u32 = 27_354;
const SHREDDER_DELIVERY_DESPAWN_BIT: u32 = 1 << 0;

// `zone_grizzly_hills.cpp:722-726` — `enum InfectedWorgenBite`.
const SPELL_WORGENS_CALL: u32 = 53_095;
const INFECTED_WORGEN_BITE_MAX_STACKS: u8 = 3;

// `zone_grizzly_hills.cpp:818-823` — `enum WarheadSpells`.
const SPELL_WARHEAD_Z_CHECK: u32 = 61_678;
const SPELL_WARHEAD_SEEKING_LUMBERSHIP: u32 = 49_331;
const SPELL_WARHEAD_FUSE: u32 = 49_181;

// `zone_grizzly_hills.cpp:847-852` — `enum WarheadDenonate`.
const SPELL_PARACHUTE: u32 = 66_154;
const SPELL_TORPEDO_EXPLOSION: u32 = 49_290;
const NPC_ALLIANCE_LUMBERBOAT_EXPLOSIONS: u32 = 27_689;
const WARHEAD_DETONATE_KNOCKBACK_HORIZ: f32 = 3.0_f32;
const WARHEAD_DETONATE_KNOCKBACK_VERT: f32 = 40.0_f32;
const WARHEAD_EXPLOSION_SCAN_RANGE: f32 = 90.0_f32;

// Runtime state flag bits for `spell_z_check` and `spell_warhead_fuse`.
const Z_CHECK_POS_RECORDED_BIT: u32 = 1 << 0;
const Z_CHECK_DO_ACTION_BIT: u32 = 1 << 1;
const WARHEAD_FUSE_DO_ACTION_BIT: u32 = 1 << 0;

/// All `34` exact `ScriptName` registrations from Shard C of `Northrend/*.cpp`
/// (`zone_grizzly_hills.cpp`, `zone_howling_fjord.cpp`, `zone_icecrown.cpp`,
/// `zone_sholazar_basin.cpp`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_C: &[&str] = &[
    // `zone_grizzly_hills.cpp` (6)
    "spell_shredder_delivery",
    "spell_infected_worgen_bite",
    "spell_z_check",
    "spell_warhead_detonate",
    "spell_vehicle_warhead_fuse",
    "spell_warhead_fuse",
    // `zone_howling_fjord.cpp` (11)
    "spell_fjord_mindless_abomination_ping_master",
    "spell_fjord_mindless_abomination_explosion_fx_master",
    "spell_fjord_rivenwood_captives_not_on_quest",
    "spell_fjord_rivenwood_captives_on_quest",
    "spell_fjord_the_cleansing_shrine_cast",
    "spell_fjord_the_cleansing_cleansing_soul",
    "spell_fjord_the_cleansing_mirror_image_script_effect",
    "spell_fjord_the_cleansing_on_death_cast_on_master",
    "spell_fjord_the_way_to_his_heart_anuniaq_net",
    "spell_fjord_the_way_to_his_heart_reverse_cast",
    "spell_fjord_the_way_to_his_heart_quest_complete",
    // `zone_icecrown.cpp` (7)
    "spell_icecrown_the_ocular_on_death",
    "spell_icecrown_summon_tualiq_proxy",
    "spell_icecrown_pound_drum",
    "spell_icecrown_chum_the_water",
    "spell_icecrown_through_the_eye_the_eye_of_the_lk",
    "spell_icecrown_through_the_eye_kill_credit_to_master",
    "spell_icecrown_summon_freed_crusader",
    // `zone_sholazar_basin.cpp` (10)
    "spell_q12688_detonate_1",
    "spell_q12688_detonate_2",
    "spell_q12620_the_lifewarden_wrath",
    "spell_q12589_shoot_rjr",
    "spell_q12611_deathbolt",
    "spell_sholazar_take_sputum_sample",
    "spell_sholazar_sputum_collected",
    "spell_sholazar_song_of_cleansing",
    "spell_sholazar_lightning_strike",
    "spell_sholazar_flight_to_sholazar",
];

/// Register all `34` Shard-C Northrend Zone `ScriptName` bindings
/// (`zones_c1`..=`zones_c3`) into `reg`.
pub(crate) fn register_c(reg: &mut SpellScriptRegistryLikeCpp) {
    register_grizzly_hills_scripts(reg);
    super::zones_c2::register_c2(reg);
    super::zones_c3::register_c3(reg);
}

fn register_grizzly_hills_scripts(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_shredder_delivery",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_shredder_delivery),
    );
    reg.register_aura_script(
        "spell_infected_worgen_bite",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectApply], handle_infected_worgen_bite),
    );
    reg.register_aura_script(
        "spell_z_check",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::OnEffectApply,
                Ah::OnEffectPeriodic,
                Ah::AfterEffectRemove,
            ],
            handle_z_check,
        ),
    );
    reg.register_spell_script(
        "spell_warhead_detonate",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_warhead_detonate),
    );
    reg.register_spell_script(
        "spell_vehicle_warhead_fuse",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_vehicle_warhead_fuse),
    );
    reg.register_aura_script(
        "spell_warhead_fuse",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectRemove], handle_warhead_fuse),
    );
}

/// Exact C++ `roll_chance_i(int chance)`.
pub(super) fn roll_chance_i32(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    rand::thread_rng().gen_range(0_i32..100_i32) < chance
}

/// Pick one uniform random element from a non-empty `u32` slice.
pub(super) fn pick_random_u32(values: &[u32]) -> u32 {
    values[rand::thread_rng().gen_range(0..values.len())]
}

/// Emit a unit-targeted [`ScriptActionLikeCpp::CastSpell`] from a `SpellScript`
/// hook with explicit `triggered_flags`.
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

/// Build a [`ScriptActionLikeCpp::CastSpell`] action from an `AuraScript` hook.
pub(super) fn aura_cast_action(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    }
}

/// Emit a self-removal [`ScriptActionLikeCpp::RemoveAura`] matching C++
/// `AuraScript::Remove()`.
fn aura_remove_self(ctx: &mut AuraScriptCtxLikeCpp) {
    let target = ctx.owner.guid;
    let spell_id = ctx.spell_id;
    let caster_filter = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target,
        spell_id,
        caster_filter,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `48610` - Shredder Delivery (`zone_grizzly_hills.cpp:703-720`).
fn handle_shredder_delivery(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_creature
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    if ctx.caster.entry == NPC_BROKEN_DOWN_SHREDDER {
        ctx.state.guid_slot = Some(ctx.caster.guid);
        ctx.state.i32_slots[0] = 0;
        ctx.state.flag_bits |= SHREDDER_DELIVERY_DESPAWN_BIT;
    }
}

/// `53094` - Infected Worgen Bite (`zone_grizzly_hills.cpp:729-746`).
fn handle_infected_worgen_bite(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectApply
        || ctx.effect_index != 1
        || !ctx.owner.is_player
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    if ctx.stack_amount == INFECTED_WORGEN_BITE_MAX_STACKS {
        let owner_guid = ctx.owner.guid;
        aura_remove_self(ctx);
        ctx.push_action(aura_cast_action(
            owner_guid,
            owner_guid,
            SPELL_WORGENS_CALL,
            TRIGGERED_FULL_MASK_LIKE_CPP,
        ));
    }
}

/// `61678` - Z Check (`zone_grizzly_hills.cpp:887-917`).
fn handle_z_check(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            let initial_z = ctx.owner.z;
            ctx.with_runtime_state_mut(|st| {
                st.f32_slots[0] = initial_z;
                st.flag_bits &= !Z_CHECK_DO_ACTION_BIT;
                st.flag_bits |= Z_CHECK_POS_RECORDED_BIT;
            });
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            ctx.prevent_default_action();
            let saved_z = get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid)
                .map_or(0.0_f32, |st| st.f32_slots[0]);
            if (saved_z - ctx.owner.z).abs() > f32::EPSILON && ctx.owner.is_creature {
                ctx.with_runtime_state_mut(|st| {
                    st.i32_slots[0] = 0;
                    st.guid_slots[0] = Some(owner_guid);
                    st.flag_bits |= Z_CHECK_DO_ACTION_BIT;
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let _ = cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `49250` - Detonate (`zone_grizzly_hills.cpp:854-884`).
fn handle_warhead_detonate(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some((player_guid, player_vehicle)) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| (t.guid, t.vehicle_guid))
    else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    let vehicle_guid = player_vehicle
        .filter(|g| !g.is_empty())
        .unwrap_or(caster_guid);

    ctx.push_action(ScriptActionLikeCpp::EjectVehiclePassenger {
        vehicle_guid,
        seat_id: None,
    });
    ctx.push_action(ScriptActionLikeCpp::KnockbackOrJump {
        target: player_guid,
        horizontal_speed: WARHEAD_DETONATE_KNOCKBACK_HORIZ,
        vertical_speed: WARHEAD_DETONATE_KNOCKBACK_VERT,
        dest: None,
    });
    ctx.cast_triggered(caster_guid, player_guid, SPELL_PARACHUTE);

    ctx.state.i32_slots[0] = i32::try_from(NPC_ALLIANCE_LUMBERBOAT_EXPLOSIONS).unwrap_or(0);
    ctx.state.f32_slots[0] = WARHEAD_EXPLOSION_SCAN_RANGE;
    let bunnies: Vec<ObjectGuid> = ctx
        .target_list
        .iter()
        .copied()
        .filter(|g| g.is_creature_or_vehicle() && g.entry() == NPC_ALLIANCE_LUMBERBOAT_EXPLOSIONS)
        .collect();
    for bunny_guid in bunnies {
        ctx.cast_triggered(bunny_guid, bunny_guid, SPELL_TORPEDO_EXPLOSION);
    }
}

/// `49107` - Vehicle: Warhead Fuse (`zone_grizzly_hills.cpp:825-845`).
fn handle_vehicle_warhead_fuse(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 1
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, caster_guid, SPELL_WARHEAD_Z_CHECK);
    ctx.cast_triggered(caster_guid, caster_guid, SPELL_WARHEAD_SEEKING_LUMBERSHIP);
    ctx.cast_triggered(caster_guid, caster_guid, SPELL_WARHEAD_FUSE);
}

/// `49181` - Warhead Fuse (`zone_grizzly_hills.cpp:920-933`).
fn handle_warhead_fuse(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let Some(rocket_guid) = ctx
        .owner
        .vehicle_guid
        .filter(|g| !g.is_empty() && g.is_creature_or_vehicle())
    else {
        return;
    };
    ctx.with_runtime_state_mut(|st| {
        st.i32_slots[0] = 0;
        st.guid_slots[0] = Some(rocket_guid);
        st.flag_bits |= WARHEAD_FUSE_DO_ACTION_BIT;
    });
}
