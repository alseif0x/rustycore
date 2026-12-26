// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Priest `SpellScript` + `AuraScript` implementations (Part B1: `spell_priest.cpp`
//! lines 1661–1911, 6 `ScriptName` registrations from
//! `spell_pri_power_of_the_dark_side` through `spell_pri_power_word_solace`,
//! plus `SCRIPT_NAMES_B`, `register_b`, and shared Part B helpers).

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All 29 exact `ScriptName` registrations from the second half of C++
/// `AddSC_priest_spell_scripts()` (`spell_priest.cpp:2780-2808`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_B: &[&str] = &[
    "spell_pri_power_of_the_dark_side",
    "spell_pri_power_of_the_dark_side_damage_bonus",
    "spell_pri_power_of_the_dark_side_healing_bonus",
    "spell_pri_power_word_radiance",
    "spell_pri_power_word_shield",
    "spell_pri_power_word_solace",
    "spell_pri_prayer_of_mending_dummy",
    "spell_pri_prayer_of_mending",
    "spell_pri_prayer_of_mending_jump",
    "spell_pri_holy_10_1_class_set_2pc",
    "spell_pri_holy_10_1_class_set_2pc_chooser",
    "spell_pri_holy_10_1_class_set_4pc",
    "spell_pri_holy_10_1_class_set_4pc_aura",
    "spell_pri_purge_the_wicked",
    "spell_pri_purge_the_wicked_dummy",
    "spell_pri_rapture",
    "spell_pri_sins_of_the_many",
    "spell_pri_spirit_of_redemption",
    "spell_pri_shadow_covenant",
    "spell_pri_shadow_mend",
    "spell_pri_shadow_mend_periodic_damage",
    "spell_pri_trail_of_light",
    "spell_pri_t3_4p_bonus",
    "spell_pri_t5_heal_2p_bonus",
    "spell_pri_t10_heal_2p_bonus",
    "spell_pri_twist_of_fate",
    "spell_pri_vampiric_embrace",
    "spell_pri_vampiric_embrace_target",
    "spell_pri_vampiric_touch",
];

// C++ `enum PriestSpells` (`spell_priest.cpp:42-173`) used in Part B1 / shared with B2–B3.
const SPELL_PRIEST_ATONEMENT_EFFECT: u32 = 194_384;
const SPELL_PRIEST_BENEVOLENCE: u32 = 415_416;
const SPELL_PRIEST_HOLY_WORD_SERENITY: u32 = 2_050;
const SPELL_PRIEST_MASTERY_GRACE: u32 = 271_534;
const SPELL_PRIEST_POWER_OF_THE_DARK_SIDE: u32 = 198_069;
const SPELL_PRIEST_POWER_OF_THE_DARK_SIDE_TINT: u32 = 225_795;
pub(super) const SPELL_PRIEST_POWER_WORD_SHIELD: u32 = 17;
const SPELL_PRIEST_POWER_WORD_SOLACE_ENERGIZE: u32 = 129_253;
const SPELL_PRIEST_RAPTURE: u32 = 47_536;
const SPELL_PRIEST_SHIELD_DISCIPLINE: u32 = 197_045;
const SPELL_PRIEST_SHIELD_DISCIPLINE_EFFECT: u32 = 47_755;
const SPELL_PRIEST_STRENGTH_OF_SOUL: u32 = 197_535;
const SPELL_PRIEST_STRENGTH_OF_SOUL_EFFECT: u32 = 197_548;
const SPELL_PRIEST_TRINITY_EFFECT: u32 = 214_206;
const SPELL_PVP_RULES_ENABLED_HARDCODED: u32 = 134_735;

/// Holy Priest specialization passive (`ChrSpecialization::PriestHoly = 257`).
const SPELL_PRIEST_HOLY_SPEC_PASSIVE: u32 = 137_032;

/// C++ `SPELL_VISUAL_PRIEST_POWER_WORD_RADIANCE` (`spell_priest.cpp:177`).
const SPELL_VISUAL_PRIEST_POWER_WORD_RADIANCE: u32 = 52_872;

// C++ `AuraRemoveMode` discriminants (`SpellAuraDefines.h:63-72`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
const AURA_REMOVE_BY_ENEMY_SPELL: u8 = 4;

/// C++ `TRIGGERED_IGNORE_CAST_IN_PROGRESS` (`SpellDefines.h:247`).
pub(super) const TRIGGERED_IGNORE_CAST_IN_PROGRESS: u32 = 0x0000_0020;

// Default DB2 fallbacks when snapshot context does not carry sibling aura amounts.
const DEFAULT_POWER_OF_THE_DARK_SIDE_PCT: i32 = 50;
const DEFAULT_PWR_RADIANCE_EXTRA_TARGETS: usize = 4;
const DEFAULT_MASTERY_GRACE_PCT: i32 = 10;
const DEFAULT_RAPTURE_ABSORB_PCT: i32 = 200;
const DEFAULT_BENEVOLENCE_PCT: i32 = 3;

/// Register all 29 Priest Part B `ScriptName` bindings (`priest_b1` + `priest_b2` + `priest_b3`).
pub(crate) fn register_b(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_pri_power_of_the_dark_side",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_power_of_the_dark_side,
        ),
    );
    reg.register_spell_script(
        "spell_pri_power_of_the_dark_side_damage_bonus",
        SpellScriptHandlerLikeCpp::new(&[Sh::CalcDamage], handle_power_of_the_dark_side_damage),
    );
    reg.register_spell_script(
        "spell_pri_power_of_the_dark_side_healing_bonus",
        SpellScriptHandlerLikeCpp::new(&[Sh::CalcHealing], handle_power_of_the_dark_side_healing),
    );
    reg.register_spell_script(
        "spell_pri_power_word_radiance",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_power_word_radiance,
        ),
    );
    reg.register_aura_script(
        "spell_pri_power_word_shield",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::DoEffectCalcAmount,
                Ah::AfterEffectApply,
                Ah::AfterEffectRemove,
            ],
            handle_power_word_shield,
        ),
    );
    reg.register_spell_script(
        "spell_pri_power_word_solace",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectLaunch], handle_power_word_solace),
    );

    super::priest_b2::register_b2(reg);
    super::priest_b3::register_b3(reg);
}

/// Exact integer equivalent of C++ `CalculatePct(int32 base, int32 pct)`.
pub(super) fn calculate_pct_i32(base: i32, pct: i32) -> i32 {
    let prod = (i64::from(base) * i64::from(pct)) / 100;
    prod.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Exact integer equivalent of C++ `CalculatePct(uint32 base, int32 pct)`.
pub(super) fn calculate_pct_u32(base: u32, pct: i32) -> u32 {
    if pct <= 0 || base == 0 {
        return 0;
    }
    let prod = (u64::from(base) * u64::from(pct.unsigned_abs())) / 100;
    prod.min(u64::from(u32::MAX)) as u32
}

/// C++ `AddPct(float& base, int32 pct)` in lossless `f64`.
fn add_pct_f64(value: &mut f64, pct: i32) {
    *value += *value * f64::from(pct) / 100.0;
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

/// C++ `Trinity::SelectRandomInjuredTargets` player-priority truncation on GUID lists.
pub(super) fn select_random_priority_targets(targets: &mut Vec<ObjectGuid>, max_targets: usize) {
    if max_targets == 0 {
        targets.clear();
        return;
    }
    if targets.len() <= max_targets {
        return;
    }
    let mut players = Vec::new();
    let mut others = Vec::new();
    for guid in targets.drain(..) {
        if guid.is_player() {
            players.push(guid);
        } else {
            others.push(guid);
        }
    }
    let mut rng = rand::thread_rng();
    for pool in [&mut players, &mut others] {
        while targets.len() < max_targets && !pool.is_empty() {
            let idx = rng.gen_range(0..pool.len());
            targets.push(pool.swap_remove(idx));
        }
    }
}

/// Build an aura-triggered `ScriptActionLikeCpp::CastSpell` with no BP overrides.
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

/// Build an aura-triggered `ScriptActionLikeCpp::CastSpell` with explicit BP overrides.
pub(super) fn aura_cast_bp(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    bp: [Option<i32>; 3],
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp,
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}

/// Emit a `ScriptActionLikeCpp::CastSpell` from a `SpellScript` with custom flags and BP overrides.
pub(super) fn emit_spell_cast_flags(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
    bp: [Option<i32>; 3],
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp,
        original_caster: ctx.original_caster_guid,
        triggering_aura_spell_id: None,
        cast_item_guid: ctx.cast_item_guid,
    });
}

/// Read an aura's cached percentage from `i32_slots[0]`, falling back to `default_pct`.
pub(super) fn aura_state_pct_or_default(
    owner_guid: ObjectGuid,
    spell_id: u32,
    default_pct: i32,
) -> i32 {
    get_aura_script_state_like_cpp(owner_guid, spell_id, owner_guid)
        .filter(|st| st.i32_slots[0] > 0)
        .map_or(default_pct, |st| st.i32_slots[0])
}

fn is_holy_priest(unit: &UnitScriptSnapshotLikeCpp) -> bool {
    unit.has_aura(SPELL_PRIEST_HOLY_SPEC_PASSIVE)
        || unit.has_known_spell(SPELL_PRIEST_HOLY_SPEC_PASSIVE)
        || unit.has_known_spell(SPELL_PRIEST_HOLY_WORD_SERENITY)
}

/// `198069` — Power of the Dark Side (`spell_pri_power_of_the_dark_side`, `spell_priest.cpp:1661-1685`).
fn handle_power_of_the_dark_side(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || ctx.caster_guid.is_empty() {
        return;
    }
    let caster = ctx.caster_guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            let bonus_pct = if ctx.amount > 0 {
                ctx.amount
            } else {
                DEFAULT_POWER_OF_THE_DARK_SIDE_PCT
            };
            with_aura_script_state_mut_like_cpp(
                caster,
                SPELL_PRIEST_POWER_OF_THE_DARK_SIDE,
                caster,
                |st| {
                    st.i32_slots[0] = bonus_pct;
                },
            );
            ctx.push_action(aura_cast_simple(
                caster,
                caster,
                SPELL_PRIEST_POWER_OF_THE_DARK_SIDE_TINT,
                None,
            ));
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            cleanup_aura_state_like_cpp(caster, SPELL_PRIEST_POWER_OF_THE_DARK_SIDE, caster);
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: caster,
                spell_id: SPELL_PRIEST_POWER_OF_THE_DARK_SIDE_TINT,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}

/// `47666` / `373130` — Power of the Dark Side damage bonus (`spell_priest.cpp:1689-1706`).
fn handle_power_of_the_dark_side_damage(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::CalcDamage
        || ctx.hit_damage <= 0
        || !ctx.caster.has_aura(SPELL_PRIEST_POWER_OF_THE_DARK_SIDE)
    {
        return;
    }
    let pct = aura_state_pct_or_default(
        ctx.caster.guid,
        SPELL_PRIEST_POWER_OF_THE_DARK_SIDE,
        DEFAULT_POWER_OF_THE_DARK_SIDE_PCT,
    );
    let bonus = calculate_pct_i32(ctx.hit_damage, pct);
    ctx.hit_damage = ctx.hit_damage.saturating_add(bonus);
}

/// `47750` / `400187` — Power of the Dark Side healing bonus (`spell_priest.cpp:1710-1727`).
fn handle_power_of_the_dark_side_healing(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::CalcHealing
        || ctx.hit_heal <= 0
        || !ctx.caster.has_aura(SPELL_PRIEST_POWER_OF_THE_DARK_SIDE)
    {
        return;
    }
    let pct = aura_state_pct_or_default(
        ctx.caster.guid,
        SPELL_PRIEST_POWER_OF_THE_DARK_SIDE,
        DEFAULT_POWER_OF_THE_DARK_SIDE_PCT,
    );
    let bonus = calculate_pct_i32(ctx.hit_heal, pct);
    ctx.hit_heal = ctx.hit_heal.saturating_add(bonus);
}

/// `194509` — Power Word: Radiance (`spell_pri_power_word_radiance`, `spell_priest.cpp:1730-1803`).
fn handle_power_word_radiance(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            if ctx.effect_index != 1 {
                return;
            }
            let expl_guid = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty());
            let extra_targets = usize::try_from(ctx.effect_value)
                .ok()
                .filter(|&v| v > 0)
                .unwrap_or(DEFAULT_PWR_RADIANCE_EXTRA_TARGETS);
            let max_targets = extra_targets.saturating_add(1);
            if ctx.target_list.len() > max_targets {
                if let Some(expl) = expl_guid
                    && let Some(pos) = ctx.target_list.iter().position(|&g| g == expl)
                {
                    let chosen = ctx.target_list.remove(pos);
                    ctx.target_list.insert(0, chosen);
                }
                ctx.target_list.truncate(max_targets);
            }
            let mut visual_count = 0_i32;
            let mut first_visual = None;
            for &guid in &ctx.target_list {
                if Some(guid) == expl_guid {
                    continue;
                }
                if first_visual.is_none() {
                    first_visual = Some(guid);
                }
                visual_count = visual_count.saturating_add(1);
            }
            ctx.state.i32_slots[1] = visual_count;
            ctx.state.guid_slot = first_visual;
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != 0 {
                return;
            }
            if ctx.target.is_some() && ctx.state.i32_slots[1] > 0 {
                ctx.state.i32_slots[0] =
                    i32::try_from(SPELL_VISUAL_PRIEST_POWER_WORD_RADIANCE).unwrap_or(i32::MAX);
                ctx.state.f32_slots[0] = 70.0;
            }
        }
        _ => {}
    }
}

fn calc_power_word_shield_amount(ctx: &mut AuraScriptCtxLikeCpp) {
    ctx.can_be_recalculated = false;
    if ctx.caster_guid.is_empty() {
        return;
    }
    let caster_snap = if ctx.caster_guid == ctx.owner.guid {
        &ctx.owner
    } else {
        ctx.target.as_ref().unwrap_or(&ctx.owner)
    };
    let mut modified = f64::from(caster_snap.spell_power.max(0)) * 336.0_f64 / 100.0_f64;
    if caster_snap.is_player {
        if caster_snap.has_aura(SPELL_PRIEST_MASTERY_GRACE)
            && (ctx.owner.has_aura(SPELL_PRIEST_ATONEMENT_EFFECT)
                || ctx.owner.has_aura(SPELL_PRIEST_TRINITY_EFFECT))
        {
            let pct = aura_state_pct_or_default(
                ctx.caster_guid,
                SPELL_PRIEST_MASTERY_GRACE,
                DEFAULT_MASTERY_GRACE_PCT,
            );
            add_pct_f64(&mut modified, pct);
        }
        if !is_holy_priest(caster_snap) {
            modified *= 1.25_f64;
            if caster_snap.has_aura(SPELL_PVP_RULES_ENABLED_HARDCODED) {
                modified = modified * 4.0_f64 / 5.0_f64;
            }
        }
    }
    if caster_snap.has_aura(SPELL_PRIEST_RAPTURE) {
        let pct = aura_state_pct_or_default(
            ctx.caster_guid,
            SPELL_PRIEST_RAPTURE,
            DEFAULT_RAPTURE_ABSORB_PCT,
        );
        add_pct_f64(&mut modified, pct);
    }
    if caster_snap.has_aura(SPELL_PRIEST_BENEVOLENCE) {
        let pct = aura_state_pct_or_default(
            ctx.caster_guid,
            SPELL_PRIEST_BENEVOLENCE,
            DEFAULT_BENEVOLENCE_PCT,
        );
        add_pct_f64(&mut modified, pct);
    }
    ctx.amount = modified.clamp(0.0, f64::from(i32::MAX)) as i32;
}

/// `17` — Power Word: Shield (`spell_pri_power_word_shield`, `spell_priest.cpp:1806-1890`).
fn handle_power_word_shield(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoEffectCalcAmount => calc_power_word_shield_amount(ctx),
        AuraHookKindLikeCpp::AfterEffectApply => {
            if ctx.caster_guid.is_empty() {
                return;
            }
            let has_strength_of_soul = if ctx.caster_guid == ctx.owner.guid {
                ctx.owner.has_aura(SPELL_PRIEST_STRENGTH_OF_SOUL)
            } else {
                ctx.target
                    .as_ref()
                    .is_some_and(|c| c.has_aura(SPELL_PRIEST_STRENGTH_OF_SOUL))
            };
            if has_strength_of_soul {
                ctx.push_action(aura_cast_simple(
                    ctx.caster_guid,
                    ctx.owner.guid,
                    SPELL_PRIEST_STRENGTH_OF_SOUL_EFFECT,
                    Some(ctx.spell_id),
                ));
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let trigger_shield_discipline = !ctx.caster_guid.is_empty()
                && ctx.remove_mode == AURA_REMOVE_BY_ENEMY_SPELL
                && if ctx.caster_guid == ctx.owner.guid {
                    ctx.owner.has_aura(SPELL_PRIEST_SHIELD_DISCIPLINE)
                } else {
                    ctx.target
                        .as_ref()
                        .is_some_and(|c| c.has_aura(SPELL_PRIEST_SHIELD_DISCIPLINE))
                };
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: ctx.owner.guid,
                spell_id: SPELL_PRIEST_STRENGTH_OF_SOUL_EFFECT,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
            if trigger_shield_discipline {
                ctx.push_action(aura_cast_simple(
                    ctx.caster_guid,
                    ctx.caster_guid,
                    SPELL_PRIEST_SHIELD_DISCIPLINE_EFFECT,
                    Some(ctx.spell_id),
                ));
            }
        }
        _ => {}
    }
}

/// `129250` — Power Word: Solace (`spell_pri_power_word_solace`, `spell_priest.cpp:1893-1911`).
fn handle_power_word_solace(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectLaunch || ctx.effect_index != 1 {
        return;
    }
    let caster = ctx.caster.guid;
    emit_spell_cast_flags(
        ctx,
        caster,
        caster,
        SPELL_PRIEST_POWER_WORD_SOLACE_ENERGIZE,
        TRIGGERED_IGNORE_CAST_IN_PROGRESS,
        [Some(ctx.effect_value / 100), None, None],
    );
}
