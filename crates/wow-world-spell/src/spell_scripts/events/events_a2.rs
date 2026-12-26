// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Event `SpellScript` + `AuraScript` implementations (Shard A2 of A1..A3):
//! the `8` Brew of the Month scripts from `Events/brewfest.cpp` and all `7`
//! `ScriptName` registrations from `Events/hallows_end.cpp` (`15` total).

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp, get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::events_a1::{aura_cast_action, aura_remove_default, pick_random_u32, roll_chance_i32};

// Brew of the Month (`brewfest.cpp:426-600`).
const SPELL_BOTM_UNLEASH_THE_BEAST: u32 = 50_099;
const SPELL_BOTM_BELCH_BREW_BELCH_VISUAL: u32 = 49_860;
const SPELL_BOTM_BUBBLE_BREW_TRIGGER_MISSILE: u32 = 50_072;
const SPELL_BOTM_BELCH_FIRE_VISUAL: u32 = 49_737;
const SPELL_BOTM_JUNGLE_BREW_VISION_EFFECT: u32 = 50_010;
const SPELL_LEARN_GNOMISH_BINARY: u32 = 50_242;
const SPELL_LEARN_GOBLIN_BINARY: u32 = 50_246;
const SPELL_BOTM_CREATE_EMPTY_BREW_BOTTLE: u32 = 51_655;
const SPELL_BOTM_EMPTY_BOTTLE_THROW_IMPACT_CREATURE: u32 = 51_695;
const SPELL_BOTM_EMPTY_BOTTLE_THROW_IMPACT_GROUND: u32 = 51_697;

// `hallows_end.cpp:26-48` — Hallow's End Candy & Misc.
const HALLOWS_END_CANDY_SPELLS: [u32; 4] = [24_924, 24_925, 24_926, 24_927];
const SPELL_HALLOWS_END_CANDY_FEMALE_DEFIAS_PIRATE: u32 = 44_742;
const SPELL_HALLOWS_END_CANDY_MALE_DEFIAS_PIRATE: u32 = 44_743;
const SPELL_HALLOWS_END_DUMMY_NUKE: u32 = 21_912;
const SPELL_HALLOWS_END_DREAD_FERTILIZER: u32 = 191_546;
const PIRATE_CANDY_FEMALE_BIT: u32 = 1 << 0;

// `hallows_end.cpp:100-112` — Trick costumes.
const SPELL_PIRATE_COSTUME_MALE: u32 = 24_708;
const SPELL_PIRATE_COSTUME_FEMALE: u32 = 24_709;
const SPELL_NINJA_COSTUME_MALE: u32 = 24_710;
const SPELL_NINJA_COSTUME_FEMALE: u32 = 24_711;
const SPELL_LEPER_GNOME_COSTUME_MALE: u32 = 24_712;
const SPELL_LEPER_GNOME_COSTUME_FEMALE: u32 = 24_713;
const SPELL_SKELETON_COSTUME: u32 = 24_723;
const SPELL_GHOST_COSTUME_MALE: u32 = 24_735;
const SPELL_GHOST_COSTUME_FEMALE: u32 = 24_736;
const SPELL_TRICK_BUFF: u32 = 24_753;

// `SpellCastScriptStateLikeCpp::flag_bits` hint for `target->GetNativeGender() == GENDER_FEMALE`.
const TARGET_FEMALE_FLAG: u32 = 1 << 0;

// `hallows_end.cpp:172-180` — Trick or Treat & Tricky Treat.
const SPELL_TRICK: u32 = 24_714;
const SPELL_TREAT: u32 = 24_715;
const SPELL_TRICKED_OR_TREATED: u32 = 24_755;
const SPELL_TRICKY_TREAT_SPEED: u32 = 42_919;
const SPELL_TRICKY_TREAT_TRIGGER: u32 = 42_965;
const SPELL_UPSET_TUMMY: u32 = 42_966;

// `hallows_end.cpp:232-242` — Hallowed Wands.
const SPELL_HALLOWED_WAND_PIRATE: u32 = 24_717;
const SPELL_HALLOWED_WAND_NINJA: u32 = 24_718;
const SPELL_HALLOWED_WAND_LEPER_GNOME: u32 = 24_719;
const SPELL_HALLOWED_WAND_RANDOM: u32 = 24_720;
const SPELL_HALLOWED_WAND_SKELETON: u32 = 24_724;
const SPELL_HALLOWED_WAND_WISP: u32 = 24_733;
const SPELL_HALLOWED_WAND_GHOST: u32 = 24_737;
const SPELL_HALLOWED_WAND_BAT: u32 = 24_741;
const HALLOWED_WAND_RANDOM_POOL: [u32; 7] = [
    SPELL_HALLOWED_WAND_PIRATE,
    SPELL_HALLOWED_WAND_NINJA,
    SPELL_HALLOWED_WAND_LEPER_GNOME,
    SPELL_HALLOWED_WAND_SKELETON,
    SPELL_HALLOWED_WAND_WISP,
    SPELL_HALLOWED_WAND_GHOST,
    SPELL_HALLOWED_WAND_BAT,
];

/// Register all `15` Shard-A2 Event `ScriptName` bindings into `reg`.
pub(super) fn register_a2(reg: &mut SpellScriptRegistryLikeCpp) {
    register_brewfest_botm_scripts(reg);
    register_hallows_end_scripts(reg);
}

fn register_brewfest_botm_scripts(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_brewfest_botm_the_beast_within",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_botm_the_beast_within),
    );
    reg.register_aura_script(
        "spell_brewfest_botm_gassy",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_botm_gassy),
    );
    reg.register_aura_script(
        "spell_brewfest_botm_bloated",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_botm_bloated),
    );
    reg.register_aura_script(
        "spell_brewfest_botm_internal_combustion",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_botm_internal_combustion),
    );
    reg.register_spell_script(
        "spell_brewfest_botm_jungle_madness",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterCast], handle_botm_jungle_madness),
    );
    reg.register_spell_script(
        "spell_brewfest_botm_teach_language",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_botm_teach_language),
    );
    reg.register_spell_script(
        "spell_brewfest_botm_weak_alcohol",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterCast], handle_botm_weak_alcohol),
    );
    reg.register_spell_script(
        "spell_brewfest_botm_empty_bottle_throw_resolve",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_botm_empty_bottle_throw_resolve,
        ),
    );
}

fn register_hallows_end_scripts(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_hallow_end_candy",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_hallow_end_candy),
    );
    reg.register_aura_script(
        "spell_hallow_end_candy_pirate",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_hallow_end_candy_pirate,
        ),
    );
    reg.register_spell_script(
        "spell_hallow_end_trick",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_hallow_end_trick),
    );
    reg.register_spell_script(
        "spell_hallow_end_trick_or_treat",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_hallow_end_trick_or_treat),
    );
    reg.register_spell_script(
        "spell_hallow_end_tricky_treat",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_hallow_end_tricky_treat),
    );
    reg.register_spell_script(
        "spell_hallow_end_wand",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterHit], handle_hallow_end_wand),
    );
    reg.register_aura_script(
        "spell_hallows_end_powder_blast",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_hallows_end_powder_blast),
    );
}

fn cast_self_on_after_remove(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
    spell_id: u32,
    triggered_flags: u32,
) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    ctx.push_action(aura_cast_action(
        owner_guid,
        owner_guid,
        spell_id,
        triggered_flags,
    ));
}

/// `50098` - The Beast Within (`brewfest.cpp:431-448`).
fn handle_botm_the_beast_within(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    cast_self_on_after_remove(ctx, hook, SPELL_BOTM_UNLEASH_THE_BEAST, 0);
}

/// `49864` - Gassy (`brewfest.cpp:455-472`).
fn handle_botm_gassy(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    cast_self_on_after_remove(
        ctx,
        hook,
        SPELL_BOTM_BELCH_BREW_BELCH_VISUAL,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    );
}

/// `49822` - Bloated (`brewfest.cpp:479-496`).
fn handle_botm_bloated(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    cast_self_on_after_remove(
        ctx,
        hook,
        SPELL_BOTM_BUBBLE_BREW_TRIGGER_MISSILE,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    );
}

/// `49738` - Internal Combustion (`brewfest.cpp:503-520`).
fn handle_botm_internal_combustion(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    cast_self_on_after_remove(
        ctx,
        hook,
        SPELL_BOTM_BELCH_FIRE_VISUAL,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    );
}

/// `49962` - Jungle Madness! (`brewfest.cpp:527-544`).
fn handle_botm_jungle_madness(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterCast {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    ctx.cast_triggered(
        caster_guid,
        caster_guid,
        SPELL_BOTM_JUNGLE_BREW_VISION_EFFECT,
    );
}

/// `50243` - Teach Language (`brewfest.cpp:552-570`).
fn handle_botm_teach_language(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || !ctx.caster.is_player
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    let spell_id = if ctx.caster.team_is_horde {
        SPELL_LEARN_GOBLIN_BINARY
    } else {
        SPELL_LEARN_GNOMISH_BINARY
    };
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

/// `42254`..=`43961` - Weak Alcohol (`brewfest.cpp:577-594`).
fn handle_botm_weak_alcohol(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterCast {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    ctx.cast_triggered(
        caster_guid,
        caster_guid,
        SPELL_BOTM_CREATE_EMPTY_BREW_BOTTLE,
    );
}

/// `51694` - BOTM - Empty Bottle Throw - Resolve (`brewfest.cpp:602-628`).
fn handle_botm_empty_bottle_throw_resolve(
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
    let hit_target = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty());
    if let Some(target_guid) = hit_target {
        ctx.cast_triggered(
            caster_guid,
            target_guid,
            SPELL_BOTM_EMPTY_BOTTLE_THROW_IMPACT_CREATURE,
        );
        return;
    }
    let Some(dest) = ctx.hit_dest.or(ctx.expl_dest) else {
        return;
    };
    let orig = ctx.original_caster_guid;
    let cast_item = ctx.cast_item_guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: caster_guid,
        target: ObjectGuid::EMPTY,
        spell_id: SPELL_BOTM_EMPTY_BOTTLE_THROW_IMPACT_GROUND,
        dest: Some(dest),
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: orig,
        triggering_aura_spell_id: None,
        cast_item_guid: cast_item,
    });
}

fn aura_count_like_cpp(unit: &UnitScriptSnapshotLikeCpp, spell_id: u32) -> u32 {
    let stack_sum: u32 = unit
        .active_aura_stacks
        .iter()
        .filter(|&&(id, _)| id == spell_id)
        .map(|&(_, stacks)| u32::from(stacks.max(1)))
        .sum();
    let id_count = u32::try_from(
        unit.active_aura_spell_ids
            .iter()
            .filter(|&&id| id == spell_id)
            .count(),
    )
    .unwrap_or(u32::MAX);
    stack_sum.max(id_count)
}

/// `24930` - Hallow's End Candy (`hallows_end.cpp:50-67`).
fn handle_hallow_end_candy(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    ctx.cast_triggered(
        caster_guid,
        caster_guid,
        pick_random_u32(&HALLOWS_END_CANDY_SPELLS),
    );
}

/// `24926` - Hallow's End Candy (Pirate) (`hallows_end.cpp:69-98`).
fn handle_hallow_end_candy_pirate(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    let is_female = ctx.amount == 1
        || get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid)
            .is_some_and(|st| (st.flag_bits & PIRATE_CANDY_FEMALE_BIT) != 0);
    let spell_id = if is_female {
        SPELL_HALLOWS_END_CANDY_FEMALE_DEFIAS_PIRATE
    } else {
        SPELL_HALLOWS_END_CANDY_MALE_DEFIAS_PIRATE
    };
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            if is_female {
                ctx.with_runtime_state_mut(|st| {
                    st.flag_bits |= PIRATE_CANDY_FEMALE_BIT;
                });
            }
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                spell_id,
                TRIGGERED_FULL_MASK_LIKE_CPP,
            ));
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            aura_remove_default(ctx, owner_guid, spell_id);
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `24750` - Trick (`hallows_end.cpp:114-170`).
fn handle_hallow_end_trick(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .filter(|target| target.is_player && !target.guid.is_empty())
        .map(|target| target.guid)
    else {
        return;
    };
    let is_female = (ctx.state.flag_bits & TARGET_FEMALE_FLAG) != 0;
    let spell_id = match rand::thread_rng().gen_range(0_u32..=5_u32) {
        1 => {
            if is_female {
                SPELL_LEPER_GNOME_COSTUME_FEMALE
            } else {
                SPELL_LEPER_GNOME_COSTUME_MALE
            }
        }
        2 => {
            if is_female {
                SPELL_PIRATE_COSTUME_FEMALE
            } else {
                SPELL_PIRATE_COSTUME_MALE
            }
        }
        3 => {
            if is_female {
                SPELL_GHOST_COSTUME_FEMALE
            } else {
                SPELL_GHOST_COSTUME_MALE
            }
        }
        4 => {
            if is_female {
                SPELL_NINJA_COSTUME_FEMALE
            } else {
                SPELL_NINJA_COSTUME_MALE
            }
        }
        5 => SPELL_SKELETON_COSTUME,
        _ => SPELL_TRICK_BUFF,
    };
    ctx.cast_triggered(caster_guid, target_guid, spell_id);
}

/// `24751` - Trick or Treat (`hallows_end.cpp:182-204`).
fn handle_hallow_end_trick_or_treat(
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
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .filter(|target| target.is_player && !target.guid.is_empty())
        .map(|target| target.guid)
    else {
        return;
    };
    let chosen = if roll_chance_i32(50) {
        SPELL_TRICK
    } else {
        SPELL_TREAT
    };
    ctx.cast_triggered(caster_guid, target_guid, chosen);
    ctx.cast_triggered(caster_guid, target_guid, SPELL_TRICKED_OR_TREATED);
}

/// `44436` - Tricky Treat (`hallows_end.cpp:206-230`).
fn handle_hallow_end_tricky_treat(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    if ctx.caster.has_aura(SPELL_TRICKY_TREAT_TRIGGER)
        && aura_count_like_cpp(&ctx.caster, SPELL_TRICKY_TREAT_SPEED) > 3
        && roll_chance_i32(33)
    {
        ctx.cast_triggered(caster_guid, caster_guid, SPELL_UPSET_TUMMY);
    }
}

/// `24717`..=`24741` - Hallowed Wand (`hallows_end.cpp:244-297`).
fn handle_hallow_end_wand(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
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
    let is_female = (ctx.state.flag_bits & TARGET_FEMALE_FLAG) != 0;
    let spell_id = match ctx.spell_id {
        SPELL_HALLOWED_WAND_LEPER_GNOME => {
            if is_female {
                SPELL_LEPER_GNOME_COSTUME_FEMALE
            } else {
                SPELL_LEPER_GNOME_COSTUME_MALE
            }
        }
        SPELL_HALLOWED_WAND_PIRATE => {
            if is_female {
                SPELL_PIRATE_COSTUME_FEMALE
            } else {
                SPELL_PIRATE_COSTUME_MALE
            }
        }
        SPELL_HALLOWED_WAND_GHOST => {
            if is_female {
                SPELL_GHOST_COSTUME_FEMALE
            } else {
                SPELL_GHOST_COSTUME_MALE
            }
        }
        SPELL_HALLOWED_WAND_NINJA => {
            if is_female {
                SPELL_NINJA_COSTUME_FEMALE
            } else {
                SPELL_NINJA_COSTUME_MALE
            }
        }
        SPELL_HALLOWED_WAND_RANDOM => pick_random_u32(&HALLOWED_WAND_RANDOM_POOL),
        _ => return,
    };
    ctx.cast_triggered(caster_guid, target_guid, spell_id);
}

/// `191547` - Powder Blast (`hallows_end.cpp:299-317`).
fn handle_hallows_end_powder_blast(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    let proc_target_guid = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty());
    ctx.push_action(aura_cast_action(
        owner_guid,
        owner_guid,
        SPELL_HALLOWS_END_DUMMY_NUKE,
        0,
    ));
    if let Some(proc_target_guid) = proc_target_guid {
        ctx.push_action(aura_cast_action(
            proc_target_guid,
            owner_guid,
            SPELL_HALLOWS_END_DREAD_FERTILIZER,
            0,
        ));
    }
}
