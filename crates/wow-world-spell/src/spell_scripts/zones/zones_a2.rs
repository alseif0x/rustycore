// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Zone `SpellScript` + `AuraScript` implementations (Shard A2 of A1..A3):
//! all `12` `ScriptName` registrations from
//! `EasternKingdoms/zone_silverpine_forest.cpp`.

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::zones_a1::{
    AURA_REMOVE_BY_DEFAULT, ZONE_STATE_CREATURE_TALK_BIT, ZONE_STATE_DESPAWN_BIT, aura_cast_action,
    aura_remove_default, roll_chance_i32, spell_cast_with_flags,
};

// `zone_silverpine_forest.cpp:215-219` — Magical Chains (Hauler).
const SPELL_CHAIN_RIGHT_HAULER: u32 = 83_467;
const SPELL_CHAIN_LEFT_HAULER: u32 = 83_464;

// `zone_silverpine_forest.cpp:923-927` — Raise Forsaken (`83173`).
const ACTION_RISE_DURING_RAISE: i32 = 1;
const ACTION_DESCEND_AFTER_RAISE: i32 = 2;
const RAISE_FORSAKEN_ACTION_BIT: u32 = 1 << 0;

// `zone_silverpine_forest.cpp:968,1056-1075` — Forsaken High Command Trooper.
const SPELL_FEIGNED: u32 = 80_636;
const SPELL_FORSAKEN_TROOPER_MALE_01_HC: u32 = 83_150;
const SPELL_FORSAKEN_TROOPER_MALE_02_HC: u32 = 83_163;
const SPELL_FORSAKEN_TROOPER_MALE_03_HC: u32 = 83_164;
const SPELL_FORSAKEN_TROOPER_MALE_04_HC: u32 = 83_165;
const SPELL_FORSAKEN_TROOPER_FEMALE_01_HC: u32 = 83_152;
const SPELL_FORSAKEN_TROOPER_FEMALE_02_HC: u32 = 83_166;
const SPELL_FORSAKEN_TROOPER_FEMALE_03_HC: u32 = 83_167;
const SPELL_FORSAKEN_TROOPER_FEMALE_04_HC: u32 = 83_168;

const DISPLAY_MALE_01_HC: u32 = 33_978;
const DISPLAY_MALE_02_HC: u32 = 33_980;
const DISPLAY_MALE_03_HC: u32 = 33_979;
const DISPLAY_MALE_04_HC: u32 = 33_981;
const DISPLAY_FEMALE_01_HC: u32 = 33_982;
const DISPLAY_FEMALE_02_HC: u32 = 33_983;
const DISPLAY_FEMALE_03_HC: u32 = 33_984;
const DISPLAY_FEMALE_04_HC: u32 = 33_985;

// `zone_silverpine_forest.cpp:3183-3200` — Despawn All Summons (`83840`).
const STEEL_THUNDER_DESPAWN_DELAY_MS: i32 = 3_000;

// `zone_silverpine_forest.cpp:3206,3381-3384` — Pick Up Orc Crate (`83838`).
const SPELL_SUMMON_ORC_CRATE: u32 = 83_835;
const SPELL_KILL_CREDIT_SEA_DOG_CRATE: u32 = 83_843;

// `zone_silverpine_forest.cpp:3412,3703-3731` — Mutant Bush Chicken (`83902`).
const NPC_MUTANT_BUSH_CHICKEN: u32 = 44_935;
const BUSH_CHICKEN_SEARCH_RANGE: f32 = 5.0_f32;
const BUSH_CHICKEN_NOTIFIED_BIT: u32 = 1 << 3;

// `zone_silverpine_forest.cpp:3759-3769` — Free Webbed Victim (`83919`).
const NPC_BLOODFANG_SCAVENGER: u32 = 44_547;
const NPC_RABID_DOG: u32 = 1_766;
const NPC_GIANT_RABBID_BEAR: u32 = 1_797;
const SUMMON_ATTACK_CASTER_BIT: u32 = 1 << 4;

// `zone_silverpine_forest.cpp:4052-4055` — Bond of the Val'kyr (`83979`).
const SPELL_SUMMON_AGATHA_FENRIS: u32 = 83_982;

// `zone_silverpine_forest.cpp:4086,4108,4346-4349` — Notify Agatha (`83990`).
const NPC_AGATHA_FENRIS: u32 = 44_951;
const SPELL_RISE_FORSAKEN_FENRIS: u32 = 83_993;
const TALK_AGATHA_RISE_FORSAKEN: i32 = 1;
const AGATHA_SEARCH_RANGE: f32 = 50.0_f32;

// `zone_silverpine_forest.cpp:4391-4410` — Fenris Isle Trooper (`83997`).
const SPELL_FORSAKEN_TROOPER_MALE_01_F: u32 = 83_998;
const SPELL_FORSAKEN_TROOPER_MALE_02_F: u32 = 83_999;
const SPELL_FORSAKEN_TROOPER_MALE_03_F: u32 = 84_000;
const SPELL_FORSAKEN_TROOPER_MALE_04_F: u32 = 84_001;
const SPELL_FORSAKEN_TROOPER_FEMALE_01_F: u32 = 84_002;
const SPELL_FORSAKEN_TROOPER_FEMALE_02_F: u32 = 84_003;
const SPELL_FORSAKEN_TROOPER_FEMALE_03_F: u32 = 84_004;
const SPELL_FORSAKEN_TROOPER_FEMALE_04_F: u32 = 84_005;

const DISPLAY_MALE_01_F: u32 = 33_978;
const DISPLAY_MALE_02_F: u32 = 33_979;
const DISPLAY_MALE_03_F: u32 = 33_980;
const DISPLAY_MALE_04_F: u32 = 33_981;
const DISPLAY_FEMALE_01_F: u32 = 33_982;
const DISPLAY_FEMALE_02_F: u32 = 33_983;
const DISPLAY_FEMALE_03_F: u32 = 33_984;
const DISPLAY_FEMALE_04_F: u32 = 33_985;
const CASTER_FEMALE_BIT: u32 = 1 << 0;

// `zone_silverpine_forest.cpp:4785-4795` — Summon Fenris Actors (`84053`).
const FENRIS_KEEP_ACTOR_SPELLS: [u32; 8] = [
    84_054, // SPELL_SUMMON_BLOODFANG_FENRIS
    84_055, // SPELL_SUMMON_CROWLEY_FENRIS
    84_056, // SPELL_SUMMON_PHIN_ODELIC
    84_057, // SPELL_SUMMON_BARTOLO_GINSETTI
    84_058, // SPELL_SUMMON_LOREMASTER_DIBBS
    84_059, // SPELL_SUMMON_MAGISTRATE_HENRY
    84_060, // SPELL_SUMMON_CARETAKER_SMITHERS
    84_061, // SPELL_SUMMON_SOPHIA
];

/// Register all `12` Silverpine Forest `ScriptName` bindings into `reg`.
pub(super) fn register_a2(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_silverpine_magical_chains_hauler",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_magical_chains_hauler),
    );
    reg.register_aura_script(
        "spell_silverpine_raise_forsaken_83173",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_raise_forsaken_83173,
        ),
    );
    reg.register_spell_script(
        "spell_silverpine_forsaken_trooper_masterscript_high_command",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_forsaken_trooper_masterscript_high_command,
        ),
    );
    reg.register_aura_script(
        "spell_silverpine_flurry_of_claws",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_flurry_of_claws),
    );
    reg.register_spell_script(
        "spell_silverpine_despawn_all_summons_steel_thunder",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_despawn_all_summons_steel_thunder,
        ),
    );
    reg.register_spell_script(
        "spell_silverpine_pick_up_orc_crate",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_pick_up_orc_crate),
    );
    reg.register_spell_script(
        "spell_silverpine_release_diseased_mutant_bush_chicken",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_release_diseased_mutant_bush_chicken,
        ),
    );
    reg.register_spell_script(
        "spell_silverpine_free_webbed_victim_random",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_free_webbed_victim_random),
    );
    reg.register_aura_script(
        "spell_silverpine_bond_of_the_valkyr",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_bond_of_the_valkyr,
        ),
    );
    reg.register_spell_script(
        "spell_silverpine_notify_agatha",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_notify_agatha),
    );
    reg.register_spell_script(
        "spell_silverpine_forsaken_trooper_masterscript_fenris_isle",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_forsaken_trooper_masterscript_fenris_isle,
        ),
    );
    reg.register_spell_script(
        "spell_silverpine_summon_fenris_keep_actors",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_summon_fenris_keep_actors),
    );
}

fn read_display_id_hint(ctx: &SpellScriptCtxLikeCpp<'_>) -> u32 {
    u32::try_from(ctx.state.i32_slots[0])
        .ok()
        .filter(|&id| id > 0)
        .or_else(|| u32::try_from(ctx.effect_value).ok().filter(|&id| id > 0))
        .unwrap_or(0)
}

/// `84238` - Magical Chains (Hauler) (`zone_silverpine_forest.cpp:222-243`).
fn handle_magical_chains_hauler(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    ctx.push_action(aura_cast_action(
        owner_guid,
        ObjectGuid::EMPTY,
        SPELL_CHAIN_RIGHT_HAULER,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    ));
    ctx.push_action(aura_cast_action(
        owner_guid,
        ObjectGuid::EMPTY,
        SPELL_CHAIN_LEFT_HAULER,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    ));
}

/// `83173` - Raise Forsaken (`zone_silverpine_forest.cpp:935-964`).
fn handle_raise_forsaken_83173(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || !ctx.owner.is_creature {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            ctx.amount = ACTION_RISE_DURING_RAISE;
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = ACTION_RISE_DURING_RAISE;
                st.guid_slots[0] = Some(owner_guid);
                st.flag_bits |= RAISE_FORSAKEN_ACTION_BIT;
            });
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            ctx.amount = ACTION_DESCEND_AFTER_RAISE;
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `83149` - Forsaken Trooper Master Script (Forsaken High Command)
/// (`zone_silverpine_forest.cpp:1078-1141`).
fn handle_forsaken_trooper_masterscript_high_command(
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
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: caster_guid,
        spell_id: SPELL_FEIGNED,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
    let spell_id = match read_display_id_hint(ctx) {
        DISPLAY_MALE_01_HC => Some(SPELL_FORSAKEN_TROOPER_MALE_01_HC),
        DISPLAY_MALE_02_HC => Some(SPELL_FORSAKEN_TROOPER_MALE_02_HC),
        DISPLAY_MALE_03_HC => Some(SPELL_FORSAKEN_TROOPER_MALE_03_HC),
        DISPLAY_MALE_04_HC => Some(SPELL_FORSAKEN_TROOPER_MALE_04_HC),
        DISPLAY_FEMALE_01_HC => Some(SPELL_FORSAKEN_TROOPER_FEMALE_01_HC),
        DISPLAY_FEMALE_02_HC => Some(SPELL_FORSAKEN_TROOPER_FEMALE_02_HC),
        DISPLAY_FEMALE_03_HC => Some(SPELL_FORSAKEN_TROOPER_FEMALE_03_HC),
        DISPLAY_FEMALE_04_HC => Some(SPELL_FORSAKEN_TROOPER_FEMALE_04_HC),
        _ => None,
    }
    .unwrap_or(SPELL_FORSAKEN_TROOPER_MALE_01_HC);
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

/// `80365` - Flurry of Claws (`zone_silverpine_forest.cpp:1262-1278`).
fn handle_flurry_of_claws(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    let trigger_spell = ctx
        .args
        .spell_id()
        .or_else(|| u32::try_from(ctx.amount).ok().filter(|&id| id > 0));
    if let Some(spell_id) = trigger_spell {
        ctx.push_action(aura_cast_action(
            owner_guid,
            ObjectGuid::EMPTY,
            spell_id,
            TRIGGERED_FULL_MASK_LIKE_CPP,
        ));
    }
}

/// `83840` - Despawn All Summons (`zone_silverpine_forest.cpp:3183-3200`).
fn handle_despawn_all_summons_steel_thunder(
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
    let Some(creature_guid) = ctx
        .target
        .as_ref()
        .filter(|target| target.is_creature && !target.guid.is_empty())
        .map(|target| target.guid)
    else {
        return;
    };
    let owned_by_caster = match ctx.original_caster_guid {
        Some(owner) => owner == caster_guid,
        None => ctx.caster.pet_guid == Some(creature_guid),
    };
    if owned_by_caster {
        ctx.state.guid_slot = Some(creature_guid);
        ctx.state.i32_slots[0] = STEEL_THUNDER_DESPAWN_DELAY_MS;
        ctx.state.flag_bits |= ZONE_STATE_DESPAWN_BIT;
    }
}

/// `83838` - Pick Up Orc Crate (`zone_silverpine_forest.cpp:3387-3408`).
fn handle_pick_up_orc_crate(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    spell_cast_with_flags(
        ctx,
        target_guid,
        ObjectGuid::EMPTY,
        SPELL_SUMMON_ORC_CRATE,
        0,
    );
    spell_cast_with_flags(
        ctx,
        target_guid,
        ObjectGuid::EMPTY,
        SPELL_KILL_CREDIT_SEA_DOG_CRATE,
        0,
    );
}

/// `83902` - Release Diseased Mutant Bush Chicken
/// (`zone_silverpine_forest.cpp:3703-3731`).
fn handle_release_diseased_mutant_bush_chicken(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty()
        || ctx
            .target
            .as_ref()
            .is_none_or(|target| target.guid.is_empty())
    {
        return;
    }
    if ctx
        .original_caster_guid
        .is_some_and(|owner| owner != caster_guid)
        || ctx.state.f32_slots[0] > BUSH_CHICKEN_SEARCH_RANGE
    {
        return;
    }
    let mut first_chicken: Option<ObjectGuid> = None;
    let mut matched_count = 0_i32;
    for &guid in &ctx.target_list {
        if guid.is_any_type_creature() && guid.entry() == NPC_MUTANT_BUSH_CHICKEN {
            if first_chicken.is_none() {
                first_chicken = Some(guid);
            }
            matched_count = matched_count.saturating_add(1);
        }
    }
    let first_chicken = first_chicken.or_else(|| {
        ctx.caster
            .pet_guid
            .filter(|guid| guid.is_any_type_creature() && guid.entry() == NPC_MUTANT_BUSH_CHICKEN)
    });
    if let Some(chicken_guid) = first_chicken {
        ctx.state.guid_slot = Some(chicken_guid);
        ctx.state.i32_slots[0] = i32::try_from(NPC_MUTANT_BUSH_CHICKEN).unwrap_or(0);
        ctx.state.i32_slots[1] = matched_count.max(1);
        ctx.state.flag_bits |= BUSH_CHICKEN_NOTIFIED_BIT;
    }
}

/// `83919` - Free Webbed Victim (`zone_silverpine_forest.cpp:3772-3819`).
fn handle_free_webbed_victim_random(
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
    let Some((map_id, x, y, z, o)) = ctx
        .target
        .as_ref()
        .filter(|target| !target.guid.is_empty())
        .map(|target| (target.map_id, target.x, target.y, target.z, target.o))
    else {
        return;
    };
    let entry = match rand::thread_rng().gen_range(0_u8..=3_u8) {
        0 => NPC_BLOODFANG_SCAVENGER,
        1 => NPC_RABID_DOG,
        2 => NPC_GIANT_RABBID_BEAR,
        _ => 0,
    };
    if entry == 0 {
        return;
    }
    ctx.state.i32_slots[0] = i32::try_from(entry).unwrap_or(0);
    ctx.state.flag_bits |= SUMMON_ATTACK_CASTER_BIT;
    ctx.push_action(ScriptActionLikeCpp::SummonCreature {
        summoner: caster_guid,
        entry,
        map_id,
        x,
        y,
        z,
        o,
        despawn_ms: 0,
    });
}

/// `83979` - Bond of the Val'kyr (`zone_silverpine_forest.cpp:4058-4080`).
fn handle_bond_of_the_valkyr(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_SUMMON_AGATHA_FENRIS,
                TRIGGERED_FULL_MASK_LIKE_CPP,
            ));
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            aura_remove_default(ctx, owner_guid, SPELL_SUMMON_AGATHA_FENRIS);
        }
        _ => {}
    }
}

/// `83990` - Notify Agatha (`zone_silverpine_forest.cpp:4352-4389`).
fn handle_notify_agatha(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let Some((target_guid, target_is_player, target_pet_guid)) = ctx
        .target
        .as_ref()
        .filter(|target| !target.guid.is_empty())
        .map(|target| (target.guid, target.is_player, target.pet_guid))
    else {
        return;
    };
    if ctx
        .original_caster_guid
        .is_some_and(|owner| owner != target_guid)
        || ctx.state.f32_slots[0] > AGATHA_SEARCH_RANGE
    {
        return;
    }
    let agatha_guid = ctx
        .target_list
        .iter()
        .copied()
        .find(|guid| guid.is_any_type_creature() && guid.entry() == NPC_AGATHA_FENRIS)
        .or_else(|| {
            target_pet_guid
                .filter(|guid| guid.is_any_type_creature() && guid.entry() == NPC_AGATHA_FENRIS)
        });
    let Some(agatha_guid) = agatha_guid else {
        return;
    };
    ctx.cast_triggered(agatha_guid, caster_guid, SPELL_RISE_FORSAKEN_FENRIS);
    if target_is_player && roll_chance_i32(50) {
        ctx.state.guid_slot = Some(agatha_guid);
        ctx.state.i32_slots[0] = TALK_AGATHA_RISE_FORSAKEN;
        ctx.state.flag_bits |= ZONE_STATE_CREATURE_TALK_BIT;
    }
}

/// `83997` - Forsaken Trooper Master Script (Fenris Isle)
/// (`zone_silverpine_forest.cpp:4413-4476`).
fn handle_forsaken_trooper_masterscript_fenris_isle(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_creature
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let default_spell = if (ctx.state.flag_bits & CASTER_FEMALE_BIT) != 0 {
        SPELL_FORSAKEN_TROOPER_FEMALE_01_F
    } else {
        SPELL_FORSAKEN_TROOPER_MALE_01_F
    };
    let spell_id = match read_display_id_hint(ctx) {
        DISPLAY_MALE_01_F => Some(SPELL_FORSAKEN_TROOPER_MALE_01_F),
        DISPLAY_MALE_02_F => Some(SPELL_FORSAKEN_TROOPER_MALE_02_F),
        DISPLAY_MALE_03_F => Some(SPELL_FORSAKEN_TROOPER_MALE_03_F),
        DISPLAY_MALE_04_F => Some(SPELL_FORSAKEN_TROOPER_MALE_04_F),
        DISPLAY_FEMALE_01_F => Some(SPELL_FORSAKEN_TROOPER_FEMALE_01_F),
        DISPLAY_FEMALE_02_F => Some(SPELL_FORSAKEN_TROOPER_FEMALE_02_F),
        DISPLAY_FEMALE_03_F => Some(SPELL_FORSAKEN_TROOPER_FEMALE_03_F),
        DISPLAY_FEMALE_04_F => Some(SPELL_FORSAKEN_TROOPER_FEMALE_04_F),
        _ => None,
    }
    .unwrap_or(default_spell);
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

/// `84053` - Summon Fenris Actors (`zone_silverpine_forest.cpp:4798-4833`).
fn handle_summon_fenris_keep_actors(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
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
    for spell_id in FENRIS_KEEP_ACTOR_SPELLS {
        ctx.cast_triggered(target_guid, target_guid, spell_id);
    }
}
