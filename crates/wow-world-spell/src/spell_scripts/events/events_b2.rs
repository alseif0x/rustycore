// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Event `SpellScript` + `AuraScript` implementations (Shard B2: all `22`
//! `ScriptName` registrations from `pilgrims_bounty.cpp`).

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

use super::events_b1::{
    AURA_REMOVE_BY_DEFAULT, aura_cast_triggered, aura_remove_default, unit_aura_count,
};

// C++ `enum PilgrimsBountyBuffFood` (`pilgrims_bounty.cpp:27-35`).
const SPELL_WELL_FED_AP_TRIGGER: u32 = 65_414;
const SPELL_WELL_FED_ZM_TRIGGER: u32 = 65_412;
const SPELL_WELL_FED_HIT_TRIGGER: u32 = 65_416;
const SPELL_WELL_FED_HASTE_TRIGGER: u32 = 65_410;
const SPELL_WELL_FED_SPIRIT_TRIGGER: u32 = 65_415;
const BUFF_FOOD_HANDLED_BIT: u32 = 1 << 0;

// C++ `enum FeastOnSpells` (`pilgrims_bounty.cpp:65-78`).
const FEAST_ON_TURKEY: u32 = 61_784;
const FEAST_ON_CRANBERRIES: u32 = 61_785;
const FEAST_ON_SWEET_POTATOES: u32 = 61_786;
const FEAST_ON_PIE: u32 = 61_787;
const FEAST_ON_STUFFING: u32 = 61_788;
const SPELL_CRANBERRY_HELPINS: u32 = 61_841;
const SPELL_TURKEY_HELPINS: u32 = 61_842;
const SPELL_STUFFING_HELPINS: u32 = 61_843;
const SPELL_SWEET_POTATO_HELPINS: u32 = 61_844;
const SPELL_PIE_HELPINS: u32 = 61_845;
const SPELL_ON_PLATE_EAT_VISUAL: u32 = 61_826;

// Canonical `EFFECT_0.CalcValue()` (`Can Eat` chair auras) for `61804..=61808`.
const SPELL_CAN_EAT_CRANBERRIES: u32 = 61_798;
const SPELL_CAN_EAT_PIE: u32 = 61_799;
const SPELL_CAN_EAT_STUFFING: u32 = 61_800;
const SPELL_CAN_EAT_TURKEY: u32 = 61_801;
const SPELL_CAN_EAT_SWEET_POTATOES: u32 = 61_802;

// C++ `enum TheTurkinator` (`pilgrims_bounty.cpp:142-150`).
const SPELL_KILL_COUNTER_VISUAL: u32 = 62_015;
const SPELL_KILL_COUNTER_VISUAL_MAX: u32 = 62_021;
const EMOTE_TURKEY_HUNTER: i32 = 0;
const EMOTE_TURKEY_DOMINATION: i32 = 1;
const EMOTE_TURKEY_SLAUGHTER: i32 = 2;
const EMOTE_TURKEY_TRIUMPH: i32 = 3;
const TURKEY_TRACKER_TALK_BIT: u32 = 1 << 0;

// C++ `enum SpiritOfSharing` (`pilgrims_bounty.cpp:202-205`).
const SPELL_THE_SPIRIT_OF_SHARING: u32 = 61_849;

// C++ `enum BountifulTableMisc` (`pilgrims_bounty.cpp:257-287`).
const NPC_BOUNTIFUL_TABLE: u32 = 32_823;
const SPELL_ON_PLATE_TURKEY: u32 = 61_928;
const SPELL_ON_PLATE_CRANBERRIES: u32 = 61_925;
const SPELL_ON_PLATE_STUFFING: u32 = 61_927;
const SPELL_ON_PLATE_SWEET_POTATOES: u32 = 61_929;
const SPELL_ON_PLATE_PIE: u32 = 61_926;
const SPELL_PASS_THE_TURKEY: u32 = 66_373;
const SPELL_PASS_THE_CRANBERRIES: u32 = 66_372;
const SPELL_PASS_THE_STUFFING: u32 = 66_375;
const SPELL_PASS_THE_SWEET_POTATOES: u32 = 66_376;
const SPELL_PASS_THE_PIE: u32 = 66_374;
const SPELL_ON_PLATE_VISUAL_PIE: u32 = 61_825;
const SPELL_ON_PLATE_VISUAL_CRANBERRIES: u32 = 61_821;
const SPELL_ON_PLATE_VISUAL_POTATOES: u32 = 61_824;
const SPELL_ON_PLATE_VISUAL_TURKEY: u32 = 61_822;
const SPELL_ON_PLATE_VISUAL_STUFFING: u32 = 61_823;
const SPELL_A_SERVING_OF_CRANBERRIES_PLATE: u32 = 61_833;
const SPELL_A_SERVING_OF_TURKEY_PLATE: u32 = 61_835;
const SPELL_A_SERVING_OF_STUFFING_PLATE: u32 = 61_836;
const SPELL_A_SERVING_OF_SWEET_POTATOES_PLATE: u32 = 61_837;
const SPELL_A_SERVING_OF_PIE_PLATE: u32 = 61_838;
const SPELL_A_SERVING_OF_CRANBERRIES_CHAIR: u32 = 61_804;
const SPELL_A_SERVING_OF_TURKEY_CHAIR: u32 = 61_807;
const SPELL_A_SERVING_OF_STUFFING_CHAIR: u32 = 61_806;
const SPELL_A_SERVING_OF_SWEET_POTATOES_CHAIR: u32 = 61_808;
const SPELL_A_SERVING_OF_PIE_CHAIR: u32 = 61_805;

/// `SpellCastScriptStateLikeCpp::flag_bits` marker indicating the Food Fight
/// player target sits on a different Bountiful Table than the caster chair.
const ON_PLATE_DIFFERENT_TABLE_BIT: u32 = 1 << 0;

const BUFF_FOOD_BINDINGS: &[(&str, u32)] = &[
    ("spell_gen_slow_roasted_turkey", SPELL_WELL_FED_AP_TRIGGER),
    ("spell_gen_cranberry_chutney", SPELL_WELL_FED_ZM_TRIGGER),
    ("spell_gen_spice_bread_stuffing", SPELL_WELL_FED_HIT_TRIGGER),
    ("spell_gen_pumpkin_pie", SPELL_WELL_FED_SPIRIT_TRIGGER),
    (
        "spell_gen_candied_sweet_potato",
        SPELL_WELL_FED_HASTE_TRIGGER,
    ),
];

const WELL_FED_BINDINGS: &[(&str, u32)] = &[
    (
        "spell_pilgrims_bounty_well_fed_turkey",
        SPELL_WELL_FED_AP_TRIGGER,
    ),
    (
        "spell_pilgrims_bounty_well_fed_cranberry",
        SPELL_WELL_FED_ZM_TRIGGER,
    ),
    (
        "spell_pilgrims_bounty_well_fed_stuffing",
        SPELL_WELL_FED_HIT_TRIGGER,
    ),
    (
        "spell_pilgrims_bounty_well_fed_sweet_potatoes",
        SPELL_WELL_FED_HASTE_TRIGGER,
    ),
    (
        "spell_pilgrims_bounty_well_fed_pie",
        SPELL_WELL_FED_SPIRIT_TRIGGER,
    ),
];

const ON_PLATE_BINDINGS: &[(&str, u32, u32, u32, u32)] = &[
    (
        "spell_pilgrims_bounty_on_plate_turkey",
        SPELL_ON_PLATE_TURKEY,
        SPELL_PASS_THE_TURKEY,
        SPELL_ON_PLATE_VISUAL_TURKEY,
        SPELL_A_SERVING_OF_TURKEY_CHAIR,
    ),
    (
        "spell_pilgrims_bounty_on_plate_cranberries",
        SPELL_ON_PLATE_CRANBERRIES,
        SPELL_PASS_THE_CRANBERRIES,
        SPELL_ON_PLATE_VISUAL_CRANBERRIES,
        SPELL_A_SERVING_OF_CRANBERRIES_CHAIR,
    ),
    (
        "spell_pilgrims_bounty_on_plate_stuffing",
        SPELL_ON_PLATE_STUFFING,
        SPELL_PASS_THE_STUFFING,
        SPELL_ON_PLATE_VISUAL_STUFFING,
        SPELL_A_SERVING_OF_STUFFING_CHAIR,
    ),
    (
        "spell_pilgrims_bounty_on_plate_sweet_potatoes",
        SPELL_ON_PLATE_SWEET_POTATOES,
        SPELL_PASS_THE_SWEET_POTATOES,
        SPELL_ON_PLATE_VISUAL_POTATOES,
        SPELL_A_SERVING_OF_SWEET_POTATOES_CHAIR,
    ),
    (
        "spell_pilgrims_bounty_on_plate_pie",
        SPELL_ON_PLATE_PIE,
        SPELL_PASS_THE_PIE,
        SPELL_ON_PLATE_VISUAL_PIE,
        SPELL_A_SERVING_OF_PIE_CHAIR,
    ),
];

const A_SERVING_OF_BINDINGS: &[(&str, u32)] = &[
    (
        "spell_pilgrims_bounty_a_serving_of_cranberries",
        SPELL_A_SERVING_OF_CRANBERRIES_PLATE,
    ),
    (
        "spell_pilgrims_bounty_a_serving_of_turkey",
        SPELL_A_SERVING_OF_TURKEY_PLATE,
    ),
    (
        "spell_pilgrims_bounty_a_serving_of_stuffing",
        SPELL_A_SERVING_OF_STUFFING_PLATE,
    ),
    (
        "spell_pilgrims_bounty_a_serving_of_potatoes",
        SPELL_A_SERVING_OF_SWEET_POTATOES_PLATE,
    ),
    (
        "spell_pilgrims_bounty_a_serving_of_pie",
        SPELL_A_SERVING_OF_PIE_PLATE,
    ),
];

/// Register all `22` Pilgrim's Bounty `ScriptName` bindings into `reg`.
pub(super) fn register_b2(reg: &mut SpellScriptRegistryLikeCpp) {
    let buff_food = AuraScriptHandlerLikeCpp::new(
        &[
            AuraHookKindLikeCpp::OnEffectPeriodic,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_pilgrims_bounty_buff_food,
    );
    for &(name, trigger_id) in BUFF_FOOD_BINDINGS {
        reg.register_aura_script_with_args(name, buff_food, ScriptArgsLikeCpp::SpellId(trigger_id));
    }

    reg.register_spell_script(
        "spell_pilgrims_bounty_feast_on",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_pilgrims_bounty_feast_on,
        ),
    );

    let well_fed = SpellScriptHandlerLikeCpp::new(
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_pilgrims_bounty_well_fed,
    );
    for &(name, trigger_id) in WELL_FED_BINDINGS {
        reg.register_spell_script_with_args(name, well_fed, ScriptArgsLikeCpp::SpellId(trigger_id));
    }

    reg.register_spell_script(
        "spell_pilgrims_bounty_turkey_tracker",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_pilgrims_bounty_turkey_tracker,
        ),
    );

    let on_plate = SpellScriptHandlerLikeCpp::new(
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_pilgrims_bounty_on_plate,
    );
    for &(name, s1, s2, s3, s4) in ON_PLATE_BINDINGS {
        reg.register_spell_script_with_args(
            name,
            on_plate,
            ScriptArgsLikeCpp::SpellQuad(s1, s2, s3, s4),
        );
    }

    let a_serving_of = AuraScriptHandlerLikeCpp::new(
        &[
            AuraHookKindLikeCpp::AfterEffectApply,
            AuraHookKindLikeCpp::OnEffectRemove,
        ],
        handle_pilgrims_bounty_a_serving_of,
    );
    for &(name, plate_spell_id) in A_SERVING_OF_BINDINGS {
        reg.register_aura_script_with_args(
            name,
            a_serving_of,
            ScriptArgsLikeCpp::SpellId(plate_spell_id),
        );
    }
}

/// `65418`–`65422` — `spell_pilgrims_bounty_buff_food` (`pilgrims_bounty.cpp:37-63`).
fn handle_pilgrims_bounty_buff_food(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 2 || ctx.owner.guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            ctx.prevent_default_action();
            let already_handled = ctx.with_runtime_state_mut(|st| {
                let was = (st.flag_bits & BUFF_FOOD_HANDLED_BIT) != 0;
                st.flag_bits |= BUFF_FOOD_HANDLED_BIT;
                was
            });
            if already_handled {
                return;
            }
            let Some(triggered_spell_id) = ctx.args.spell_id().filter(|&id| id != 0) else {
                return;
            };
            let owner = ctx.owner.guid;
            aura_cast_triggered(ctx, owner, owner, triggered_spell_id);
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let _ = cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// Canonical `EFFECT_0.CalcValue()` `Can Eat` chair aura for a chair serving aura.
const fn can_eat_aura_for_serving(serving_aura_id: u32) -> Option<u32> {
    match serving_aura_id {
        SPELL_A_SERVING_OF_CRANBERRIES_CHAIR => Some(SPELL_CAN_EAT_CRANBERRIES),
        SPELL_A_SERVING_OF_PIE_CHAIR => Some(SPELL_CAN_EAT_PIE),
        SPELL_A_SERVING_OF_STUFFING_CHAIR => Some(SPELL_CAN_EAT_STUFFING),
        SPELL_A_SERVING_OF_TURKEY_CHAIR => Some(SPELL_CAN_EAT_TURKEY),
        SPELL_A_SERVING_OF_SWEET_POTATOES_CHAIR => Some(SPELL_CAN_EAT_SWEET_POTATOES),
        _ => None,
    }
}

/// `61784`–`61788` — `spell_pilgrims_bounty_feast_on` (`pilgrims_bounty.cpp:85-140`).
fn handle_pilgrims_bounty_feast_on(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let (helping_spell_id, default_serving_aura) = match ctx.spell_id {
        FEAST_ON_TURKEY => (SPELL_TURKEY_HELPINS, SPELL_A_SERVING_OF_TURKEY_CHAIR),
        FEAST_ON_CRANBERRIES => (
            SPELL_CRANBERRY_HELPINS,
            SPELL_A_SERVING_OF_CRANBERRIES_CHAIR,
        ),
        FEAST_ON_SWEET_POTATOES => (
            SPELL_SWEET_POTATO_HELPINS,
            SPELL_A_SERVING_OF_SWEET_POTATOES_CHAIR,
        ),
        FEAST_ON_PIE => (SPELL_PIE_HELPINS, SPELL_A_SERVING_OF_PIE_CHAIR),
        FEAST_ON_STUFFING => (SPELL_STUFFING_HELPINS, SPELL_A_SERVING_OF_STUFFING_CHAIR),
        _ => return,
    };

    let caster_guid = ctx.caster.guid;
    let passenger_player_guid = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| t.guid)
        .or_else(|| {
            ctx.state
                .guid_slot
                .filter(|g| g.is_player() && !g.is_empty())
        });

    if let Some(player_guid) = passenger_player_guid {
        let cast_item_guid = ctx.cast_item_guid;
        ctx.cast_triggered(player_guid, player_guid, SPELL_ON_PLATE_EAT_VISUAL);
        ctx.push_action(ScriptActionLikeCpp::CastSpell {
            caster: caster_guid,
            target: player_guid,
            spell_id: helping_spell_id,
            dest: None,
            triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
            bp: [None; 3],
            original_caster: Some(player_guid),
            triggering_aura_spell_id: None,
            cast_item_guid,
        });
    }

    let serving_aura_id = u32::try_from(ctx.effect_value)
        .ok()
        .filter(|&v| v != 0)
        .unwrap_or(default_serving_aura);
    let stacks = unit_aura_count(&ctx.caster, serving_aura_id);
    if stacks > 0 {
        if stacks == 1 {
            let can_eat_aura = u32::try_from(ctx.state.i32_slots[0])
                .ok()
                .filter(|&v| v != 0)
                .or_else(|| can_eat_aura_for_serving(serving_aura_id));
            if let Some(can_eat_id) = can_eat_aura {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: caster_guid,
                    spell_id: can_eat_id,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
        }
        ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
            target: caster_guid,
            spell_id: serving_aura_id,
            caster_filter: None,
            delta: -1,
        });
    }
}

/// `62014` — `spell_pilgrims_bounty_turkey_tracker` (`pilgrims_bounty.cpp:153-200`).
fn handle_pilgrims_bounty_turkey_tracker(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 1
        || !ctx.caster.is_creature
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let spell_id = ctx.spell_id;
    let Some((target_guid, has_max_visual, stacks)) =
        ctx.target.as_ref().filter(|t| !t.guid.is_empty()).map(|t| {
            (
                t.guid,
                t.has_aura(SPELL_KILL_COUNTER_VISUAL_MAX),
                unit_aura_count(t, spell_id),
            )
        })
    else {
        return;
    };
    if has_max_visual || stacks == 0 {
        return;
    }

    let talk_id = match stacks {
        10 => EMOTE_TURKEY_HUNTER,
        20 => EMOTE_TURKEY_DOMINATION,
        30 => EMOTE_TURKEY_SLAUGHTER,
        40 => EMOTE_TURKEY_TRIUMPH,
        _ => return,
    };
    ctx.state.i32_slots[0] = talk_id;
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= TURKEY_TRACKER_TALK_BIT;

    if stacks == 40 {
        ctx.cast_triggered(target_guid, target_guid, SPELL_KILL_COUNTER_VISUAL_MAX);
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: target_guid,
            spell_id,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
    ctx.cast_triggered(target_guid, target_guid, SPELL_KILL_COUNTER_VISUAL);
}

/// `61841`–`61845` — `spell_pilgrims_bounty_well_fed` (`pilgrims_bounty.cpp:207-255`).
fn handle_pilgrims_bounty_well_fed(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let spell_id = ctx.spell_id;
    let Some((target_guid, current_stacks, all_five_full)) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| {
            let cur = unit_aura_count(t, spell_id);
            let all_full = unit_aura_count(t, SPELL_TURKEY_HELPINS) == 5
                && unit_aura_count(t, SPELL_CRANBERRY_HELPINS) == 5
                && unit_aura_count(t, SPELL_STUFFING_HELPINS) == 5
                && unit_aura_count(t, SPELL_SWEET_POTATO_HELPINS) == 5
                && unit_aura_count(t, SPELL_PIE_HELPINS) == 5;
            (t.guid, cur, all_full)
        })
    else {
        return;
    };

    if current_stacks == 5
        && let Some(triggered_spell_id) = ctx.args.spell_id().filter(|&id| id != 0)
    {
        ctx.cast_triggered(target_guid, target_guid, triggered_spell_id);
    }

    if all_five_full {
        ctx.cast_triggered(target_guid, target_guid, SPELL_THE_SPIRIT_OF_SHARING);
        for helping in [
            SPELL_TURKEY_HELPINS,
            SPELL_CRANBERRY_HELPINS,
            SPELL_STUFFING_HELPINS,
            SPELL_SWEET_POTATO_HELPINS,
            SPELL_PIE_HELPINS,
        ] {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: target_guid,
                spell_id: helping,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
    }
}

/// `66250` / `66259` / `66260` / `66261` / `66262` — `spell_pilgrims_bounty_on_plate`
/// (`pilgrims_bounty.cpp:294-386`).
fn handle_pilgrims_bounty_on_plate(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((s1_food_fight, s2_pass_credit, s3_plate_visual, s4_serving_chair)) =
        ctx.args.spell_quad()
    else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    let Some(table_guid) = ctx.caster.vehicle_guid.filter(|g| !g.is_empty()) else {
        return;
    };
    if caster_guid.is_empty()
        || (table_guid.is_creature_or_vehicle()
            && table_guid.entry() != 0
            && table_guid.entry() != NPC_BOUNTIFUL_TABLE)
    {
        return;
    }

    let Some((target_guid, target_is_player, target_vehicle_guid)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_player, t.vehicle_guid))
    else {
        return;
    };
    let target_chair_or_table = target_vehicle_guid.filter(|g| !g.is_empty());
    let same_table = if target_is_player {
        target_chair_or_table.is_some() && (ctx.state.flag_bits & ON_PLATE_DIFFERENT_TABLE_BIT) == 0
    } else {
        target_chair_or_table == Some(table_guid)
    };
    let Some(caster_plr) = ctx.original_caster_guid.filter(|g| !g.is_empty()) else {
        return;
    };
    if caster_guid == target_guid || caster_plr == target_guid || !same_table {
        return;
    }

    ctx.cast_triggered(caster_plr, caster_plr, s2_pass_credit);

    if let Some(plate_guid) = ctx.state.guid_slot.filter(|g| !g.is_empty()) {
        if let (true, Some(target_chair_guid)) = (target_is_player, target_chair_or_table) {
            ctx.cast_triggered(caster_plr, target_guid, s1_food_fight);
            ctx.cast_triggered(caster_guid, target_chair_guid, s4_serving_chair);
        } else if !target_is_player {
            ctx.cast_triggered(caster_plr, plate_guid, s3_plate_visual);
            ctx.cast_triggered(caster_guid, target_guid, s4_serving_chair);
        }
    }
}

/// `61804`–`61808` / `61793`–`61797` — `spell_pilgrims_bounty_a_serving_of`
/// (`pilgrims_bounty.cpp:398-444`).
fn handle_pilgrims_bounty_a_serving_of(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner = ctx.owner.guid;
    let amount_spell = u32::try_from(ctx.amount).ok().filter(|&id| id != 0);
    let plate_spell = ctx.args.spell_id().filter(|&id| id != 0);
    let on_table = ctx.owner.vehicle_guid.is_some_and(|g| !g.is_empty());
    let target_plate_guid = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty());

    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            if let Some(spell_id) = amount_spell {
                aura_cast_triggered(ctx, owner, owner, spell_id);
            }
            if on_table
                && let Some(plate) = target_plate_guid.or_else(|| {
                    get_aura_script_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid)
                        .and_then(|st| st.guid_slots[0])
                        .filter(|g| !g.is_empty())
                })
            {
                ctx.with_runtime_state_mut(|st| {
                    st.guid_slots[0] = Some(plate);
                });
                if let Some(p_spell) = plate_spell {
                    aura_cast_triggered(ctx, owner, plate, p_spell);
                }
            }
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            if let Some(spell_id) = amount_spell {
                aura_remove_default(ctx, owner, spell_id);
            }
            if on_table
                && let (Some(plate), Some(p_spell)) = (
                    target_plate_guid.or_else(|| {
                        get_aura_script_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid)
                            .and_then(|st| st.guid_slots[0])
                            .filter(|g| !g.is_empty())
                    }),
                    plate_spell,
                )
            {
                aura_remove_default(ctx, plate, p_spell);
            }
            let _ = cleanup_aura_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}
