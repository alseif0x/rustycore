// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item `SpellScript` + `AuraScript` implementations (Shard A3 of A1..A3):
//! `spell_item_goblin_weather_machine` through
//! `spell_item_fate_rune_of_unsurpassed_vigor` (`12` `ScriptName`s,
//! `spell_item.cpp:742-1065`).

use rand::Rng;
use wow_constants::Class;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp,
};
use crate::spell_scripts::delayed_events::DelayedScriptEventLikeCpp;
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::item_a1::{
    CLASS_DEATH_KNIGHT, CLASS_DRUID, CLASS_HUNTER, CLASS_MAGE, CLASS_PALADIN, CLASS_PRIEST,
    CLASS_ROGUE, CLASS_SHAMAN, CLASS_WARLOCK, CLASS_WARRIOR, DESPAWN_REQUESTED_BIT,
    aura_cast_action, roll_chance_i32,
};

const CLASS_MONK: u8 = Class::Monk as u8;
const CLASS_DEMON_HUNTER: u8 = Class::DemonHunter as u8;

// `spell_item_goblin_weather_machine` (`spell_item.cpp:742-748`).
const PERSONALIZED_WEATHER_SPELLS: [u32; 4] = [46_740, 46_739, 46_738, 46_736];

// `spell_item_defibrillate` (`spell_item.cpp:771-775`).
const SPELL_GOBLIN_JUMPER_CABLES_FAIL: u32 = 8_338;
const SPELL_GOBLIN_JUMPER_CABLES_XL_FAIL: u32 = 23_055;
const JUMPER_CABLES_FAIL_CHANCE: u32 = 67;
const JUMPER_CABLES_XL_FAIL_CHANCE: u32 = 50;
const GNOMISH_ARMY_KNIFE_FAIL_CHANCE: u32 = 33;

// `spell_item_desperate_defense` (`spell_item.cpp:822-825`).
const SPELL_DESPERATE_RAGE: u32 = 33_898;

// `spell_item_deviate_fish` (`spell_item.cpp:849-857`).
const DEVIATE_FISH_SPELLS: [u32; 6] = [8_064, 8_065, 8_066, 8_067, 8_068, 8_070];

// `spell_item_party_time` (`spell_item.cpp:884-923`, `SharedDefines.h:3234-3332`).
const EMOTE_ONESHOT_CHEER: u32 = 4;
const EMOTE_ONESHOT_LAUGH: u32 = 11;
const EMOTE_ONESHOT_CHICKEN: u32 = 19;
const EMOTE_ONESHOT_APPLAUD: u32 = 21;
const EMOTE_ONESHOT_DANCESPECIAL: u32 = 401;
const PARTY_TIME_DELAYS_MS: [u32; 3] = [5_000, 10_000, 15_000];
const PARTY_TIME_MOVING_EMOTES: [u32; 4] = [
    EMOTE_ONESHOT_APPLAUD,
    EMOTE_ONESHOT_LAUGH,
    EMOTE_ONESHOT_CHEER,
    EMOTE_ONESHOT_CHICKEN,
];
const PARTY_TIME_IDLE_EMOTES: [u32; 5] = [
    EMOTE_ONESHOT_APPLAUD,
    EMOTE_ONESHOT_DANCESPECIAL,
    EMOTE_ONESHOT_LAUGH,
    EMOTE_ONESHOT_CHEER,
    EMOTE_ONESHOT_CHICKEN,
];
const PARTY_TIME_DEFAULT_DURATION_MS: u32 = 120_000;

// `spell_item_dire_brew` (`spell_item.cpp:925-935`).
const MODEL_CLASS_CLOTH_MALE: u32 = 25_229;
const MODEL_CLASS_CLOTH_FEMALE: u32 = 25_233;
const MODEL_CLASS_LEATHER_MALE: u32 = 25_230;
const MODEL_CLASS_LEATHER_FEMALE: u32 = 25_234;
const MODEL_CLASS_MAIL_MALE: u32 = 25_231;
const MODEL_CLASS_MAIL_FEMALE: u32 = 25_235;
const MODEL_CLASS_PLATE_MALE: u32 = 25_232;
const MODEL_CLASS_PLATE_FEMALE: u32 = 25_236;

// `spell_item_discerning_eye_beast_dummy` (`spell_item.cpp:966-969`).
const SPELL_DISCERNING_EYE_BEAST: u32 = 59_914;

// `spell_item_extract_gas` (`spell_item.cpp:1012-1040`, `SharedDefines.h:4586`).
const CREATURE_TYPE_GAS_CLOUD: i32 = 13;
const EXTRACT_GAS_AUTOSTORE_LOOT_BIT: u32 = 1 << 1;

// `spell_item_fate_rune_of_unsurpassed_vigor` (`spell_item.cpp:1043-1046`).
const SPELL_UNSURPASSED_VIGOR: u32 = 25_733;

/// Register all `12` Shard-A3 item `ScriptName` bindings into `reg`.
pub(super) fn register_a3(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_item_goblin_weather_machine",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_goblin_weather_machine),
    );
    for (name, fail_chance, fail_spell) in [
        (
            "spell_item_goblin_jumper_cables",
            JUMPER_CABLES_FAIL_CHANCE,
            SPELL_GOBLIN_JUMPER_CABLES_FAIL,
        ),
        (
            "spell_item_goblin_jumper_cables_xl",
            JUMPER_CABLES_XL_FAIL_CHANCE,
            SPELL_GOBLIN_JUMPER_CABLES_XL_FAIL,
        ),
        (
            "spell_item_gnomish_army_knife",
            GNOMISH_ARMY_KNIFE_FAIL_CHANCE,
            0,
        ),
    ] {
        reg.register_spell_script_with_args(
            name,
            SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_defibrillate),
            ScriptArgsLikeCpp::U32Pair(fail_chance, fail_spell),
        );
    }
    reg.register_aura_script(
        "spell_item_desperate_defense",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_desperate_defense),
    );
    reg.register_spell_script(
        "spell_item_deviate_fish",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_deviate_fish),
    );
    reg.register_aura_script(
        "spell_item_party_time",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectApply], handle_party_time),
    );
    reg.register_aura_script(
        "spell_item_dire_brew",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_dire_brew,
        ),
    );
    reg.register_aura_script(
        "spell_item_discerning_eye_beast_dummy",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_discerning_eye_beast_dummy),
    );
    reg.register_spell_script(
        "spell_item_echoes_of_light",
        SpellScriptHandlerLikeCpp::new(&[Sh::ObjectAreaTargetSelect], handle_echoes_of_light),
    );
    reg.register_aura_script(
        "spell_item_extract_gas",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_extract_gas),
    );
    reg.register_aura_script(
        "spell_item_fate_rune_of_unsurpassed_vigor",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_fate_rune_of_unsurpassed_vigor),
    );
}

const fn is_gas_cloud_creature_entry(entry: u32) -> bool {
    matches!(
        entry,
        17_378 | 17_407 | 17_408 | 24_222 | 24_879 | 32_522 | 32_544
    )
}

const fn dire_brew_display_id(class_id: u8, female: bool) -> u32 {
    match class_id {
        CLASS_WARRIOR | CLASS_PALADIN | CLASS_DEATH_KNIGHT => {
            if female {
                MODEL_CLASS_PLATE_FEMALE
            } else {
                MODEL_CLASS_PLATE_MALE
            }
        }
        CLASS_HUNTER | CLASS_SHAMAN => {
            if female {
                MODEL_CLASS_MAIL_FEMALE
            } else {
                MODEL_CLASS_MAIL_MALE
            }
        }
        CLASS_ROGUE | CLASS_MONK | CLASS_DRUID | CLASS_DEMON_HUNTER => {
            if female {
                MODEL_CLASS_LEATHER_FEMALE
            } else {
                MODEL_CLASS_LEATHER_MALE
            }
        }
        CLASS_PRIEST | CLASS_MAGE | CLASS_WARLOCK => {
            if female {
                MODEL_CLASS_CLOTH_FEMALE
            } else {
                MODEL_CLASS_CLOTH_MALE
            }
        }
        _ => 0,
    }
}

fn health_pct_for_target(ctx: &SpellScriptCtxLikeCpp<'_>, guid: ObjectGuid) -> f32 {
    if guid == ctx.caster.guid && ctx.caster.max_health > 0 {
        return ctx.caster.health_pct();
    }
    if let Some(target) = ctx.target.as_ref()
        && target.guid == guid
        && target.max_health > 0
    {
        return target.health_pct();
    }
    100.0
}

/// `46203` - Goblin Weather Machine (`spell_item_goblin_weather_machine`,
/// `spell_item.cpp:750-766`).
fn handle_goblin_weather_machine(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    let idx = rand::thread_rng().gen_range(0..PERSONALIZED_WEATHER_SPELLS.len());
    let spell_id = PERSONALIZED_WEATHER_SPELLS[idx];
    ctx.cast_triggered(target_guid, target_guid, spell_id);
}

/// `8342` / `22999` / `54732` - Defibrillate (`spell_item_defibrillate`,
/// `spell_item.cpp:768-820`).
fn handle_defibrillate(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let ScriptArgsLikeCpp::U32Pair(fail_chance, fail_spell) = ctx.args else {
        return;
    };
    let chance_i32 = i32::try_from(fail_chance).unwrap_or(100);
    if roll_chance_i32(chance_i32) {
        ctx.prevent_hit_default_effect();
        if fail_spell != 0 && !ctx.caster.guid.is_empty() {
            let caster_guid = ctx.caster.guid;
            ctx.cast_triggered(caster_guid, caster_guid, fail_spell);
        }
    }
}

/// `33896` - Desperate Defense (`spell_item.cpp:827-845`).
fn handle_desperate_defense(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 2 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    ctx.push_action(aura_cast_action(
        owner_guid,
        owner_guid,
        SPELL_DESPERATE_RAGE,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        Some(ctx.spell_id),
    ));
}

/// `8063` - Deviate Fish (`spell_item.cpp:859-882`).
fn handle_deviate_fish(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || !ctx.caster.is_player
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let idx = rand::thread_rng().gen_range(0..DEVIATE_FISH_SPELLS.len());
    let spell_id = DEVIATE_FISH_SPELLS[idx];
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

/// `8067` - Party Time! (`spell_item_party_time`, `spell_item.cpp:884-923`).
fn handle_party_time(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectApply
        || ctx.effect_index != 0
        || !ctx.owner.is_player
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let mut rng = rand::thread_rng();
    let delay_ms = PARTY_TIME_DELAYS_MS[rng.gen_range(0..PARTY_TIME_DELAYS_MS.len())];
    let emotes: &[u32] = if ctx.amount == 1 {
        &PARTY_TIME_MOVING_EMOTES
    } else {
        &PARTY_TIME_IDLE_EMOTES
    };
    let emote_id = emotes[rng.gen_range(0..emotes.len())];
    let total_ms = u32::try_from(ctx.duration_ms)
        .ok()
        .filter(|&dur| dur > 0)
        .unwrap_or(PARTY_TIME_DEFAULT_DURATION_MS);
    let remaining_ticks =
        u8::try_from((total_ms / delay_ms).clamp(1, u32::from(u8::MAX))).unwrap_or(1);
    ctx.push_action(ScriptActionLikeCpp::ScheduleDelayedEvent {
        owner_guid,
        delay_ms,
        event: DelayedScriptEventLikeCpp::PartyTimeEmote {
            target_guid: owner_guid,
            emote_id,
            remaining_ticks,
            interval_ms: delay_ms,
        },
    });
}

/// `51010` - Dire Brew (`spell_item.cpp:937-964`).
fn handle_dire_brew(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            let female = ctx.amount == 1;
            let model = dire_brew_display_id(ctx.owner.class_id, female);
            if model == 0 {
                return;
            }
            let model_i32 = i32::try_from(model).unwrap_or(0);
            ctx.amount = model_i32;
            let class_id = ctx.owner.class_id;
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = model_i32;
                st.i32_slots[1] = i32::from(class_id);
                st.flag_bits |= 1;
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `59915` - Discerning Eye of the Beast Dummy (`spell_item.cpp:971-989`).
fn handle_discerning_eye_beast_dummy(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    ctx.push_action(aura_cast_action(
        owner_guid,
        ObjectGuid::EMPTY,
        SPELL_DISCERNING_EYE_BEAST,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        Some(ctx.spell_id),
    ));
}

/// `71610` / `71641` - Echoes of Light (`spell_item.cpp:991-1010`).
fn handle_echoes_of_light(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect
        || ctx.effect_index != 0
        || ctx.target_list.len() < 2
    {
        return;
    }
    let chosen = ctx
        .state
        .guid_slot
        .filter(|guid| !guid.is_empty() && ctx.target_list.contains(guid))
        .unwrap_or_else(|| {
            let mut best_guid = ctx.target_list[0];
            let mut best_pct = health_pct_for_target(ctx, best_guid);
            for &guid in &ctx.target_list[1..] {
                let pct = health_pct_for_target(ctx, guid);
                if pct.total_cmp(&best_pct).is_lt() {
                    best_guid = guid;
                    best_pct = pct;
                }
            }
            best_guid
        });
    ctx.target_list.clear();
    ctx.target_list.push(chosen);
}

/// `30427` - Extract Gas (`spell_item.cpp:1012-1040`).
fn handle_extract_gas(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let caster_guid = ctx.caster_guid;
    let owner_guid = ctx.owner.guid;
    if caster_guid.is_empty()
        || !caster_guid.is_player()
        || !ctx.owner.is_creature
        || owner_guid.is_empty()
    {
        return;
    }
    let known_gas_cloud = is_gas_cloud_creature_entry(ctx.owner.entry);
    let tagged_gas_cloud = get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, caster_guid)
        .is_some_and(|st| st.i32_slots[1] == CREATURE_TYPE_GAS_CLOUD);
    if !known_gas_cloud && !tagged_gas_cloud {
        return;
    }
    let skin_loot_id = if ctx.amount > 0 {
        ctx.amount
    } else if ctx.amount == 0 && known_gas_cloud {
        i32::try_from(ctx.owner.entry).unwrap_or(0)
    } else {
        0
    };
    if skin_loot_id <= 0 {
        return;
    }
    ctx.with_runtime_state_mut(|st| {
        st.flag_bits |= DESPAWN_REQUESTED_BIT | EXTRACT_GAS_AUTOSTORE_LOOT_BIT;
        st.i32_slots[0] = skin_loot_id;
        st.i32_slots[1] = CREATURE_TYPE_GAS_CLOUD;
        st.guid_slots[0] = Some(owner_guid);
        st.guid_slots[1] = Some(caster_guid);
    });
}

/// `7434` - Fate Rune of Unsurpassed Vigor (`spell_item.cpp:1042-1065`).
fn handle_fate_rune_of_unsurpassed_vigor(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    ctx.push_action(aura_cast_action(
        owner_guid,
        owner_guid,
        SPELL_UNSURPASSED_VIGOR,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        None,
    ));
}
