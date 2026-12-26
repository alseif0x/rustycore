// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Event `SpellScript` + `AuraScript` implementations (Shard A3 of A1..A3):
//! all `9` `Events/love_is_in_the_air.cpp` scripts and `1`
//! `Events/lunar_festival.cpp` script (`10` total).

use rand::Rng;
use wow_constants::UnitStandStateType;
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

use super::events_a1::{
    AURA_REMOVE_BY_DEFAULT, AURA_REMOVE_BY_EXPIRE, aura_cast_action, aura_remove_default,
    pick_random_u32, roll_chance_i32,
};

// `love_is_in_the_air.cpp:27-35` — Romantic Picnic.
const SPELL_BASKET_CHECK: u32 = 45_119;
const SPELL_MEAL_PERIODIC: u32 = 45_103;
const SPELL_MEAL_EAT_VISUAL: u32 = 45_120;
const SPELL_DRINK_VISUAL: u32 = 45_121;
const SPELL_ROMANTIC_PICNIC_ACHIEV: u32 = 45_123;
const UNIT_STAND_STATE_SIT: i32 = UnitStandStateType::Sit as i32;
// C++ `INTERACTION_DISTANCE * 2` (`5.0f * 2.0f = 10.0f`).
const ROMANTIC_PICNIC_RANGE: f32 = 10.0_f32;
const ROMANTIC_PICNIC_STAND_SET_BIT: u32 = 1 << 0;

// `love_is_in_the_air.cpp:111-127` — Bag of Heart Candies.
const CREATE_HEART_CANDY_SPELLS: [u32; 8] = [
    26_668, 26_670, 26_671, 26_672, 26_673, 26_674, 26_675, 26_676,
];

// `love_is_in_the_air.cpp:152-155` — Something Stinks.
const SPELL_HEAVILY_PERFUMED: u32 = 71_507;

// `love_is_in_the_air.cpp:238-244` — Pilfering Perfume.
const SPELL_SERVICE_UNIFORM: u32 = 71_450;
const MODEL_GOBLIN_MALE: i32 = 31_002;
const MODEL_GOBLIN_FEMALE: i32 = 31_003;
const SERVICE_UNIFORM_MODEL_APPLIED_BIT: u32 = 1 << 0;
const SERVICE_UNIFORM_FEMALE_BIT: u32 = 1 << 1;

// `lunar_festival.cpp:30,416-423` — Elune's Candle & Omen.
const NPC_OMEN: u32 = 15_467;
const ELUNE_CANDLE_OMEN_SPELLS: [u32; 4] = [26_622, 26_624, 26_625, 26_649];
const SPELL_ELUNE_CANDLE_NORMAL: u32 = 26_636;

/// Register all `10` Shard-A3 Event `ScriptName` bindings into `reg`.
pub(super) fn register_a3(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_love_is_in_the_air_romantic_picnic",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::AfterEffectApply,
                Ah::OnEffectPeriodic,
                Ah::AfterEffectRemove,
            ],
            handle_romantic_picnic,
        ),
    );
    reg.register_spell_script(
        "spell_love_is_in_the_air_create_heart_candy",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_create_heart_candy),
    );
    reg.register_spell_script(
        "spell_love_is_in_the_air_fragrant_air_analysis",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_fragrant_air_analysis),
    );
    reg.register_aura_script(
        "spell_love_is_in_the_air_heavily_perfumed",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_heavily_perfumed),
    );
    reg.register_aura_script(
        "spell_love_is_in_the_air_recently_analyzed",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_recently_analyzed),
    );
    reg.register_aura_script(
        "spell_love_is_in_the_air_sample_satisfaction",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_sample_satisfaction),
    );
    reg.register_aura_script(
        "spell_love_is_in_the_air_service_uniform",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_service_uniform,
        ),
    );
    reg.register_spell_script(
        "spell_love_is_in_the_air_cancel_service_uniform",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_cancel_service_uniform),
    );
    reg.register_spell_script(
        "spell_love_is_in_the_air_perfume_cologne_immune",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_perfume_cologne_immune),
    );
    reg.register_spell_script(
        "spell_lunar_festival_elune_candle",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_lunar_festival_elune_candle),
    );
}

fn handle_romantic_picnic_periodic(ctx: &mut AuraScriptCtxLikeCpp, owner_guid: ObjectGuid) {
    let stand_state = get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid)
        .filter(|st| (st.flag_bits & ROMANTIC_PICNIC_STAND_SET_BIT) != 0)
        .map_or(ctx.amount, |st| st.i32_slots[0]);
    if stand_state != UNIT_STAND_STATE_SIT {
        aura_remove_default(ctx, owner_guid, SPELL_ROMANTIC_PICNIC_ACHIEV);
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: owner_guid,
            spell_id: ctx.spell_id,
            caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
        return;
    }
    let nearby_partner = ctx
        .target
        .as_ref()
        .filter(|partner| {
            partner.is_player
                && !partner.guid.is_empty()
                && partner.guid != owner_guid
                && partner.has_aura(ctx.spell_id)
                && ctx.owner.distance_3d(partner.x, partner.y, partner.z) <= ROMANTIC_PICNIC_RANGE
        })
        .map(|partner| partner.guid);
    let owner_has_achiev = ctx.owner.has_aura(SPELL_ROMANTIC_PICNIC_ACHIEV);

    ctx.push_action(aura_cast_action(
        owner_guid,
        owner_guid,
        SPELL_BASKET_CHECK,
        0,
    ));
    let visual_spell = if rand::thread_rng().gen_bool(0.5) {
        SPELL_MEAL_EAT_VISUAL
    } else {
        SPELL_DRINK_VISUAL
    };
    ctx.push_action(aura_cast_action(owner_guid, owner_guid, visual_spell, 0));

    if let Some(partner_guid) = nearby_partner {
        ctx.push_action(aura_cast_action(
            partner_guid,
            partner_guid,
            SPELL_ROMANTIC_PICNIC_ACHIEV,
            TRIGGERED_FULL_MASK_LIKE_CPP,
        ));
        ctx.push_action(aura_cast_action(
            owner_guid,
            owner_guid,
            SPELL_ROMANTIC_PICNIC_ACHIEV,
            TRIGGERED_FULL_MASK_LIKE_CPP,
        ));
    } else if owner_has_achiev {
        aura_remove_default(ctx, owner_guid, SPELL_ROMANTIC_PICNIC_ACHIEV);
    }
}

/// `45102` - Romantic Picnic (`love_is_in_the_air.cpp:37-105`).
fn handle_romantic_picnic(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = UNIT_STAND_STATE_SIT;
                st.flag_bits |= ROMANTIC_PICNIC_STAND_SET_BIT;
            });
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_MEAL_PERIODIC,
                0,
            ));
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            handle_romantic_picnic_periodic(ctx, owner_guid);
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `26678` - Create Heart Candy (`love_is_in_the_air.cpp:129-146`).
fn handle_create_heart_candy(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let spell_id = pick_random_u32(&CREATE_HEART_CANDY_SPELLS);
    let orig = ctx.original_caster_guid;
    let cast_item = ctx.cast_item_guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: caster_guid,
        target: caster_guid,
        spell_id,
        dest: None,
        triggered_flags: 0,
        bp: [None; 3],
        original_caster: orig,
        triggering_aura_spell_id: None,
        cast_item_guid: cast_item,
    });
}

/// `70192` - Fragrant Air Analysis (`love_is_in_the_air.cpp:157-174`).
fn handle_fragrant_air_analysis(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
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
    let Ok(remove_spell) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if remove_spell == 0 {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: target_guid,
        spell_id: remove_spell,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `71507` - Heavily Perfumed (`love_is_in_the_air.cpp:176-193`).
fn handle_heavily_perfumed(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    let Ok(cast_spell) = u32::try_from(ctx.amount) else {
        return;
    };
    if cast_spell == 0 {
        return;
    }
    ctx.push_action(aura_cast_action(owner_guid, owner_guid, cast_spell, 0));
}

/// `71508` - Recently Analyzed (`love_is_in_the_air.cpp:195-213`).
fn handle_recently_analyzed(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    if ctx.remove_mode != AURA_REMOVE_BY_EXPIRE {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    ctx.push_action(aura_cast_action(
        owner_guid,
        owner_guid,
        SPELL_HEAVILY_PERFUMED,
        0,
    ));
}

/// `69438` - Sample Satisfaction (`love_is_in_the_air.cpp:219-232`).
fn handle_sample_satisfaction(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    if roll_chance_i32(30) {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: owner_guid,
            spell_id: ctx.spell_id,
            caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// `71450` - Crown Parcel Service Uniform (`love_is_in_the_air.cpp:246-276`).
fn handle_service_uniform(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            if !ctx.owner.is_player {
                return;
            }
            let is_female = ctx.amount == 1
                || get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid)
                    .is_some_and(|st| (st.flag_bits & SERVICE_UNIFORM_FEMALE_BIT) != 0);
            let saved_spell_id = if ctx.amount > 1 { ctx.amount } else { 0 };
            let model_id = if is_female {
                MODEL_GOBLIN_FEMALE
            } else {
                MODEL_GOBLIN_MALE
            };
            ctx.amount = model_id;
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = model_id;
                if saved_spell_id > 0 {
                    st.i32_slots[1] = saved_spell_id;
                }
                st.flag_bits |= SERVICE_UNIFORM_MODEL_APPLIED_BIT;
                if is_female {
                    st.flag_bits |= SERVICE_UNIFORM_FEMALE_BIT;
                }
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let remove_spell = u32::try_from(ctx.amount)
                .ok()
                .filter(|&id| id > 0)
                .or_else(|| {
                    get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid)
                        .and_then(|st| u32::try_from(st.i32_slots[1]).ok())
                        .filter(|&id| id > 0)
                });
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid);
            if let Some(spell_id) = remove_spell {
                aura_remove_default(ctx, owner_guid, spell_id);
            }
        }
        _ => {}
    }
}

/// `71522` / `71539` - Crown Chemical Co. Supplies (`love_is_in_the_air.cpp:278-296`).
fn handle_cancel_service_uniform(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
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
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: target_guid,
        spell_id: SPELL_SERVICE_UNIFORM,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `68529` / `68530` - Perfume / Cologne Immune (`love_is_in_the_air.cpp:302-325`).
fn handle_perfume_cologne_immune(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || !matches!(ctx.effect_index, 0 | 1) {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let Ok(remove_spell) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if remove_spell == 0 {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: caster_guid,
        spell_id: remove_spell,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `26374` - Elune's Candle (`lunar_festival.cpp:425-472`).
fn handle_lunar_festival_elune_candle(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let Some((target_guid, target_entry)) = ctx
        .target
        .as_ref()
        .filter(|target| !target.guid.is_empty())
        .map(|target| (target.guid, target.entry))
    else {
        return;
    };
    let spell_id = if target_entry == NPC_OMEN {
        pick_random_u32(&ELUNE_CANDLE_OMEN_SPELLS)
    } else {
        SPELL_ELUNE_CANDLE_NORMAL
    };
    ctx.cast_triggered(caster_guid, target_guid, spell_id);
}
