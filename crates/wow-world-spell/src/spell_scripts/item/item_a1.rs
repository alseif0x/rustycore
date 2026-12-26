// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item `SpellScript` + `AuraScript` implementations (Shard A1 of A1..A3):
//! `spell_item_arcanite_dragonling` through
//! `spell_item_tiny_abomination_in_a_jar_hero` (`10` `ScriptName`s) plus
//! `SCRIPT_NAMES_A` (`34` exact names), `register_a`, and shared Shard-A
//! helpers (`spell_item.cpp:45-332`).

use rand::Rng;
use wow_constants::Class;
use wow_core::ObjectGuid;
use wow_data::spell::{PROC_SPELL_TYPE_HEAL_LIKE_CPP, PROC_SPELL_TYPE_NO_DMG_HEAL_LIKE_CPP};
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

// C++ `AuraRemoveMode::AURA_REMOVE_BY_DEFAULT` (`SpellAuraDefines.h:66`).
const AURA_REMOVE_BY_DEFAULT: u8 = 1;

/// C++ `DespawnOrUnsummon()` marker bit recorded in aura runtime state.
pub(super) const DESPAWN_REQUESTED_BIT: u32 = 1 << 0;

// C++ `Classes` discriminants (`SharedDefines.h`).
pub(super) const CLASS_WARRIOR: u8 = Class::Warrior as u8;
pub(super) const CLASS_PALADIN: u8 = Class::Paladin as u8;
pub(super) const CLASS_HUNTER: u8 = Class::Hunter as u8;
pub(super) const CLASS_ROGUE: u8 = Class::Rogue as u8;
pub(super) const CLASS_PRIEST: u8 = Class::Priest as u8;
pub(super) const CLASS_DEATH_KNIGHT: u8 = Class::DeathKnight as u8;
pub(super) const CLASS_SHAMAN: u8 = Class::Shaman as u8;
pub(super) const CLASS_MAGE: u8 = Class::Mage as u8;
pub(super) const CLASS_WARLOCK: u8 = Class::Warlock as u8;
pub(super) const CLASS_DRUID: u8 = Class::Druid as u8;

// `spell_item_trigger_spell` (`spell_item.cpp:45-51`).
const SPELL_ARCANITE_DRAGONLING: u32 = 19_804;
const SPELL_BATTLE_CHICKEN: u32 = 13_166;
const SPELL_MECHANICAL_DRAGONLING: u32 = 4_073;
const SPELL_MITHRIL_MECHANICAL_DRAGONLING: u32 = 12_749;

// `spell_item_aegis_of_preservation` (`spell_item.cpp:94-97`).
const SPELL_AEGIS_HEAL: u32 = 23_781;

// `spell_item_absorb_eye_of_grillok` (`spell_item.cpp:119-122`).
const SPELL_EYE_OF_GRILLOK: u32 = 38_495;

// `spell_item_blessing_of_faith` (`spell_item.cpp:149-155`).
const SPELL_BLESSING_OF_LOWER_CITY_DRUID: u32 = 37_878;
const SPELL_BLESSING_OF_LOWER_CITY_PALADIN: u32 = 37_879;
const SPELL_BLESSING_OF_LOWER_CITY_PRIEST: u32 = 37_880;
const SPELL_BLESSING_OF_LOWER_CITY_SHAMAN: u32 = 37_881;

// `spell_item_alchemist_stone` (`spell_item.cpp:205-209`).
const SPELL_ALCHEMIST_STONE_EXTRA_HEAL: u32 = 21_399;
const SPELL_ALCHEMIST_STONE_EXTRA_MANA: u32 = 21_400;
const SPELLFAMILY_POTION: i32 = 13;

// `spell_item_anger_capacitor` (`spell_item.cpp:265-270`).
const SPELL_MOTE_OF_ANGER: u32 = 71_432;
const SPELL_MANIFEST_ANGER_MAIN_HAND: u32 = 71_433;
const SPELL_MANIFEST_ANGER_OFF_HAND: u32 = 71_434;
const ANGER_CAPACITOR_NORMAL_STACKS: u32 = 8;
const ANGER_CAPACITOR_HEROIC_STACKS: u32 = 7;
const ANGER_CAPACITOR_OFFHAND_BIT: u32 = 1 << 0;

/// All `34` exact `ScriptName` registrations from Shard A of
/// `AddSC_item_spell_scripts()` (`spell_item.cpp:4648-4686`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_A: &[&str] = &[
    "spell_item_arcanite_dragonling",
    "spell_item_gnomish_battle_chicken",
    "spell_item_mechanical_dragonling",
    "spell_item_mithril_mechanical_dragonling",
    "spell_item_aegis_of_preservation",
    "spell_item_absorb_eye_of_grillok",
    "spell_item_blessing_of_faith",
    "spell_item_alchemist_stone",
    "spell_item_tiny_abomination_in_a_jar",
    "spell_item_tiny_abomination_in_a_jar_hero",
    "spell_item_arcane_shroud",
    "spell_item_aura_of_madness",
    "spell_item_dementia",
    "spell_item_brittle_armor",
    "spell_item_blessing_of_ancient_kings",
    "spell_item_valanyr_hammer_of_ancient_kings",
    "spell_item_deadly_precision",
    "spell_item_deadly_precision_dummy",
    "spell_item_deathbringers_will_normal",
    "spell_item_deathbringers_will_heroic",
    "spell_item_decahedral_dwarven_dice",
    "spell_item_goblin_bomb_dispenser",
    "spell_item_goblin_weather_machine",
    "spell_item_goblin_jumper_cables",
    "spell_item_goblin_jumper_cables_xl",
    "spell_item_gnomish_army_knife",
    "spell_item_desperate_defense",
    "spell_item_deviate_fish",
    "spell_item_party_time",
    "spell_item_dire_brew",
    "spell_item_discerning_eye_beast_dummy",
    "spell_item_echoes_of_light",
    "spell_item_extract_gas",
    "spell_item_fate_rune_of_unsurpassed_vigor",
];

/// Register all `34` Shard-A item `ScriptName` bindings (`item_a1`..=`item_a3`)
/// into `reg`.
pub(crate) fn register_a(reg: &mut SpellScriptRegistryLikeCpp) {
    register_a1(reg);
    super::item_a2::register_a2(reg);
    super::item_a3::register_a3(reg);
}

fn register_a1(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    for (name, triggered_spell_id) in [
        ("spell_item_arcanite_dragonling", SPELL_ARCANITE_DRAGONLING),
        ("spell_item_gnomish_battle_chicken", SPELL_BATTLE_CHICKEN),
        (
            "spell_item_mechanical_dragonling",
            SPELL_MECHANICAL_DRAGONLING,
        ),
        (
            "spell_item_mithril_mechanical_dragonling",
            SPELL_MITHRIL_MECHANICAL_DRAGONLING,
        ),
    ] {
        reg.register_spell_script_with_args(
            name,
            SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_item_trigger_spell),
            ScriptArgsLikeCpp::SpellId(triggered_spell_id),
        );
    }

    reg.register_aura_script(
        "spell_item_aegis_of_preservation",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_aegis_of_preservation),
    );
    reg.register_aura_script(
        "spell_item_absorb_eye_of_grillok",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_absorb_eye_of_grillok),
    );
    reg.register_spell_script(
        "spell_item_blessing_of_faith",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_blessing_of_faith),
    );
    reg.register_aura_script(
        "spell_item_alchemist_stone",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckProc, Ah::OnEffectProc], handle_alchemist_stone),
    );
    for (name, stacks) in [
        (
            "spell_item_tiny_abomination_in_a_jar",
            ANGER_CAPACITOR_NORMAL_STACKS,
        ),
        (
            "spell_item_tiny_abomination_in_a_jar_hero",
            ANGER_CAPACITOR_HEROIC_STACKS,
        ),
    ] {
        reg.register_aura_script_with_args(
            name,
            AuraScriptHandlerLikeCpp::new(
                &[Ah::OnEffectProc, Ah::AfterEffectRemove],
                handle_anger_capacitor,
            ),
            ScriptArgsLikeCpp::U32(stacks),
        );
    }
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

/// Construct a [`ScriptActionLikeCpp::CastSpell`] action from an `AuraScript` hook.
pub(super) fn aura_cast_action(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
    bp0: Option<i32>,
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [bp0, None, None],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}

const fn is_healing_potion_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        439 | 440
            | 441
            | 2_024
            | 4_042
            | 17_534
            | 21_394
            | 22_729
            | 28_495
            | 28_507
            | 28_517
            | 43_185
            | 45_051
            | 53_750
            | 53_760
            | 67_489
    )
}

const fn is_mana_potion_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        437 | 438
            | 2_023
            | 11_903
            | 17_530
            | 17_531
            | 21_393
            | 28_499
            | 41_618
            | 43_186
            | 53_755
            | 67_490
    )
}

/// `spell_item_trigger_spell` (`spell_item.cpp:54-92`):
/// `23074` Arcanite Dragonling, `23133` Gnomish Battle Chicken,
/// `23076` Mechanical Dragonling, `23075` Mithril Mechanical Dragonling.
fn handle_item_trigger_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let Some(triggered_spell_id) = ctx.args.spell_id().filter(|&id| id > 0) else {
        return;
    };
    if ctx.cast_item_guid.is_none() && ctx.cast_item_entry.is_none() {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    ctx.cast_triggered(caster_guid, caster_guid, triggered_spell_id);
}

/// `23780` - Aegis of Preservation (`spell_item.cpp:99-117`).
fn handle_aegis_of_preservation(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 1 {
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
        SPELL_AEGIS_HEAL,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        Some(ctx.spell_id),
    ));
}

/// `38554` - Absorb Eye of Grillok (`spell_item.cpp:124-147`).
fn handle_absorb_eye_of_grillok(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let caster_guid = ctx.caster_guid;
    let owner_guid = ctx.owner.guid;
    if caster_guid.is_empty() || !ctx.owner.is_creature || owner_guid.is_empty() {
        return;
    }
    ctx.push_action(aura_cast_action(
        caster_guid,
        caster_guid,
        SPELL_EYE_OF_GRILLOK,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        Some(ctx.spell_id),
    ));
    ctx.with_runtime_state_mut(|st| {
        st.flag_bits |= DESPAWN_REQUESTED_BIT;
        st.guid_slots[0] = Some(owner_guid);
    });
}

/// `37877` - Blessing of Faith (`spell_item.cpp:157-203`).
fn handle_blessing_of_faith(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_class) = ctx
        .target
        .as_ref()
        .filter(|target| !target.guid.is_empty())
        .map(|target| target.class_id)
    else {
        return;
    };
    let spell_id = match target_class {
        CLASS_DRUID => SPELL_BLESSING_OF_LOWER_CITY_DRUID,
        CLASS_PALADIN => SPELL_BLESSING_OF_LOWER_CITY_PALADIN,
        CLASS_PRIEST => SPELL_BLESSING_OF_LOWER_CITY_PRIEST,
        CLASS_SHAMAN => SPELL_BLESSING_OF_LOWER_CITY_SHAMAN,
        _ => return,
    };
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

fn resolve_alchemist_stone_spell(ctx: &AuraScriptCtxLikeCpp) -> Option<u32> {
    if is_healing_potion_spell(ctx.proc_spell_id) {
        return Some(SPELL_ALCHEMIST_STONE_EXTRA_HEAL);
    }
    if is_mana_potion_spell(ctx.proc_spell_id) {
        return Some(SPELL_ALCHEMIST_STONE_EXTRA_MANA);
    }
    if ctx.amount != SPELLFAMILY_POTION {
        return None;
    }
    if (ctx.proc_type_mask & PROC_SPELL_TYPE_HEAL_LIKE_CPP) != 0 || ctx.proc_heal > 0 {
        Some(SPELL_ALCHEMIST_STONE_EXTRA_HEAL)
    } else if (ctx.proc_type_mask & PROC_SPELL_TYPE_NO_DMG_HEAL_LIKE_CPP) != 0
        || ctx.proc_damage > 0
    {
        Some(SPELL_ALCHEMIST_STONE_EXTRA_MANA)
    } else {
        None
    }
}

/// `17619` - Alchemist Stone (`spell_item.cpp:220-263`).
fn handle_alchemist_stone(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            let is_potion = ctx.proc_spell_id != 0
                && (is_healing_potion_spell(ctx.proc_spell_id)
                    || is_mana_potion_spell(ctx.proc_spell_id)
                    || ctx.amount == SPELLFAMILY_POTION);
            if !is_potion {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            ctx.prevent_default_action();
            let Some(spell_id) = resolve_alchemist_stone_spell(ctx) else {
                return;
            };
            let caster_guid = ctx
                .target
                .as_ref()
                .map(|target| target.guid)
                .filter(|guid| !guid.is_empty())
                .unwrap_or(ctx.owner.guid);
            if caster_guid.is_empty() {
                return;
            }
            let base_amount = if ctx.proc_damage > 0 {
                ctx.proc_damage
            } else {
                ctx.proc_heal
            };
            let amount =
                i32::try_from(u64::from(base_amount).saturating_mul(40) / 100).unwrap_or(i32::MAX);
            ctx.push_action(aura_cast_action(
                caster_guid,
                ObjectGuid::EMPTY,
                spell_id,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                Some(amount),
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}

/// `71406` / `71545` - Anger Capacitor (`spell_item_anger_capacitor`,
/// `spell_item.cpp:277-332`).
fn handle_anger_capacitor(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectProc => {
            ctx.prevent_default_action();
            let target_guid = ctx
                .target
                .as_ref()
                .map_or(ObjectGuid::EMPTY, |target| target.guid);
            let stacks_after = ctx.owner.aura_stacks(SPELL_MOTE_OF_ANGER).saturating_add(1);
            let required_stacks = u8::try_from(
                ctx.args
                    .as_u32()
                    .unwrap_or(ANGER_CAPACITOR_NORMAL_STACKS)
                    .max(1),
            )
            .unwrap_or(8);

            ctx.push_action(aura_cast_action(
                owner_guid,
                ObjectGuid::EMPTY,
                SPELL_MOTE_OF_ANGER,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                None,
                None,
            ));
            if stacks_after < required_stacks {
                return;
            }
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: SPELL_MOTE_OF_ANGER,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
            let has_offhand = ctx.owner.is_player
                && (ctx.amount > 0
                    || get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid)
                        .is_some_and(|st| (st.flag_bits & ANGER_CAPACITOR_OFFHAND_BIT) != 0));
            let manifest_spell = if has_offhand && roll_chance_i32(50) {
                SPELL_MANIFEST_ANGER_OFF_HAND
            } else {
                SPELL_MANIFEST_ANGER_MAIN_HAND
            };
            ctx.push_action(aura_cast_action(
                owner_guid,
                target_guid,
                manifest_spell,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                None,
                Some(ctx.spell_id),
            ));
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: SPELL_MOTE_OF_ANGER,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}
