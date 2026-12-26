// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shaman `SpellScript` + `AuraScript` implementations (part 1 of 2):
//! `spell_sha_chain_lightning_overload` through `spell_sha_lava_burst`
//! (14 C++ classes / 13 `ScriptName` registrations from `spell_shaman.cpp`).

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp, with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEFAULT, SPELL_SHAMAN_LAVA_BURST, SPELL_SHAMAN_LAVA_SURGE,
    SPELL_SHAMAN_MAELSTROM_CONTROLLER, aura_cast_triggered, calculate_pct_i32,
    overload_energize_cast, roll_chance_i,
};

// C++ `enum ShamanSpells` & `enum MiscNpcs` (`spell_shaman.cpp:39-134`).
const SPELL_SHAMAN_CHAIN_LIGHTNING_OVERLOAD_ENERGIZE: u32 = 218_558;
const SPELL_SHAMAN_EARTHQUAKE: u32 = 61_882;
const SPELL_SHAMAN_EARTHQUAKE_KNOCKING_DOWN: u32 = 77_505;
const SPELL_SHAMAN_ECHOES_OF_GREAT_SUNDERING_LEGENDARY: u32 = 336_217;
const SPELL_SHAMAN_ECHOES_OF_GREAT_SUNDERING_TALENT: u32 = 384_088;
const SPELL_SHAMAN_ELEMENTAL_MASTERY: u32 = 16_166;
const SPELL_SHAMAN_ENERGY_SURGE: u32 = 40_465;
const SPELL_SHAMAN_HEALING_RAIN: u32 = 73_920;
const SPELL_SHAMAN_HEALING_RAIN_HEAL: u32 = 73_921;
const SPELL_SHAMAN_HEALING_RAIN_VISUAL: u32 = 147_490;
const SPELL_SHAMAN_ITEM_LIGHTNING_SHIELD: u32 = 23_552;
const SPELL_SHAMAN_ITEM_LIGHTNING_SHIELD_DAMAGE: u32 = 27_635;
const SPELL_SHAMAN_ITEM_MANA_SURGE: u32 = 23_571;
const SPELL_SHAMAN_LIGHTNING_BOLT: u32 = 188_196;
const SPELL_SHAMAN_PATH_OF_FLAMES_SPREAD: u32 = 210_621;
const SPELL_SHAMAN_PATH_OF_FLAMES_TALENT: u32 = 201_909;
const SPELL_SHAMAN_POWER_SURGE: u32 = 40_466;
const SPELL_SHAMAN_STORMSTRIKE: u32 = 17_364;
const SPELL_SHAMAN_T29_2P_ELEMENTAL_DAMAGE_BUFF: u32 = 394_651;

const NPC_HEALING_RAIN_INVISIBLE_STALKER: u32 = 73_400;

/// Default `343_725` `EFFECT_5` Chain Lightning Overload energize per target.
const DEFAULT_CHAIN_LIGHTNING_OVERLOAD_MAELSTROM: i32 = 3;
/// Default `394_651` `EFFECT_0` Elemental T29 2P damage bonus (%).
const DEFAULT_T29_2P_ELEMENTAL_DAMAGE_PCT: i32 = 15;
/// Default `336_217` `EFFECT_1` Echoes of Great Sundering (Legendary) bonus (%).
const DEFAULT_ECHOES_LEGENDARY_PCT: i32 = 120;
/// Default `384_088` `EFFECT_0` Echoes of Great Sundering (Talent) bonus (%).
const DEFAULT_ECHOES_TALENT_PCT: i32 = 100;
/// Default `77_478` `EFFECT_1` Earthquake knockdown chance (%).
const DEFAULT_EARTHQUAKE_KNOCKDOWN_CHANCE_PCT: i32 = 5;
/// Flag bit in per-(target, earthquake) runtime state tracking knockdown deduplication.
const EARTHQUAKE_TARGET_STUNNED_BIT: u32 = 0x0001;
/// Default `73_920` Healing Rain duration (`10_000` ms).
const HEALING_RAIN_DEFAULT_DURATION_MS: u32 = 10_000;
/// Flag bit marking stored Healing Rain ground destination in shared aura state.
const HEALING_RAIN_DEST_INITIALIZED_BIT: u32 = 0x0001;
/// `73_921` Healing Rain max healed targets per tick.
const HEALING_RAIN_MAX_TARGETS: usize = 6;
/// `52_042` Healing Stream Totem max healed targets per tick.
const HEALING_STREAM_TOTEM_MAX_TARGETS: usize = 1;
/// `23_572` Mana Surge mana cost refund percentage (`35%`).
const MANA_SURGE_REFUND_PCT: i32 = 35;
/// `40_463` Shaman Tier 6 Trinket proc chances (%).
const T6_TRINKET_LHW_CHANCE: i32 = 10;
const T6_TRINKET_LB_CHANCE: i32 = 15;
const T6_TRINKET_STORMSTRIKE_CHANCE: i32 = 50;
/// Default `70_811` `EFFECT_0` Shaman T10 Elemental 2P cooldown reduction (`2_000` ms).
const DEFAULT_T10_ELEMENTAL_2P_REDUCTION_MS: i32 = 2_000;
/// Scratch flag bit marking that `SPELL_SHAMAN_LAVA_SURGE` was already consumed
/// as an applied spellmod on this `Lava Burst` cast (`m_appliedMods.count(lavaSurge)`).
const LAVA_SURGE_APPLIED_MOD_BIT: u32 = 0x0001;

const EARTHQUAKE_DAMAGE_BUFFS: [(u32, i32); 3] = [
    (
        SPELL_SHAMAN_ECHOES_OF_GREAT_SUNDERING_LEGENDARY,
        DEFAULT_ECHOES_LEGENDARY_PCT,
    ),
    (
        SPELL_SHAMAN_ECHOES_OF_GREAT_SUNDERING_TALENT,
        DEFAULT_ECHOES_TALENT_PCT,
    ),
    (
        SPELL_SHAMAN_T29_2P_ELEMENTAL_DAMAGE_BUFF,
        DEFAULT_T29_2P_ELEMENTAL_DAMAGE_PCT,
    ),
];

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    register_elemental_and_healing(reg);
    register_items_and_lava_burst(reg);
}

fn register_elemental_and_healing(reg: &mut SpellScriptRegistryLikeCpp) {
    reg.register_spell_script(
        "spell_sha_chain_lightning_overload",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectLaunch],
            handle_chain_lightning_overload,
        ),
    );
    reg.register_spell_script(
        "spell_sha_earth_shock",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnHit], handle_earth_shock),
    );
    reg.register_spell_script(
        "spell_sha_earthquake",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::EffectLaunch], handle_earthquake),
    );
    reg.register_spell_script(
        "spell_sha_earthquake_tick",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnHit], handle_earthquake_tick),
    );
    reg.register_spell_and_aura_script(
        "spell_sha_healing_rain",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::AfterHit], handle_healing_rain),
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::OnEffectPeriodic,
                AuraHookKindLikeCpp::OnEffectRemove,
            ],
            handle_healing_rain_aura,
        ),
    );
    reg.register_spell_script(
        "spell_sha_healing_rain_target_limit",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::ObjectAreaTargetSelect],
            handle_healing_rain_target_limit,
        ),
    );
    reg.register_spell_script(
        "spell_sha_healing_stream_totem_heal",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::ObjectAreaTargetSelect],
            handle_healing_stream_totem_heal,
        ),
    );
}

fn register_items_and_lava_burst(reg: &mut SpellScriptRegistryLikeCpp) {
    reg.register_aura_script(
        "spell_sha_item_lightning_shield",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectProc],
            handle_item_lightning_shield,
        ),
    );
    reg.register_aura_script(
        "spell_sha_item_lightning_shield_trigger",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectProc],
            handle_item_lightning_shield_trigger,
        ),
    );
    reg.register_aura_script(
        "spell_sha_item_mana_surge",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::DoCheckProc,
                AuraHookKindLikeCpp::OnEffectProc,
            ],
            handle_item_mana_surge,
        ),
    );
    reg.register_aura_script(
        "spell_sha_item_t6_trinket",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectProc], handle_item_t6_trinket),
    );
    reg.register_aura_script(
        "spell_sha_item_t10_elemental_2p_bonus",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectProc],
            handle_item_t10_elemental_2p_bonus,
        ),
    );
    reg.register_spell_script(
        "spell_sha_lava_burst",
        SpellScriptHandlerLikeCpp::new(
            &[
                SpellHookKindLikeCpp::EffectHitTarget,
                SpellHookKindLikeCpp::AfterCast,
            ],
            handle_lava_burst,
        ),
    );
}

fn select_random_target_limit(targets: &mut Vec<ObjectGuid>, max_targets: usize) {
    if targets.len() <= max_targets {
        return;
    }
    let mut rng = rand::thread_rng();
    for idx in 0..max_targets {
        let pick = rng.gen_range(idx..targets.len());
        targets.swap(idx, pick);
    }
    targets.truncate(max_targets);
}

/// WotLK 3.4.3 Lesser Healing Wave / Healing Surge ranks (`SpellFamilyFlags[0] & 0x0000_0080`).
const fn is_lesser_healing_wave_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        8_004 | 8_008 | 8_010 | 10_466 | 10_467 | 10_468 | 25_420 | 49_275 | 49_276
    )
}

/// WotLK 3.4.3 Lightning Bolt ranks + retail `188_196` (`SpellFamilyFlags[0] & 0x0000_0001`).
const fn is_lightning_bolt_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        403 | 529
            | 548
            | 915
            | 943
            | 6_041
            | 10_391
            | 10_392
            | 15_207
            | 15_208
            | 25_448
            | 25_449
            | 49_237
            | 49_238
            | SPELL_SHAMAN_LIGHTNING_BOLT
    )
}

/// WotLK 3.4.3 Stormstrike spell IDs (`SpellFamilyFlags[1] & 0x0000_0010`).
const fn is_stormstrike_spell(spell_id: u32) -> bool {
    matches!(spell_id, SPELL_SHAMAN_STORMSTRIKE | 32_175 | 32_176)
}

/// Resolve triggered spell ID and proc chance (%) for `spell_sha_item_t6_trinket`
/// (`40_463`, `spell_shaman.cpp:484-503`).
pub(crate) const fn resolve_t6_trinket_proc_spell_and_chance(
    proc_spell_id: u32,
) -> Option<(u32, i32)> {
    if is_lesser_healing_wave_spell(proc_spell_id) {
        Some((SPELL_SHAMAN_ENERGY_SURGE, T6_TRINKET_LHW_CHANCE))
    } else if is_lightning_bolt_spell(proc_spell_id) {
        Some((SPELL_SHAMAN_ENERGY_SURGE, T6_TRINKET_LB_CHANCE))
    } else if is_stormstrike_spell(proc_spell_id) {
        Some((SPELL_SHAMAN_POWER_SURGE, T6_TRINKET_STORMSTRIKE_CHANCE))
    } else {
        None
    }
}

/// Canonical Shaman healing spell mana costs used by `spell_sha_item_mana_surge`
/// when `ctx.amount` does not carry an explicit `POWER_MANA` cost snapshot.
const fn shaman_healing_spell_mana_cost(spell_id: u32) -> Option<i32> {
    match spell_id {
        // Healing Wave ranks (1..=14) + retail Healing Wave (`77_472`)
        331 | 332 | 547 | 913 | 939 | 959 | 8_005 | 10_395 | 10_396 | 25_357 | 25_391 | 25_396
        | 49_272 | 49_273 | 77_472 => Some(1_100),
        // Lesser Healing Wave / Healing Surge ranks
        8_004 | 8_008 | 8_010 | 10_466 | 10_467 | 10_468 | 25_420 | 49_275 | 49_276 => Some(660),
        // Chain Heal ranks
        1_064 | 10_622 | 10_623 | 25_422 | 25_423 | 55_458 | 55_459 => Some(840),
        // Riptide ranks
        61_295 | 61_299 | 61_300 | 61_301 => Some(790),
        _ => None,
    }
}

/// `45_297` - Chain Lightning Overload (`spell_shaman.cpp:137-156`).
fn handle_chain_lightning_overload(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectLaunch || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster.has_aura(SPELL_SHAMAN_MAELSTROM_CONTROLLER) {
        return;
    }
    let energize_per_target = if ctx.state.i32_slots[0] > 0 {
        ctx.state.i32_slots[0]
    } else if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        DEFAULT_CHAIN_LIGHTNING_OVERLOAD_MAELSTROM
    };
    let target_count = if !ctx.target_list.is_empty() {
        i32::try_from(ctx.target_list.len()).unwrap_or(i32::MAX)
    } else {
        i32::from(ctx.target.as_ref().is_some_and(|t| !t.guid.is_empty()))
    };
    let total_energize = energize_per_target.saturating_mul(target_count);
    overload_energize_cast(
        ctx,
        SPELL_SHAMAN_CHAIN_LIGHTNING_OVERLOAD_ENERGIZE,
        total_energize,
    );
}

/// `8_042` - Earth Shock (`spell_shaman.cpp:158-179`).
fn handle_earth_shock(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnHit {
        return;
    }
    if !ctx
        .caster
        .has_aura(SPELL_SHAMAN_T29_2P_ELEMENTAL_DAMAGE_BUFF)
    {
        return;
    }
    let bonus_pct = if ctx.state.i32_slots[0] > 0 {
        ctx.state.i32_slots[0]
    } else if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        DEFAULT_T29_2P_ELEMENTAL_DAMAGE_PCT
    };
    ctx.hit_damage = calculate_pct_i32(ctx.hit_damage, 100_i32.saturating_add(bonus_pct));
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: ctx.caster.guid,
        spell_id: SPELL_SHAMAN_T29_2P_ELEMENTAL_DAMAGE_BUFF,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `61_882` - Earthquake (`spell_shaman.cpp:225-260`).
fn handle_earthquake(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectLaunch || ctx.effect_index != 2 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    let mut damage_multiplier = 1.0_f64;
    for (idx, (spell_id, default_pct)) in EARTHQUAKE_DAMAGE_BUFFS.iter().copied().enumerate() {
        if !ctx.caster.has_aura(spell_id) {
            continue;
        }
        let pct = if ctx.state.i32_slots[idx] > 0 {
            ctx.state.i32_slots[idx]
        } else {
            default_pct
        };
        // Mirrors C++ `AddPct(damageMultiplier, buff->GetAmount())`.
        damage_multiplier += damage_multiplier * f64::from(pct) / 100.0_f64;
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: caster_guid,
            spell_id,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
    if (damage_multiplier - 1.0_f64).abs() > f64::EPSILON {
        let mult_f32 = damage_multiplier as f32;
        ctx.state.f32_slots[0] = mult_f32;
        with_aura_script_state_mut_like_cpp(
            caster_guid,
            SPELL_SHAMAN_EARTHQUAKE,
            caster_guid,
            |st| {
                st.f32_slots[0] = mult_f32;
            },
        );
    }
}

/// `77_478` - Earthquake tick (`spell_shaman.cpp:262-294`).
///
/// Tracks per-`AreaTrigger` stunned-target deduplication in the lock-free
/// runtime state table keyed by `(target_guid, 77_505, earthquake_key)`.
fn handle_earthquake_tick(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnHit {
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
    let knockdown_chance = if ctx.effect_value < 0 {
        0
    } else if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        DEFAULT_EARTHQUAKE_KNOCKDOWN_CHANCE_PCT
    };
    if !roll_chance_i(knockdown_chance) {
        return;
    }
    let caster_guid = ctx.caster.guid;
    let earthquake_key = ctx
        .original_caster_guid
        .filter(|guid| !guid.is_empty())
        .unwrap_or(caster_guid);
    let first_stun = with_aura_script_state_mut_like_cpp(
        target_guid,
        SPELL_SHAMAN_EARTHQUAKE_KNOCKING_DOWN,
        earthquake_key,
        |st| {
            if (st.flag_bits & EARTHQUAKE_TARGET_STUNNED_BIT) == 0 {
                st.flag_bits |= EARTHQUAKE_TARGET_STUNNED_BIT;
                true
            } else {
                false
            }
        },
    );
    if first_stun {
        ctx.cast_triggered(
            caster_guid,
            target_guid,
            SPELL_SHAMAN_EARTHQUAKE_KNOCKING_DOWN,
        );
    }
}

/// `73_920` - Healing Rain `SpellScript` half (`spell_shaman.cpp:328-354`).
fn handle_healing_rain(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let Some(dest) = ctx.expl_dest.or(ctx.hit_dest) else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    let owner_guid = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty())
        .unwrap_or(caster_guid);
    let duration_ms = u32::try_from(ctx.effect_value)
        .ok()
        .filter(|&dur| dur > 0)
        .unwrap_or(HEALING_RAIN_DEFAULT_DURATION_MS);
    let summoner = ctx
        .original_caster_guid
        .filter(|guid| !guid.is_empty())
        .unwrap_or(caster_guid);
    let visual_dummy_guid = ctx.state.guid_slot.filter(|guid| !guid.is_empty());

    with_aura_script_state_mut_like_cpp(owner_guid, SPELL_SHAMAN_HEALING_RAIN, caster_guid, |st| {
        st.f32_slots[0] = dest.0;
        st.f32_slots[1] = dest.1;
        st.f32_slots[2] = dest.2;
        st.guid_slots[0] = visual_dummy_guid;
        st.flag_bits |= HEALING_RAIN_DEST_INITIALIZED_BIT;
    });

    ctx.push_action(ScriptActionLikeCpp::SummonCreature {
        summoner,
        entry: NPC_HEALING_RAIN_INVISIBLE_STALKER,
        map_id: ctx.caster.map_id,
        x: dest.0,
        y: dest.1,
        z: dest.2,
        o: ctx.caster.o,
        despawn_ms: duration_ms,
    });
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: visual_dummy_guid.unwrap_or(caster_guid),
        target: visual_dummy_guid.unwrap_or(ObjectGuid::EMPTY),
        spell_id: SPELL_SHAMAN_HEALING_RAIN_VISUAL,
        dest: Some(dest),
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: Some(summoner),
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    });
}

/// `73_920` - Healing Rain `AuraScript` half (`spell_shaman.cpp:296-326`).
fn handle_healing_rain_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_key = if ctx.caster_guid.is_empty() {
        owner_guid
    } else {
        ctx.caster_guid
    };
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            let dest =
                get_aura_script_state_like_cpp(owner_guid, SPELL_SHAMAN_HEALING_RAIN, caster_key)
                    .filter(|st| (st.flag_bits & HEALING_RAIN_DEST_INITIALIZED_BIT) != 0)
                    .map_or((ctx.owner.x, ctx.owner.y, ctx.owner.z), |st| {
                        (st.f32_slots[0], st.f32_slots[1], st.f32_slots[2])
                    });
            ctx.push_action(ScriptActionLikeCpp::CastSpell {
                caster: owner_guid,
                target: ObjectGuid::EMPTY,
                spell_id: SPELL_SHAMAN_HEALING_RAIN_HEAL,
                dest: Some(dest),
                triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
                bp: [None; 3],
                original_caster: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                triggering_aura_spell_id: Some(ctx.spell_id),
                cast_item_guid: None,
            });
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            let visual_dummy =
                get_aura_script_state_like_cpp(owner_guid, SPELL_SHAMAN_HEALING_RAIN, caster_key)
                    .and_then(|st| st.guid_slots[0])
                    .filter(|guid| !guid.is_empty());
            cleanup_aura_state_like_cpp(owner_guid, SPELL_SHAMAN_HEALING_RAIN, caster_key);
            if let Some(dummy_guid) = visual_dummy {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: dummy_guid,
                    spell_id: SPELL_SHAMAN_HEALING_RAIN_VISUAL,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
        }
        _ => {}
    }
}

/// `73_921` - Healing Rain target limit (`spell_shaman.cpp:356-368`).
fn handle_healing_rain_target_limit(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    select_random_target_limit(&mut ctx.target_list, HEALING_RAIN_MAX_TARGETS);
}

/// `52_042` - Healing Stream Totem heal (`spell_shaman.cpp:370-382`).
fn handle_healing_stream_totem_heal(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    select_random_target_limit(&mut ctx.target_list, HEALING_STREAM_TOTEM_MAX_TARGETS);
}

/// `23_551` - Lightning Shield T2 Bonus (`spell_shaman.cpp:384-402`).
fn handle_item_lightning_shield(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let proc_target = ctx
        .target
        .as_ref()
        .map_or(ctx.owner.guid, |target| target.guid);
    if !proc_target.is_empty() {
        aura_cast_triggered(
            ctx,
            proc_target,
            SPELL_SHAMAN_ITEM_LIGHTNING_SHIELD,
            None,
            true,
        );
    }
}

/// `23_552` - Lightning Shield T2 Bonus trigger (`spell_shaman.cpp:404-422`).
fn handle_item_lightning_shield_trigger(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    aura_cast_triggered(
        ctx,
        ctx.owner.guid,
        SPELL_SHAMAN_ITEM_LIGHTNING_SHIELD_DAMAGE,
        None,
        true,
    );
}

/// `23_572` - Mana Surge (`spell_shaman.cpp:424-460`).
fn handle_item_mana_surge(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_spell_id == 0 {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            ctx.prevent_default_action();
            let mana_cost = if ctx.amount > 0 {
                Some(ctx.amount)
            } else {
                shaman_healing_spell_mana_cost(ctx.proc_spell_id)
            };
            let Some(cost) = mana_cost else {
                return;
            };
            let mana_refund = calculate_pct_i32(cost, MANA_SURGE_REFUND_PCT);
            if mana_refund > 0 {
                aura_cast_triggered(
                    ctx,
                    ctx.owner.guid,
                    SPELL_SHAMAN_ITEM_MANA_SURGE,
                    Some(mana_refund),
                    true,
                );
            }
        }
        _ => {}
    }
}

/// `40_463` - Shaman Tier 6 Trinket (`spell_shaman.cpp:462-513`).
fn handle_item_t6_trinket(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let Some((spell_id, chance)) = resolve_t6_trinket_proc_spell_and_chance(ctx.proc_spell_id)
    else {
        return;
    };
    if roll_chance_i(chance) {
        aura_cast_triggered(ctx, ObjectGuid::EMPTY, spell_id, None, false);
    }
}

/// `70_811` - Item - Shaman T10 Elemental 2P Bonus (`spell_shaman.cpp:515-534`).
fn handle_item_t10_elemental_2p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    if !ctx.owner.is_player {
        return;
    }
    let reduction_ms = if ctx.amount != 0 {
        ctx.amount
    } else {
        DEFAULT_T10_ELEMENTAL_2P_REDUCTION_MS
    };
    ctx.push_action(ScriptActionLikeCpp::ModifyCooldown {
        target: ctx.owner.guid,
        spell_id: SPELL_SHAMAN_ELEMENTAL_MASTERY,
        delta_ms: reduction_ms.saturating_neg(),
    });
}

/// `51_505` - Lava Burst (`spell_shaman.cpp:536-573`).
fn handle_lava_burst(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 0 => {
            if ctx.caster.has_aura(SPELL_SHAMAN_PATH_OF_FLAMES_TALENT)
                && let Some(target_guid) = ctx
                    .target
                    .as_ref()
                    .map(|target| target.guid)
                    .filter(|guid| !guid.is_empty())
            {
                ctx.cast_triggered(
                    ctx.caster.guid,
                    target_guid,
                    SPELL_SHAMAN_PATH_OF_FLAMES_SPREAD,
                );
            }
        }
        SpellHookKindLikeCpp::AfterCast => {
            if ctx.caster.has_aura(SPELL_SHAMAN_LAVA_SURGE)
                && (ctx.state.flag_bits & LAVA_SURGE_APPLIED_MOD_BIT) == 0
            {
                ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
                    target: ctx.caster.guid,
                    spell_id: SPELL_SHAMAN_LAVA_BURST,
                });
            }
        }
        _ => {}
    }
}
