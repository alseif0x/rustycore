// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item `SpellScript` + `AuraScript` implementations (Shard D1:
//! `spell_item.cpp` lines 3605–4066, first 13 `ScriptName` registrations from
//! `spell_item_darkmoon_card_greatness` through `spell_item_brutal_kinship`,
//! plus `SCRIPT_NAMES_D`, `register_d`, and shared Shard D helpers).

use rand::Rng;
use wow_constants::{Class, PowerType, SpellCastResult};
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All 32 exact `ScriptName` registrations from Shard D of C++
/// `AddSC_item_spell_scripts()` (`spell_item.cpp:4764-4798`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_D: &[&str] = &[
    "spell_item_darkmoon_card_greatness",
    "spell_item_mana_drain",
    "spell_item_taunt_flag_targeting",
    "spell_item_mirrens_drinking_hat",
    "spell_item_mind_control_cap",
    "spell_item_universal_remote",
    "spell_item_unstable_power",
    "spell_item_restless_strength",
    "spell_item_talisman_of_ascendance",
    "spell_item_battle_trance",
    "spell_item_world_queller_focus",
    "spell_item_water_strider",
    "spell_item_brutal_kinship",
    "spell_item_mad_alchemists_potion",
    "spell_item_crazy_alchemists_potion",
    "spell_item_eggnog",
    "spell_item_sephuzs_secret",
    "spell_item_amalgams_seventh_spine",
    "spell_item_amalgams_seventh_spine_mana_restore",
    "spell_item_set_march_of_the_legion",
    "spell_item_seal_of_darkshire_nobility",
    "spell_item_lightblood_elixir",
    "spell_item_highfathers_machination",
    "spell_item_seeping_scourgewing",
    "spell_item_seeping_scourgewing_aoe_check",
    "spell_item_grips_of_forsaken_sanity",
    "spell_item_zanjir_scaleguard_greatcloak",
    "spell_item_shiver_venom_crossbow",
    "spell_item_shiver_venom_lance",
    "spell_item_phial_of_the_arcane_tempest_damage",
    "spell_item_phial_of_the_arcane_tempest_periodic",
    "spell_item_infurious_crafted_gear_mettle",
];

// C++ `AuraRemoveMode` discriminants (`SpellAuraDefines.h:63-72`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
pub(super) const AURA_REMOVE_BY_EXPIRE: u8 = 5;

// C++ `enum DarkmoonCardSpells` (`spell_item.cpp:3606-3612`).
const SPELL_DARKMOON_CARD_STRENGTH: u32 = 60_229;
const SPELL_DARKMOON_CARD_AGILITY: u32 = 60_233;
const SPELL_DARKMOON_CARD_INTELLECT: u32 = 60_234;
const SPELL_DARKMOON_CARD_VERSATILITY: u32 = 60_235;

const CLASS_HUNTER: u8 = Class::Hunter as u8;
const CLASS_ROGUE: u8 = Class::Rogue as u8;
const CLASS_PRIEST: u8 = Class::Priest as u8;
const CLASS_SHAMAN: u8 = Class::Shaman as u8;
const CLASS_MAGE: u8 = Class::Mage as u8;
const CLASS_WARLOCK: u8 = Class::Warlock as u8;
const CLASS_MONK: u8 = Class::Monk as u8;
const CLASS_DRUID: u8 = Class::Druid as u8;
const CLASS_DEMON_HUNTER: u8 = Class::DemonHunter as u8;

// Druid shapeshift forms using Agility (`SharedDefines.h`).
const FORM_CAT_FORM: u8 = 1;
const FORM_BEAR_FORM: u8 = 5;
const FORM_DIRE_BEAR_FORM: u8 = 8;

// C++ `enum ManaDrainSpells` (`spell_item.cpp:3674-3678`).
const SPELL_MANA_DRAIN_ENERGIZE: u32 = 29_471;
const SPELL_MANA_DRAIN_LEECH: u32 = 27_526;

// C++ `enum TauntFlag` (`spell_item.cpp:3711-3716`).
const SPELL_TAUNT_FLAG: u32 = 51_657;
const EMOTE_PLANTS_FLAG: i32 = 28_008;

// C++ `enum MirrensDrinkingHat` (`spell_item.cpp:3759-3764`).
const SPELL_LOCH_MODAN_LAGER: u32 = 29_827;
const SPELL_STOUTHAMMER_LITE: u32 = 29_828;
const SPELL_AERIE_PEAK_PALE_ALE: u32 = 29_829;

// C++ `enum MindControlCap` (`spell_item.cpp:3798-3804`).
const ROLL_CHANCE_DULLARD: i32 = 32;
const ROLL_CHANCE_NO_BACKFIRE: i32 = 95;
const SPELL_GNOMISH_MIND_CONTROL_CAP: u32 = 13_181;
const SPELL_DULLARD: u32 = 67_809;

// C++ `enum UniversalRemote` (`spell_item.cpp:3839-3844`).
const SPELL_CONTROL_MACHINE: u32 = 8_345;
const SPELL_MOBILITY_MALFUNCTION: u32 = 8_346;
const SPELL_TARGET_LOCK: u32 = 8_347;

// C++ `enum ZandalarianCharms` (`spell_item.cpp:3880-3884`).
const SPELL_UNSTABLE_POWER_AURA_STACK: u32 = 24_659;
const SPELL_RESTLESS_STRENGTH_AURA_STACK: u32 = 24_662;

// C++ `enum AuraProcRemoveSpells` (`spell_item.cpp:3939-3947`) + verified `45040` trigger.
const SPELL_BATTLE_TRANCE: u32 = 45_040;
const SPELL_BATTLE_TRANCE_COMBAT_INSIGHT: u32 = 45_041;

/// Register all 32 Item Shard D `ScriptName` bindings (`item_d1` + `item_d2` + `item_d3`).
pub(crate) fn register_d(reg: &mut SpellScriptRegistryLikeCpp) {
    register_d1_procs_and_gadgets(reg);
    register_d1_aura_proc_removes(reg);
    super::item_d2::register_d2(reg);
    super::item_d3::register_d3(reg);
}

fn register_d1_procs_and_gadgets(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_item_darkmoon_card_greatness",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_darkmoon_card_greatness),
    );
    reg.register_aura_script(
        "spell_item_mana_drain",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_mana_drain),
    );
    reg.register_spell_script(
        "spell_item_taunt_flag_targeting",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_taunt_flag_targeting,
        ),
    );
    reg.register_spell_script(
        "spell_item_mirrens_drinking_hat",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_mirrens_drinking_hat),
    );
    reg.register_spell_script(
        "spell_item_mind_control_cap",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_mind_control_cap),
    );
    reg.register_spell_script(
        "spell_item_universal_remote",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_universal_remote),
    );
    let zandalarian_handler = AuraScriptHandlerLikeCpp::new(
        &[Ah::DoCheckProc, Ah::OnEffectProc],
        handle_zandalarian_charm,
    );
    reg.register_aura_script_with_args(
        "spell_item_unstable_power",
        zandalarian_handler,
        ScriptArgsLikeCpp::SpellId(SPELL_UNSTABLE_POWER_AURA_STACK),
    );
    reg.register_aura_script_with_args(
        "spell_item_restless_strength",
        zandalarian_handler,
        ScriptArgsLikeCpp::SpellId(SPELL_RESTLESS_STRENGTH_AURA_STACK),
    );
}

fn register_d1_aura_proc_removes(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;

    let remove_trigger_handler =
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectRemove], handle_remove_triggered_aura);
    reg.register_aura_script("spell_item_talisman_of_ascendance", remove_trigger_handler);
    reg.register_aura_script(
        "spell_item_battle_trance",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectRemove], handle_battle_trance),
    );
    reg.register_aura_script("spell_item_world_queller_focus", remove_trigger_handler);
    reg.register_aura_script("spell_item_water_strider", remove_trigger_handler);
    reg.register_aura_script("spell_item_brutal_kinship", remove_trigger_handler);
}

/// C++ `roll_chance_i(int chance)`: `chance > irand(0, 99)`.
pub(super) fn roll_chance_i(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    chance > rand::thread_rng().gen_range(0_i32..100_i32)
}

/// True iff the cast carries a non-empty `GetCastItem()` handle (`Load()` guard).
fn has_cast_item(ctx: &SpellScriptCtxLikeCpp<'_>) -> bool {
    ctx.cast_item_guid.is_some_and(|g| !g.is_empty())
        || ctx.cast_item_entry.is_some_and(|entry| entry != 0)
}

/// Build an aura-triggered `ScriptActionLikeCpp::CastSpell` with full trigger mask.
pub(super) fn aura_cast_simple(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}

/// Build an aura-triggered `ScriptActionLikeCpp::CastSpell` with `SPELLVALUE_BASE_POINT0`.
pub(super) fn aura_cast_with_bp0(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    bp0: i32,
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [Some(bp0), None, None],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}

/// Resolve an aura effect's DB2 `TriggerSpell` from static args, hook fields,
/// runtime scratch (`i32_slots[0]`), or an optional verified default spell ID.
pub(super) fn resolve_aura_trigger_spell(
    ctx: &AuraScriptCtxLikeCpp,
    allow_proc_spell_id: bool,
    min_amount_id: u32,
    default_spell: Option<u32>,
) -> Option<u32> {
    ctx.args
        .spell_id()
        .or_else(|| (allow_proc_spell_id && ctx.proc_spell_id > 0).then_some(ctx.proc_spell_id))
        .or_else(|| {
            u32::try_from(ctx.amount)
                .ok()
                .filter(|&id| id >= min_amount_id)
        })
        .or_else(|| {
            get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
                .and_then(|st| u32::try_from(st.i32_slots[0]).ok())
                .filter(|&id| id > 0)
        })
        .or(default_spell)
}

fn select_darkmoon_greatness_by_stats(str_v: f32, agi_v: f32, int_v: f32, vers_v: f32) -> u32 {
    let mut best = 0.0_f32;
    let mut trigger = SPELL_DARKMOON_CARD_STRENGTH;
    if str_v > best {
        best = str_v;
    }
    if agi_v > best {
        trigger = SPELL_DARKMOON_CARD_AGILITY;
        best = agi_v;
    }
    if int_v > best {
        trigger = SPELL_DARKMOON_CARD_INTELLECT;
        best = int_v;
    }
    if vers_v > best {
        trigger = SPELL_DARKMOON_CARD_VERSATILITY;
    }
    trigger
}

fn infer_darkmoon_greatness_spell(owner: &UnitScriptSnapshotLikeCpp) -> u32 {
    if owner.spell_power > owner.attack_power {
        return SPELL_DARKMOON_CARD_INTELLECT;
    }
    match owner.class_id {
        CLASS_MAGE | CLASS_WARLOCK | CLASS_PRIEST => SPELL_DARKMOON_CARD_INTELLECT,
        CLASS_HUNTER | CLASS_ROGUE | CLASS_MONK | CLASS_DEMON_HUNTER => SPELL_DARKMOON_CARD_AGILITY,
        CLASS_DRUID => {
            let feral_form = matches!(
                owner.shapeshift_form,
                FORM_CAT_FORM | FORM_BEAR_FORM | FORM_DIRE_BEAR_FORM
            );
            let feral_power = owner.power_type == PowerType::Energy as u8
                || owner.power_type == PowerType::Rage as u8;
            if feral_form || feral_power || owner.attack_power > owner.spell_power {
                SPELL_DARKMOON_CARD_AGILITY
            } else {
                SPELL_DARKMOON_CARD_INTELLECT
            }
        }
        CLASS_SHAMAN => {
            if owner.attack_power > owner.spell_power {
                SPELL_DARKMOON_CARD_AGILITY
            } else {
                SPELL_DARKMOON_CARD_INTELLECT
            }
        }
        _ => SPELL_DARKMOON_CARD_STRENGTH,
    }
}

/// `57345` — Darkmoon Card: Greatness (`spell_item_darkmoon_card_greatness`,
/// `spell_item.cpp:3605-3671`).
fn handle_darkmoon_card_greatness(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    ctx.prevent_default_action();

    let spell_trigger =
        get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
            .filter(|st| st.f32_slots.iter().any(|&v| v > 0.0))
            .map_or_else(
                || infer_darkmoon_greatness_spell(&ctx.owner),
                |st| {
                    select_darkmoon_greatness_by_stats(
                        st.f32_slots[0],
                        st.f32_slots[1],
                        st.f32_slots[2],
                        st.f32_slots[3],
                    )
                },
            );

    let owner_guid = ctx.owner.guid;
    let spell_id = ctx.spell_id;
    ctx.push_action(aura_cast_simple(
        owner_guid,
        owner_guid,
        spell_trigger,
        Some(spell_id),
    ));
}

/// `27522`, `40336` — Mana Drain (`spell_item_mana_drain`, `spell_item.cpp:3673-3709`).
fn handle_mana_drain(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();

    let caster_guid = ctx.owner.guid;
    if caster_guid.is_empty() {
        return;
    }
    let caster_alive = ctx.owner.is_alive;
    let target_guid = ctx
        .target
        .as_ref()
        .filter(|t| t.is_alive && !t.guid.is_empty())
        .map(|t| t.guid);
    let spell_id = ctx.spell_id;

    if caster_alive {
        ctx.push_action(aura_cast_simple(
            caster_guid,
            caster_guid,
            SPELL_MANA_DRAIN_ENERGIZE,
            Some(spell_id),
        ));
    }
    if let Some(target_guid) = target_guid {
        ctx.push_action(aura_cast_simple(
            caster_guid,
            target_guid,
            SPELL_MANA_DRAIN_LEECH,
            Some(spell_id),
        ));
    }
}

/// `51640` — Taunt Flag Targeting (`spell_item_taunt_flag_targeting`,
/// `spell_item.cpp:3711-3757`).
fn handle_taunt_flag_targeting(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            ctx.target_list.retain(|g| g.is_player() || g.is_corpse());
            if ctx.target_list.is_empty() {
                ctx.reject_cast(SpellCastResult::NoValidTargets as u8);
                return;
            }
            if ctx.target_list.len() > 1 {
                let idx = rand::thread_rng().gen_range(0..ctx.target_list.len());
                let chosen = ctx.target_list[idx];
                ctx.target_list.clear();
                ctx.target_list.push(chosen);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            let caster_guid = ctx.caster.guid;
            let Some(target_guid) = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty())
            else {
                return;
            };
            if caster_guid.is_empty() {
                return;
            }
            ctx.state.guid_slot = Some(target_guid);
            ctx.state.i32_slots[0] = EMOTE_PLANTS_FLAG;
            ctx.state.flag_bits |= 1;
            ctx.cast_triggered(caster_guid, target_guid, SPELL_TAUNT_FLAG);
        }
        _ => {}
    }
}

/// `29830` — Mirren's Drinking Hat (`spell_item_mirrens_drinking_hat`,
/// `spell_item.cpp:3759-3795`).
fn handle_mirrens_drinking_hat(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let spell_id = match rand::thread_rng().gen_range(1_u8..=6_u8) {
        1..=3 => SPELL_LOCH_MODAN_LAGER,
        4..=5 => SPELL_STOUTHAMMER_LITE,
        _ => SPELL_AERIE_PEAK_PALE_ALE,
    };
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

/// `13180` — Gnomish Mind Control Cap (`spell_item_mind_control_cap`,
/// `spell_item.cpp:3797-3836`).
fn handle_mind_control_cap(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !has_cast_item(ctx)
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
    if roll_chance_i(ROLL_CHANCE_NO_BACKFIRE) {
        let spell_id = if roll_chance_i(ROLL_CHANCE_DULLARD) {
            SPELL_DULLARD
        } else {
            SPELL_GNOMISH_MIND_CONTROL_CAP
        };
        ctx.cast_triggered(caster_guid, target_guid, spell_id);
    } else {
        // 5% backfire: target casts Mind Control Cap onto caster (`triggered = true`, no cast item).
        ctx.push_action(ScriptActionLikeCpp::CastSpell {
            caster: target_guid,
            target: caster_guid,
            spell_id: SPELL_GNOMISH_MIND_CONTROL_CAP,
            dest: None,
            triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
            bp: [None; 3],
            original_caster: None,
            triggering_aura_spell_id: None,
            cast_item_guid: None,
        });
    }
}

/// `8344` — Universal Remote (`spell_item_universal_remote`, `spell_item.cpp:3838-3878`).
fn handle_universal_remote(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !has_cast_item(ctx)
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
    let chance = rand::thread_rng().gen_range(0_u8..100_u8);
    let spell_id = if chance < 15 {
        SPELL_TARGET_LOCK
    } else if chance < 25 {
        SPELL_MOBILITY_MALFUNCTION
    } else {
        SPELL_CONTROL_MACHINE
    };
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, target_guid, spell_id);
}

/// `24658` / `24661` — Unstable Power & Restless Strength
/// (`spell_item_zandalarian_charm`, `spell_item.cpp:3880-3937`).
fn handle_zandalarian_charm(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            ctx.allow_proc = ctx.proc_spell_id != 0 && ctx.proc_spell_id != ctx.spell_id;
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
                return;
            }
            ctx.prevent_default_action();
            let Some(stack_spell_id) = ctx.args.spell_id() else {
                return;
            };
            ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                target: ctx.owner.guid,
                spell_id: stack_spell_id,
                caster_filter: None,
                delta: -1,
            });
        }
        _ => {}
    }
}

/// `spell_item_talisman_of_ascendance` (`28200`), `spell_item_world_queller_focus`
/// (`90900`), `spell_item_water_strider` (`118089`/`127271`/`127272`/`127274`/`127278`),
/// `spell_item_brutal_kinship` (`144671`/`145738`) (`spell_item.cpp:3950-4066`).
fn handle_remove_triggered_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let Some(remove_spell) = resolve_aura_trigger_spell(ctx, true, 1, None) else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: ctx.owner.guid,
        spell_id: remove_spell,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `45040` — Battle Trance (`spell_item_battle_trance`, `spell_item.cpp:3987-4004`).
fn handle_battle_trance(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let default_trigger =
        (ctx.spell_id == SPELL_BATTLE_TRANCE).then_some(SPELL_BATTLE_TRANCE_COMBAT_INSIGHT);
    let Some(remove_spell) = resolve_aura_trigger_spell(ctx, true, 1, default_trigger) else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: ctx.owner.guid,
        spell_id: remove_spell,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}
