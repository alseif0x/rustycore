// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item `SpellScript` + `AuraScript` implementations (Shard A2 of A1..A3):
//! `spell_item_arcane_shroud` through `spell_item_goblin_bomb_dispenser`
//! (`12` `ScriptName`s, `spell_item.cpp:334-740`).

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::item_a1::{
    CLASS_DEATH_KNIGHT, CLASS_DRUID, CLASS_HUNTER, CLASS_MAGE, CLASS_PALADIN, CLASS_PRIEST,
    CLASS_ROGUE, CLASS_SHAMAN, CLASS_WARLOCK, CLASS_WARRIOR, aura_cast_action, roll_chance_i32,
};

// `spell_item_aura_of_madness` / `spell_item_dementia` (`spell_item.cpp:350-366`).
const SPELL_SOCIOPATH: u32 = 39_511;
const SPELL_DELUSIONAL: u32 = 40_997;
const SPELL_KLEPTOMANIA: u32 = 40_998;
const SPELL_MEGALOMANIA: u32 = 40_999;
const SPELL_PARANOIA: u32 = 41_002;
const SPELL_MANIC: u32 = 41_005;
const SPELL_NARCISSISM: u32 = 41_009;
const SPELL_MARTYR_COMPLEX: u32 = 41_011;
const SPELL_DEMENTIA: u32 = 41_404;
const SPELL_DEMENTIA_POS: u32 = 41_406;
const SPELL_DEMENTIA_NEG: u32 = 41_409;
const SAY_MADNESS: i32 = 21_954;

// `spell_item_brittle_armor` (`spell_item.cpp:458-461`).
const SPELL_BRITTLE_ARMOR: u32 = 24_575;

// `spell_item_blessing_of_ancient_kings` (`spell_item.cpp:482-485`).
const SPELL_PROTECTION_OF_ANCIENT_KINGS: u32 = 64_413;
const VALANYR_SHIELD_PCT: i32 = 15;
const VALANYR_SHIELD_MAX_ABSORB: i32 = 20_000;
const VALANYR_SHIELD_DURATION_MS: i32 = 8_000;

// `spell_item_deadly_precision` / `spell_item_deadly_precision_dummy` (`spell_item.cpp:545-548`).
const SPELL_DEADLY_PRECISION: u32 = 71_564;
const DEADLY_PRECISION_STACK_AMOUNT: u8 = 5;
const DEADLY_PRECISION_DURATION_MS: i32 = 20_000;

// `spell_item_deathbringers_will` (`spell_item.cpp:587-600`).
const SPELL_STRENGTH_OF_THE_TAUNKA: i32 = 71_484;
const SPELL_AGILITY_OF_THE_VRYKUL: i32 = 71_485;
const SPELL_POWER_OF_THE_TAUNKA: i32 = 71_486;
const SPELL_AIM_OF_THE_IRON_DWARVES: i32 = 71_491;
const SPELL_SPEED_OF_THE_VRYKUL: i32 = 71_492;

const SPELL_AGILITY_OF_THE_VRYKUL_HERO: i32 = 71_556;
const SPELL_POWER_OF_THE_TAUNKA_HERO: i32 = 71_558;
const SPELL_AIM_OF_THE_IRON_DWARVES_HERO: i32 = 71_559;
const SPELL_SPEED_OF_THE_VRYKUL_HERO: i32 = 71_560;
const SPELL_STRENGTH_OF_THE_TAUNKA_HERO: i32 = 71_561;

const DEATHBRINGERS_WILL_NORMAL_ARGS: &[i32] = &[
    SPELL_STRENGTH_OF_THE_TAUNKA,
    SPELL_AGILITY_OF_THE_VRYKUL,
    SPELL_POWER_OF_THE_TAUNKA,
    SPELL_AIM_OF_THE_IRON_DWARVES,
    SPELL_SPEED_OF_THE_VRYKUL,
];
const DEATHBRINGERS_WILL_HEROIC_ARGS: &[i32] = &[
    SPELL_STRENGTH_OF_THE_TAUNKA_HERO,
    SPELL_AGILITY_OF_THE_VRYKUL_HERO,
    SPELL_POWER_OF_THE_TAUNKA_HERO,
    SPELL_AIM_OF_THE_IRON_DWARVES_HERO,
    SPELL_SPEED_OF_THE_VRYKUL_HERO,
];

// `spell_item_decahedral_dwarven_dice` (`spell_item.cpp:683-707`).
const TEXT_DECAHEDRAL_DWARVEN_DICE: i32 = 26_147;
const DICE_ROLL_MIN: i32 = 1;
const DICE_ROLL_MAX: i32 = 100;
const DICE_EMOTE_AND_ROLL_BIT: u32 = 1 << 0;

// `spell_item_goblin_bomb_dispenser` (`spell_item.cpp:716-720`).
const SPELL_SUMMON_GOBLIN_BOMB: u32 = 13_258;
const SPELL_MALFUNCTION_EXPLOSION: u32 = 13_261;

// Exact C++ `spell_item_aura_of_madness` per-class spell pools (`spell_item.cpp:390-416`).
const MADNESS_MELEE_SPELLS: &[u32] = &[
    SPELL_SOCIOPATH,
    SPELL_DELUSIONAL,
    SPELL_KLEPTOMANIA,
    SPELL_PARANOIA,
    SPELL_MANIC,
    SPELL_MARTYR_COMPLEX,
];
const MADNESS_HYBRID_SPELLS: &[u32] = &[
    SPELL_SOCIOPATH,
    SPELL_DELUSIONAL,
    SPELL_KLEPTOMANIA,
    SPELL_MEGALOMANIA,
    SPELL_PARANOIA,
    SPELL_MANIC,
    SPELL_NARCISSISM,
    SPELL_MARTYR_COMPLEX,
    SPELL_DEMENTIA,
];
const MADNESS_HUNTER_SPELLS: &[u32] = &[
    SPELL_DELUSIONAL,
    SPELL_MEGALOMANIA,
    SPELL_PARANOIA,
    SPELL_MANIC,
    SPELL_NARCISSISM,
    SPELL_MARTYR_COMPLEX,
    SPELL_DEMENTIA,
];
const MADNESS_CASTER_SPELLS: &[u32] = &[
    SPELL_MEGALOMANIA,
    SPELL_PARANOIA,
    SPELL_MANIC,
    SPELL_NARCISSISM,
    SPELL_MARTYR_COMPLEX,
    SPELL_DEMENTIA,
];

/// Register all `12` Shard-A2 item `ScriptName` bindings into `reg`.
pub(super) fn register_a2(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_item_arcane_shroud",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_arcane_shroud),
    );
    reg.register_aura_script(
        "spell_item_aura_of_madness",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_aura_of_madness),
    );
    reg.register_aura_script(
        "spell_item_dementia",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_dementia),
    );
    reg.register_spell_script(
        "spell_item_brittle_armor",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_brittle_armor),
    );
    reg.register_aura_script(
        "spell_item_blessing_of_ancient_kings",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc],
            handle_blessing_of_ancient_kings,
        ),
    );
    reg.register_aura_script(
        "spell_item_valanyr_hammer_of_ancient_kings",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckProc], handle_valanyr_hammer_of_ancient_kings),
    );
    reg.register_aura_script(
        "spell_item_deadly_precision",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_deadly_precision),
    );
    reg.register_spell_script(
        "spell_item_deadly_precision_dummy",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_deadly_precision_dummy),
    );
    for (name, args) in [
        (
            "spell_item_deathbringers_will_normal",
            DEATHBRINGERS_WILL_NORMAL_ARGS,
        ),
        (
            "spell_item_deathbringers_will_heroic",
            DEATHBRINGERS_WILL_HEROIC_ARGS,
        ),
    ] {
        reg.register_aura_script_with_args(
            name,
            AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_deathbringers_will),
            ScriptArgsLikeCpp::Custom(args),
        );
    }
    reg.register_spell_script(
        "spell_item_decahedral_dwarven_dice",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_decahedral_dwarven_dice),
    );
    reg.register_spell_script(
        "spell_item_goblin_bomb_dispenser",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_goblin_bomb_dispenser),
    );
}

fn calculate_pct_i32(base: i32, pct: i32) -> i32 {
    let val = i64::from(base).saturating_mul(i64::from(pct)) / 100;
    i32::try_from(val).unwrap_or(if val < 0 { i32::MIN } else { i32::MAX })
}

const fn madness_spells_for_class(class_id: u8) -> &'static [u32] {
    match class_id {
        CLASS_WARRIOR | CLASS_ROGUE | CLASS_DEATH_KNIGHT => MADNESS_MELEE_SPELLS,
        CLASS_PALADIN | CLASS_DRUID => MADNESS_HYBRID_SPELLS,
        CLASS_HUNTER => MADNESS_HUNTER_SPELLS,
        CLASS_PRIEST | CLASS_SHAMAN | CLASS_MAGE | CLASS_WARLOCK => MADNESS_CASTER_SPELLS,
        _ => &[],
    }
}

/// `26400` - Arcane Shroud (`spell_item.cpp:334-348`).
fn handle_arcane_shroud(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 0 {
        return;
    }
    let diff = i32::from(ctx.owner.level) - 60;
    if diff > 0 {
        ctx.amount = ctx.amount.saturating_add(diff.saturating_mul(2));
    }
}

/// `39446` - Aura of Madness (`spell_item.cpp:369-431`).
fn handle_aura_of_madness(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    let spells = madness_spells_for_class(ctx.owner.class_id);
    if spells.is_empty() {
        return;
    }
    let spell_id = spells[rand::thread_rng().gen_range(0..spells.len())];
    ctx.push_action(aura_cast_action(
        owner_guid,
        owner_guid,
        spell_id,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        Some(ctx.spell_id),
    ));
    if roll_chance_i32(10) {
        ctx.with_runtime_state_mut(|st| {
            st.i32_slots[0] = SAY_MADNESS;
            st.flag_bits |= 1;
        });
    }
}

/// `41404` - Dementia (`spell_item.cpp:433-455`).
fn handle_dementia(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    let spell_id = if rand::thread_rng().gen_bool(0.5) {
        SPELL_DEMENTIA_POS
    } else {
        SPELL_DEMENTIA_NEG
    };
    ctx.push_action(aura_cast_action(
        owner_guid,
        owner_guid,
        spell_id,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        Some(ctx.spell_id),
    ));
}

/// `24590` - Brittle Armor (`spell_item.cpp:463-479`).
fn handle_brittle_armor(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
        target: target_guid,
        spell_id: SPELL_BRITTLE_ARMOR,
        caster_filter: None,
        delta: -1,
    });
}

fn apply_valanyr_shield(
    ctx: &mut AuraScriptCtxLikeCpp,
    target_guid: ObjectGuid,
    has_protection: bool,
    absorb: i32,
) {
    let owner_guid = ctx.owner.guid;
    if has_protection {
        let existing = get_aura_script_state_like_cpp(
            target_guid,
            SPELL_PROTECTION_OF_ANCIENT_KINGS,
            owner_guid,
        )
        .filter(|st| (st.flag_bits & 1) != 0)
        .map_or_else(|| ctx.amount.max(0), |st| st.i32_slots[0].max(0));
        let new_amount = existing
            .saturating_add(absorb)
            .min(VALANYR_SHIELD_MAX_ABSORB);
        with_aura_script_state_mut_like_cpp(
            target_guid,
            SPELL_PROTECTION_OF_ANCIENT_KINGS,
            owner_guid,
            |st| {
                st.i32_slots[0] = new_amount;
                st.flag_bits |= 1;
            },
        );
        ctx.push_action(ScriptActionLikeCpp::ChangeAuraEffectAmount {
            target: target_guid,
            spell_id: SPELL_PROTECTION_OF_ANCIENT_KINGS,
            effect_index: 0,
            new_amount,
        });
        ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
            target: target_guid,
            spell_id: SPELL_PROTECTION_OF_ANCIENT_KINGS,
            caster_filter: Some(owner_guid),
            duration_ms: VALANYR_SHIELD_DURATION_MS,
            refresh_max: false,
        });
    } else {
        with_aura_script_state_mut_like_cpp(
            target_guid,
            SPELL_PROTECTION_OF_ANCIENT_KINGS,
            owner_guid,
            |st| {
                st.i32_slots[0] = absorb;
                st.flag_bits |= 1;
            },
        );
        ctx.push_action(aura_cast_action(
            owner_guid,
            target_guid,
            SPELL_PROTECTION_OF_ANCIENT_KINGS,
            TRIGGERED_FULL_MASK_LIKE_CPP,
            Some(absorb),
            Some(ctx.spell_id),
        ));
    }
}

/// `64411` - Blessing of Ancient Kings (`spell_item.cpp:487-529`).
fn handle_blessing_of_ancient_kings(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx
                .target
                .as_ref()
                .is_none_or(|target| target.guid.is_empty())
            {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            ctx.prevent_default_action();
            let Some((target_guid, has_protection)) = ctx.target.as_ref().and_then(|target| {
                (!target.guid.is_empty()).then(|| {
                    (
                        target.guid,
                        target.has_aura(SPELL_PROTECTION_OF_ANCIENT_KINGS),
                    )
                })
            }) else {
                return;
            };
            if ctx.proc_heal == 0 || ctx.owner.guid.is_empty() {
                return;
            }
            let heal_i32 = i32::try_from(ctx.proc_heal).unwrap_or(i32::MAX);
            let absorb = calculate_pct_i32(heal_i32, VALANYR_SHIELD_PCT);
            apply_valanyr_shield(ctx, target_guid, has_protection, absorb);
        }
        _ => {}
    }
}

/// `64415` - Val'anyr Hammer of Ancient Kings Equip Effect (`spell_item.cpp:531-543`).
fn handle_valanyr_hammer_of_ancient_kings(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::DoCheckProc {
        return;
    }
    if ctx.proc_heal == 0 {
        ctx.allow_proc = false;
    }
}

/// `71564` - Deadly Precision (`spell_item.cpp:550-563`).
fn handle_deadly_precision(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
        target: owner_guid,
        spell_id: ctx.spell_id,
        caster_filter: Some(owner_guid),
        delta: -1,
    });
}

/// `71563` - Deadly Precision Dummy (`spell_item.cpp:565-585`).
fn handle_deadly_precision_dummy(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let stacks = u8::try_from(ctx.effect_value)
        .ok()
        .filter(|&count| count > 0)
        .unwrap_or(DEADLY_PRECISION_STACK_AMOUNT);
    ctx.push_action(ScriptActionLikeCpp::AddAura {
        caster: caster_guid,
        target: caster_guid,
        spell_id: SPELL_DEADLY_PRECISION,
        duration_ms: Some(DEADLY_PRECISION_DURATION_MS),
        stacks: Some(stacks),
    });
}

/// `71519` / `71562` - Deathbringer's Will (`spell_item_deathbringers_will`,
/// `spell_item.cpp:607-678`).
fn handle_deathbringers_will(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    let [strength, agility, attack_power, critical, haste] = ctx.args.as_custom() else {
        return;
    };
    let pool: [i32; 3] = match ctx.owner.class_id {
        CLASS_WARRIOR | CLASS_PALADIN | CLASS_DEATH_KNIGHT => [*strength, *critical, *haste],
        CLASS_HUNTER => [*agility, *critical, *attack_power],
        CLASS_ROGUE | CLASS_SHAMAN => [*agility, *haste, *attack_power],
        CLASS_DRUID => [*strength, *agility, *haste],
        _ => return,
    };
    let chosen = pool[rand::thread_rng().gen_range(0..pool.len())];
    let Ok(spell_id) = u32::try_from(chosen) else {
        return;
    };
    ctx.push_action(aura_cast_action(
        owner_guid,
        owner_guid,
        spell_id,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        Some(ctx.spell_id),
    ));
}

/// `47770` - Roll Dice (`spell_item_decahedral_dwarven_dice`,
/// `spell_item.cpp:680-714`).
fn handle_decahedral_dwarven_dice(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let target_guid = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty());
    let roll = rand::thread_rng().gen_range(DICE_ROLL_MIN..=DICE_ROLL_MAX);
    ctx.state.i32_slots[0] = TEXT_DECAHEDRAL_DWARVEN_DICE;
    ctx.state.i32_slots[1] = roll;
    ctx.state.i32_slots[2] = DICE_ROLL_MIN;
    ctx.state.i32_slots[3] = DICE_ROLL_MAX;
    ctx.state.guid_slot = target_guid;
    ctx.state.flag_bits |= DICE_EMOTE_AND_ROLL_BIT;
}

/// `23134` - Goblin Bomb (`spell_item_goblin_bomb_dispenser`,
/// `spell_item.cpp:722-740`).
fn handle_goblin_bomb_dispenser(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    if ctx.cast_item_guid.is_none() && ctx.cast_item_entry.is_none() {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let spell_id = if roll_chance_i32(95) {
        SPELL_SUMMON_GOBLIN_BOMB
    } else {
        SPELL_MALFUNCTION_EXPLOSION
    };
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}
