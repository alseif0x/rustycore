// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Quest `SpellScript` + `AuraScript` implementations (part 1 of 4):
//! `spell_q55_sacred_cleansing` through
//! `spell_q13280_13283_plant_battle_standard` (`15` `ScriptName`s from
//! `spell_quest.cpp:35-576`).

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEFAULT, EMOTE_ONESHOT_ROAR, FORCE_SHIELD_IMMUNE_TO_PC_BIT,
    FORCE_SHIELD_ROOTED_BIT, QUEST_STATE_DESPAWN_BIT, QUEST_STATE_EMOTE_BIT,
    QUEST_STATE_REMOVE_ALL_AURAS_BIT, QUEST_STATE_UPDATE_ENTRY_BIT, cast_spell_action,
    cast_triggered_aura, effective_self_caster,
};

// `spell_q55_sacred_cleansing` (`spell_quest.cpp:71-75`).
const NPC_MORBENT: i32 = 1_200;
const NPC_WEAKENED_MORBENT: i32 = 24_782;

// `spell_q2203_thaumaturgy_channel` (`spell_quest.cpp:89-92`).
const SPELL_THAUMATURGY_CHANNEL: u32 = 21_029;

// `spell_q6124_6129_apply_salve` (`spell_quest.cpp:117-125`).
const NPC_SICKLY_GAZELLE: u32 = 12_296;
const NPC_CURED_GAZELLE: u32 = 12_297;
const NPC_SICKLY_DEER: u32 = 12_298;
const NPC_CURED_DEER: u32 = 12_299;
const QUEST_6124_6129_DESPAWN_MS: u32 = 30_000;

// `spell_q10255_administer_antidote` (`spell_quest.cpp:171-175`).
const NPC_HELBOAR: i32 = 16_880;
const NPC_DREADTUSK: i32 = 16_992;

// `spell_q11396_11399_*` (`spell_quest.cpp:191-195`).
const SPELL_FORCE_SHIELD_ARCANE_PURPLE_X3: u32 = 43_874;
const SPELL_SCOURGING_CRYSTAL_CONTROLLER: u32 = 43_878;

// `spell_q11515_fel_siphon_dummy` (`spell_quest.cpp:264-268`).
const NPC_FELBLOOD_INITIATE: i32 = 24_918;
const NPC_EMACIATED_FELBLOOD: i32 = 24_955;

// `spell_q11730_ultrasonic_screwdriver` (`spell_quest.cpp:283-296`).
const SPELL_SUMMON_SCAVENGEBOT_004A8: u32 = 46_063;
const SPELL_SUMMON_SENTRYBOT_57K: u32 = 46_068;
const SPELL_SUMMON_DEFENDOTANK_66D: u32 = 46_058;
const SPELL_SUMMON_SCAVENGEBOT_005B6: u32 = 46_066;
const SPELL_SUMMON_55D_COLLECTATRON: u32 = 46_034;
const SPELL_ROBOT_KILL_CREDIT: u32 = 46_027;
const NPC_SCAVENGEBOT_004A8: u32 = 25_752;
const NPC_SENTRYBOT_57K: u32 = 25_753;
const NPC_DEFENDOTANK_66D: u32 = 25_758;
const NPC_SCAVENGEBOT_005B6: u32 = 25_792;
const NPC_55D_COLLECTATRON: u32 = 25_793;

// `spell_q12459_seeds_of_natures_wrath` (`spell_quest.cpp:349-359`).
const NPC_REANIMATED_FROSTWYRM: u32 = 26_841;
const NPC_WEAK_REANIMATED_FROSTWYRM: u32 = 27_821;
const NPC_TURGID: u32 = 27_808;
const NPC_WEAK_TURGID: u32 = 27_809;
const NPC_DEATHGAZE: u32 = 27_122;
const NPC_WEAK_DEATHGAZE: u32 = 27_807;

// `spell_q12634_despawn_fruit_tosser` (`spell_quest.cpp:387-393`).
const SPELL_BANANAS_FALL_TO_GROUND: u32 = 51_836;
const SPELL_ORANGE_FALLS_TO_GROUND: u32 = 51_837;
const SPELL_PAPAYA_FALLS_TO_GROUND: u32 = 51_839;
const SPELL_SUMMON_ADVENTUROUS_DWARF: u32 = 52_070;

// `spell_q12851_going_bearback` (`spell_quest.cpp:430-438`).
const NPC_FROSTGIANT: u32 = 29_351;
const NPC_FROSTWORG: u32 = 29_358;
const SPELL_FROSTGIANT_CREDIT: u32 = 58_184;
const SPELL_FROSTWORG_CREDIT: u32 = 58_183;
const SPELL_IMMOLATION: u32 = 54_690;
const SPELL_ABLAZE: u32 = 54_683;

// `spell_q12659_ahunaes_knife` (`spell_quest.cpp:478-481`).
const NPC_SCALPS_KC_BUNNY: u32 = 28_622;

// `spell_q12805_lifeblood_dummy` (`spell_quest.cpp:507-510`).
const NPC_SHARD_KILL_CREDIT: u32 = 29_303;
const LIFEBLOOD_DESPAWN_MS: i32 = 2_000;

// `spell_q13280_13283_plant_battle_standard` (`spell_quest.cpp:541-548`).
const NPC_KING_OF_THE_MOUNTAIN_KC: u32 = 31_766;
const SPELL_PLANT_HORDE_BATTLE_STANDARD: u32 = 59_643;
const SPELL_HORDE_BATTLE_STANDARD_STATE: u32 = 59_642;
const SPELL_ALLIANCE_BATTLE_STANDARD_STATE: u32 = 4_339;

/// Static args `[eff_index, original_entry, new_entry, should_attack, despawn_ms]`
/// for the three `spell_generic_quest_update_entry_SpellScript` loaders.
const ARGS_Q55_SACRED_CLEANSING: [i32; 5] = [1, NPC_MORBENT, NPC_WEAKENED_MORBENT, 1, 0];
const ARGS_Q10255_ADMINISTER_ANTIDOTE: [i32; 5] = [0, NPC_HELBOAR, NPC_DREADTUSK, 1, 0];
const ARGS_Q11515_FEL_SIPHON_DUMMY: [i32; 5] =
    [0, NPC_FELBLOOD_INITIATE, NPC_EMACIATED_FELBLOOD, 1, 0];

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    register_batch_a(reg);
    register_batch_b(reg);
}

fn register_batch_a(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script_with_args(
        "spell_q55_sacred_cleansing",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_generic_quest_update_entry),
        ScriptArgsLikeCpp::Custom(&ARGS_Q55_SACRED_CLEANSING),
    );
    reg.register_aura_script(
        "spell_q2203_thaumaturgy_channel",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_q2203_thaumaturgy_channel),
    );
    reg.register_spell_script(
        "spell_q6124_6129_apply_salve",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q6124_6129_apply_salve),
    );
    reg.register_spell_script_with_args(
        "spell_q10255_administer_antidote",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_generic_quest_update_entry),
        ScriptArgsLikeCpp::Custom(&ARGS_Q10255_ADMINISTER_ANTIDOTE),
    );
    reg.register_aura_script(
        "spell_q11396_11399_force_shield_arcane_purple_x3",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_q11396_11399_force_shield,
        ),
    );
    reg.register_spell_script(
        "spell_q11396_11399_scourging_crystal_controller",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q11396_11399_scourging_crystal_controller,
        ),
    );
    reg.register_spell_script(
        "spell_q11396_11399_scourging_crystal_controller_dummy",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q11396_11399_scourging_crystal_controller_dummy,
        ),
    );
    reg.register_spell_script_with_args(
        "spell_q11515_fel_siphon_dummy",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_generic_quest_update_entry),
        ScriptArgsLikeCpp::Custom(&ARGS_Q11515_FEL_SIPHON_DUMMY),
    );
}

fn register_batch_b(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_q11730_ultrasonic_screwdriver",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q11730_ultrasonic_screwdriver,
        ),
    );
    reg.register_spell_script(
        "spell_q12459_seeds_of_natures_wrath",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q12459_seeds_of_natures_wrath,
        ),
    );
    reg.register_spell_script(
        "spell_q12634_despawn_fruit_tosser",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_q12634_despawn_fruit_tosser),
    );
    reg.register_aura_script(
        "spell_q12851_going_bearback",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectApply], handle_q12851_going_bearback),
    );
    reg.register_spell_script(
        "spell_q12659_ahunaes_knife",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q12659_ahunaes_knife),
    );
    reg.register_spell_script(
        "spell_q12805_lifeblood_dummy",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_q12805_lifeblood_dummy),
    );
    reg.register_spell_script(
        "spell_q13280_13283_plant_battle_standard",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_q13280_13283_plant_battle_standard,
        ),
    );
}

/// Shared parameterized `spell_generic_quest_update_entry_SpellScript`
/// (`spell_quest.cpp:35-68`), backing `spell_q55_sacred_cleansing` (`8913`),
/// `spell_q10255_administer_antidote` (`34665`), and
/// `spell_q11515_fel_siphon_dummy` (`44936`).
fn handle_generic_quest_update_entry(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget {
        return;
    }
    let args = ctx.args.as_custom();
    if args.len() < 5 {
        return;
    }
    let Ok(expected_eff) = u8::try_from(args[0]) else {
        return;
    };
    if ctx.effect_index != expected_eff {
        return;
    }
    let (Ok(original_entry), Ok(new_entry), Ok(despawn_ms)) = (
        u32::try_from(args[1]),
        u32::try_from(args[2]),
        u32::try_from(args[4]),
    ) else {
        return;
    };
    let should_attack = args[3] != 0;

    let Some((target_guid, is_creature, entry, map_id, x, y, z, o)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_creature, t.entry, t.map_id, t.x, t.y, t.z, t.o))
    else {
        return;
    };
    if !is_creature || target_guid.is_pet() || entry != original_entry {
        return;
    }

    let caster_guid = ctx.caster.guid;
    ctx.state.i32_slots[0] = args[2];
    ctx.state.i32_slots[1] = args[4];
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= QUEST_STATE_UPDATE_ENTRY_BIT;
    if despawn_ms > 0 {
        ctx.state.flag_bits |= QUEST_STATE_DESPAWN_BIT;
    }

    ctx.push_action(ScriptActionLikeCpp::SummonCreature {
        summoner: caster_guid,
        entry: new_entry,
        map_id,
        x,
        y,
        z,
        o,
        despawn_ms,
    });
    if should_attack {
        ctx.push_action(ScriptActionLikeCpp::AddThreat {
            creature: target_guid,
            target: caster_guid,
            amount: 1.0,
        });
    }
}

/// `9712` - Thaumaturgy Channel (`spell_quest.cpp:95-113`).
fn handle_q2203_thaumaturgy_channel(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    if !ctx.caster_guid.is_empty() {
        let caster = ctx.caster_guid;
        ctx.push_action(cast_spell_action(
            caster,
            caster,
            SPELL_THAUMATURGY_CHANNEL,
            None,
            0,
            None,
            None,
            None,
        ));
    }
}

/// `19512` - Apply Salve (`spell_quest.cpp:128-168`).
fn handle_q6124_6129_apply_salve(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster.is_player {
        return;
    }
    let has_cast_item = ctx.cast_item_guid.is_some_and(|g| !g.is_empty())
        || ctx.cast_item_entry.is_some_and(|e| e != 0);
    if !has_cast_item {
        return;
    }
    let Some((target_guid, is_creature, entry, map_id, x, y, z, o)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_creature, t.entry, t.map_id, t.x, t.y, t.z, t.o))
    else {
        return;
    };
    if !is_creature {
        return;
    }
    let new_entry = if ctx.caster.team_is_horde {
        (entry == NPC_SICKLY_GAZELLE).then_some(NPC_CURED_GAZELLE)
    } else {
        (entry == NPC_SICKLY_DEER).then_some(NPC_CURED_DEER)
    };
    let Some(new_entry) = new_entry else {
        return;
    };

    let caster_guid = ctx.caster.guid;
    ctx.state.i32_slots[0] = i32::try_from(new_entry).unwrap_or(i32::MAX);
    ctx.state.i32_slots[1] = i32::try_from(QUEST_6124_6129_DESPAWN_MS).unwrap_or(i32::MAX);
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= QUEST_STATE_UPDATE_ENTRY_BIT | QUEST_STATE_DESPAWN_BIT;

    ctx.push_action(ScriptActionLikeCpp::SummonCreature {
        summoner: caster_guid,
        entry: new_entry,
        map_id,
        x,
        y,
        z,
        o,
        despawn_ms: QUEST_6124_6129_DESPAWN_MS,
    });
    ctx.push_action(ScriptActionLikeCpp::KillCredit {
        player: caster_guid,
        creature_entry: new_entry,
    });
}

/// `43874` - Scourge Mur'gul Camp: Force Shield Arcane Purple x3
/// (`spell_quest.cpp:198-217`).
fn handle_q11396_11399_force_shield(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
                st.flag_bits |= FORCE_SHIELD_IMMUNE_TO_PC_BIT | FORCE_SHIELD_ROOTED_BIT;
            });
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
                st.flag_bits &= !FORCE_SHIELD_IMMUNE_TO_PC_BIT;
            });
        }
        _ => {}
    }
}

/// `50133` - Scourging Crystal Controller (`spell_quest.cpp:220-240`).
fn handle_q11396_11399_scourging_crystal_controller(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_creature, has_shield, has_controller)) =
        ctx.target.as_ref().filter(|t| !t.guid.is_empty()).map(|t| {
            (
                t.guid,
                t.is_creature,
                t.has_aura(SPELL_FORCE_SHIELD_ARCANE_PURPLE_X3),
                t.has_aura(SPELL_SCOURGING_CRYSTAL_CONTROLLER),
            )
        })
    else {
        return;
    };
    if is_creature && has_shield && !has_controller {
        let caster_guid = ctx.caster.guid;
        let cast_item = ctx.cast_item_guid;
        ctx.push_action(cast_spell_action(
            caster_guid,
            target_guid,
            SPELL_SCOURGING_CRYSTAL_CONTROLLER,
            None,
            TRIGGERED_FULL_MASK_LIKE_CPP,
            None,
            None,
            cast_item,
        ));
    }
}

/// `43882` - Scourging Crystal Controller Dummy (`spell_quest.cpp:243-261`).
fn handle_q11396_11399_scourging_crystal_controller_dummy(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_creature)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_creature))
    else {
        return;
    };
    if is_creature {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: target_guid,
            spell_id: SPELL_FORCE_SHIELD_ARCANE_PURPLE_X3,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// `46023` - The Ultrasonic Screwdriver (`spell_quest.cpp:299-346`).
fn handle_q11730_ultrasonic_screwdriver(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let has_cast_item = ctx.cast_item_guid.is_some_and(|g| !g.is_empty())
        || ctx.cast_item_entry.is_some_and(|e| e != 0);
    if !ctx.caster.is_player || !has_cast_item {
        return;
    }
    let Some((target_guid, is_creature, entry)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_creature, t.entry))
    else {
        return;
    };
    if !is_creature {
        return;
    }
    let summon_spell = match entry {
        NPC_SCAVENGEBOT_004A8 => SPELL_SUMMON_SCAVENGEBOT_004A8,
        NPC_SENTRYBOT_57K => SPELL_SUMMON_SENTRYBOT_57K,
        NPC_DEFENDOTANK_66D => SPELL_SUMMON_DEFENDOTANK_66D,
        NPC_SCAVENGEBOT_005B6 => SPELL_SUMMON_SCAVENGEBOT_005B6,
        NPC_55D_COLLECTATRON => SPELL_SUMMON_55D_COLLECTATRON,
        _ => return,
    };

    let caster_guid = ctx.caster.guid;
    let cast_item = ctx.cast_item_guid;
    ctx.push_action(cast_spell_action(
        caster_guid,
        caster_guid,
        summon_spell,
        None,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        None,
        cast_item,
    ));
    ctx.cast_triggered(caster_guid, caster_guid, SPELL_ROBOT_KILL_CREDIT);
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.i32_slots[1] = 0;
    ctx.state.flag_bits |= QUEST_STATE_DESPAWN_BIT;
}

/// `49587` - Seeds of Nature's Wrath (`spell_quest.cpp:362-384`).
fn handle_q12459_seeds_of_natures_wrath(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_creature, entry, map_id, x, y, z, o)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_creature, t.entry, t.map_id, t.x, t.y, t.z, t.o))
    else {
        return;
    };
    if !is_creature {
        return;
    }
    let new_entry = match entry {
        NPC_REANIMATED_FROSTWYRM => NPC_WEAK_REANIMATED_FROSTWYRM,
        NPC_TURGID => NPC_WEAK_TURGID,
        NPC_DEATHGAZE => NPC_WEAK_DEATHGAZE,
        _ => return,
    };

    let caster_guid = ctx.caster.guid;
    ctx.state.i32_slots[0] = i32::try_from(new_entry).unwrap_or(i32::MAX);
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= QUEST_STATE_UPDATE_ENTRY_BIT;
    ctx.push_action(ScriptActionLikeCpp::SummonCreature {
        summoner: caster_guid,
        entry: new_entry,
        map_id,
        x,
        y,
        z,
        o,
        despawn_ms: 0,
    });
}

/// Pure fruit-selection helper matching C++ `urand(0, 3)` plus `roll_chance_i(5)`
/// (`spell_quest.cpp:411-419`).
pub(crate) const fn select_fruit_tosser_spell(fruit_roll: u8, dwarf_roll: u8) -> u32 {
    if dwarf_roll < 5 {
        return SPELL_SUMMON_ADVENTUROUS_DWARF;
    }
    match fruit_roll {
        1 => SPELL_ORANGE_FALLS_TO_GROUND,
        2 => SPELL_PAPAYA_FALLS_TO_GROUND,
        _ => SPELL_BANANAS_FALL_TO_GROUND,
    }
}

/// `51840` - Despawn Fruit Tosser (`spell_quest.cpp:396-427`).
fn handle_q12634_despawn_fruit_tosser(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let mut rng = rand::thread_rng();
    let spell_id = select_fruit_tosser_spell(rng.gen_range(0u8..4u8), rng.gen_range(0u8..100u8));
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

/// `54798` - FLAMING Arrow Triggered Effect (`spell_quest.cpp:441-475`).
fn handle_q12851_going_bearback(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectApply || ctx.effect_index != 0 {
        return;
    }
    if ctx.caster_guid.is_empty() || ctx.owner.has_aura(SPELL_ABLAZE) {
        return;
    }
    let player_guid = if ctx.caster_guid.is_player() {
        Some(ctx.caster_guid)
    } else {
        ctx.target
            .as_ref()
            .filter(|t| t.is_player && !t.guid.is_empty())
            .map(|t| t.guid)
    };
    let Some(player_guid) = player_guid else {
        return;
    };
    let credit_spell = match ctx.owner.entry {
        NPC_FROSTWORG => SPELL_FROSTWORG_CREDIT,
        NPC_FROSTGIANT => SPELL_FROSTGIANT_CREDIT,
        _ => return,
    };
    let owner_guid = ctx.owner.guid;
    ctx.push_action(cast_triggered_aura(owner_guid, player_guid, credit_spell));
    ctx.push_action(cast_triggered_aura(
        owner_guid,
        owner_guid,
        SPELL_IMMOLATION,
    ));
    ctx.push_action(cast_triggered_aura(owner_guid, owner_guid, SPELL_ABLAZE));
}

/// `52090` - Ahunae's Knife (`spell_quest.cpp:484-505`).
fn handle_q12659_ahunaes_knife(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster.is_player {
        return;
    }
    let Some((target_guid, is_creature)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_creature))
    else {
        return;
    };
    if !is_creature {
        return;
    }
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.i32_slots[1] = 0;
    ctx.state.flag_bits |= QUEST_STATE_DESPAWN_BIT;
    ctx.push_action(ScriptActionLikeCpp::KillCredit {
        player: ctx.caster.guid,
        creature_entry: NPC_SCALPS_KC_BUNNY,
    });
}

/// `54190` - Lifeblood Dummy (`spell_quest.cpp:513-535`).
fn handle_q12805_lifeblood_dummy(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster.is_player {
        return;
    }
    let Some((target_guid, is_creature)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_creature))
    else {
        return;
    };
    if !is_creature {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::KillCredit {
        player: ctx.caster.guid,
        creature_entry: NPC_SHARD_KILL_CREDIT,
    });
    if let Ok(effect_spell) = u32::try_from(ctx.effect_value)
        && effect_spell != 0
    {
        ctx.cast_triggered(target_guid, target_guid, effect_spell);
    }
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.i32_slots[1] = LIFEBLOOD_DESPAWN_MS;
    ctx.state.flag_bits |= QUEST_STATE_DESPAWN_BIT;
}

/// `4338` / `59643` - Plant Alliance / Horde Battle Standard
/// (`spell_quest.cpp:552-576`).
fn handle_q13280_13283_plant_battle_standard(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.state.i32_slots[0] = EMOTE_ONESHOT_ROAR;
    ctx.state.flag_bits |= QUEST_STATE_EMOTE_BIT;

    let caster_is_vehicle = ctx.caster.guid.is_vehicle() || ctx.caster.vehicle_guid.is_some();
    let seat0_player = ctx
        .state
        .guid_slot
        .or(ctx.original_caster_guid)
        .filter(ObjectGuid::is_player);
    if caster_is_vehicle && let Some(player_guid) = seat0_player {
        ctx.push_action(ScriptActionLikeCpp::KillCredit {
            player: player_guid,
            creature_entry: NPC_KING_OF_THE_MOUNTAIN_KC,
        });
    }

    let triggered_spell_id = if ctx.spell_id == SPELL_PLANT_HORDE_BATTLE_STANDARD {
        SPELL_HORDE_BATTLE_STANDARD_STATE
    } else {
        SPELL_ALLIANCE_BATTLE_STANDARD_STATE
    };

    let Some((target_guid, active_auras)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.active_aura_spell_ids.clone()))
    else {
        return;
    };
    ctx.state.flag_bits |= QUEST_STATE_REMOVE_ALL_AURAS_BIT;
    for aura_id in active_auras {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: target_guid,
            spell_id: aura_id,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
    ctx.cast_triggered(target_guid, target_guid, triggered_spell_id);
}
