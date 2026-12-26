// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Rogue `SpellScript` + `AuraScript` implementations faithfully ported from
//! TrinityCore 3.4.3 `src/server/scripts/Spells/spell_rogue.cpp`
//! (`AddSC_rogue_spell_scripts`, all 29 exact `ScriptName` registrations across
//! 31 C++ classes, including `RegisterSpellAndAuraScriptPair` for
//! `spell_rog_killing_spree` and `spell_rog_tricks_of_the_trade`).

mod rogue_1;
mod rogue_2;

#[cfg(test)]
pub(crate) use rogue_2::roll_the_bones_buff_count;

use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::AuraScriptCtxLikeCpp;
use crate::spell_scripts::hooks::ScriptActionLikeCpp;
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All 29 exact `ScriptName` values registered by C++
/// `AddSC_rogue_spell_scripts()` (`spell_rogue.cpp:1038-1069`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES: &[&str] = &[
    "spell_rog_backstab",
    "spell_rog_blackjack",
    "spell_rog_blade_flurry",
    "spell_rog_cheat_death",
    "spell_rog_deadly_poison",
    "spell_rog_envenom",
    "spell_rog_eviscerate",
    "spell_rog_grand_melee",
    "spell_rog_honor_among_thieves",
    "spell_rog_killing_spree",
    "spell_rog_kingsbane",
    "spell_rog_mastery_main_gauche",
    "spell_rog_pickpocket",
    "spell_rog_prey_on_the_weak",
    "spell_rog_restless_blades",
    "spell_rog_roll_the_bones",
    "spell_rog_rupture",
    "spell_rog_ruthlessness",
    "spell_rog_shadowstrike",
    "spell_rog_sinister_strike",
    "spell_rog_stealth",
    "spell_rog_symbols_of_death",
    "spell_rog_tricks_of_the_trade",
    "spell_rog_tricks_of_the_trade_proc",
    "spell_rog_turn_the_tables",
    "spell_rog_turn_the_tables_periodic_check",
    "spell_rog_vanish",
    "spell_rog_vanish_aura",
    "spell_rog_venomous_wounds",
];

// Exact C++ `enum RogueSpells` constants (`spell_rogue.cpp:37-86`).
pub(super) const SPELL_ROGUE_ADRENALINE_RUSH: u32 = 13_750;
pub(super) const SPELL_ROGUE_BETWEEN_THE_EYES: u32 = 199_804;
pub(super) const SPELL_ROGUE_BLACKJACK_TALENT: u32 = 379_005;
pub(super) const SPELL_ROGUE_BLACKJACK: u32 = 394_119;
pub(super) const SPELL_ROGUE_BLADE_FLURRY: u32 = 13_877;
pub(super) const SPELL_ROGUE_BLADE_FLURRY_EXTRA_ATTACK: u32 = 22_482;
pub(super) const SPELL_ROGUE_BROADSIDE: u32 = 193_356;
pub(super) const SPELL_ROGUE_BURIED_TREASURE: u32 = 199_600;
pub(super) const SPELL_ROGUE_CHEAT_DEATH_DUMMY: u32 = 31_231;
pub(super) const SPELL_ROGUE_CHEATED_DEATH: u32 = 45_181;
pub(super) const SPELL_ROGUE_CHEATING_DEATH: u32 = 45_182;
pub(super) const SPELL_ROGUE_DEATH_FROM_ABOVE: u32 = 152_150;
pub(super) const SPELL_ROGUE_GRAND_MELEE: u32 = 193_358;
pub(super) const SPELL_ROGUE_GRAPPLING_HOOK: u32 = 195_457;
pub(super) const SPELL_ROGUE_KILLING_SPREE: u32 = 51_690;
pub(super) const SPELL_ROGUE_KILLING_SPREE_TELEPORT: u32 = 57_840;
pub(super) const SPELL_ROGUE_KILLING_SPREE_WEAPON_DMG: u32 = 57_841;
pub(super) const SPELL_ROGUE_KILLING_SPREE_DMG_BUFF: u32 = 61_851;
pub(super) const SPELL_ROGUE_MARKED_FOR_DEATH: u32 = 137_619;
pub(super) const SPELL_ROGUE_MASTER_OF_SUBTLETY_DAMAGE_PERCENT: u32 = 31_665;
pub(super) const SPELL_ROGUE_MASTER_OF_SUBTLETY_PASSIVE: u32 = 31_223;
pub(super) const SPELL_ROGUE_MAIN_GAUCHE: u32 = 86_392;
pub(super) const SPELL_ROGUE_PREMEDITATION_PASSIVE: u32 = 343_160;
pub(super) const SPELL_ROGUE_PREMEDITATION_AURA: u32 = 343_173;
pub(super) const SPELL_ROGUE_PREY_ON_THE_WEAK_TALENT: u32 = 131_511;
pub(super) const SPELL_ROGUE_PREY_ON_THE_WEAK: u32 = 255_909;
pub(super) const SPELL_ROGUE_RUTHLESS_PRECISION: u32 = 193_357;
pub(super) const SPELL_ROGUE_SANCTUARY: u32 = 98_877;
pub(super) const SPELL_ROGUE_SKULL_AND_CROSSBONES: u32 = 199_603;
pub(super) const SPELL_ROGUE_SHADOW_FOCUS: u32 = 108_209;
pub(super) const SPELL_ROGUE_SHADOW_FOCUS_EFFECT: u32 = 112_942;
pub(super) const SPELL_ROGUE_SLICE_AND_DICE: u32 = 315_496;
pub(super) const SPELL_ROGUE_SPRINT: u32 = 2_983;
pub(super) const SPELL_ROGUE_STEALTH: u32 = 1_784;
pub(super) const SPELL_ROGUE_STEALTH_STEALTH_AURA: u32 = 158_185;
pub(super) const SPELL_ROGUE_STEALTH_SHAPESHIFT_AURA: u32 = 158_188;
pub(super) const SPELL_ROGUE_SYMBOLS_OF_DEATH_CRIT_AURA: u32 = 227_151;
pub(super) const SPELL_ROGUE_SYMBOLS_OF_DEATH_RANK2: u32 = 328_077;
pub(super) const SPELL_ROGUE_TRUE_BEARING: u32 = 193_359;
pub(super) const SPELL_ROGUE_TURN_THE_TABLES_BUFF: u32 = 198_027;
pub(super) const SPELL_ROGUE_VANISH: u32 = 1_856;
pub(super) const SPELL_ROGUE_VANISH_AURA: u32 = 11_327;
pub(super) const SPELL_ROGUE_TRICKS_OF_THE_TRADE: u32 = 57_934;
pub(super) const SPELL_ROGUE_TRICKS_OF_THE_TRADE_PROC: u32 = 59_628;
pub(super) const SPELL_ROGUE_HONOR_AMONG_THIEVES_ENERGIZE: u32 = 51_699;
pub(super) const SPELL_ROGUE_T5_2P_SET_BONUS: u32 = 37_169;
pub(super) const SPELL_ROGUE_VENOMOUS_WOUNDS: u32 = 79_134;

/// Default Deathmantle 2P (`37169`, `EFFECT_0`) flat bonus damage per combo point.
pub(super) const T5_2P_BONUS_PER_COMBO_POINT: i32 = 40;

/// Canonical `PowerType::Energy` raw byte (`3`), matching `executor_sync::power_type_from_u8`.
pub(super) const POWER_ENERGY_U8: u8 = 3;

/// C++ `AuraRemoveMode` discriminants (`SpellAuraDefines.h:66,71`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
pub(super) const AURA_REMOVE_BY_DEATH: u8 = 6;

/// Runtime scratch bit set by `spell_rog_tricks_of_the_trade` /
/// `spell_rog_tricks_of_the_trade_proc` on `AfterEffectRemove` when
/// `ThreatManager::UnregisterRedirectThreat(57934)` runs.
pub(crate) const TRICKS_REDIRECT_CLEARED_FLAG: u32 = 1 << 0;

/// Register all 29 Rogue `ScriptName` bindings into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    rogue_1::register(reg);
    rogue_2::register(reg);
}

/// Canonical runtime-state caster key for self-owned Rogue auras (normalizes
/// empty `caster_guid` from snapshot proc/absorb dispatch to `ctx.owner.guid`).
pub(super) fn effective_self_caster(ctx: &AuraScriptCtxLikeCpp) -> ObjectGuid {
    if ctx.caster_guid.is_empty() {
        ctx.owner.guid
    } else {
        ctx.caster_guid
    }
}

/// Pack an `ObjectGuid` losslessly into 4 `i32` slots in `AuraScriptRuntimeStateLikeCpp::ring_i32`.
pub(super) fn push_guid_to_ring(ring: &mut Vec<i32>, guid: ObjectGuid) {
    let hi = guid.high_value().to_le_bytes();
    let lo = guid.low_value().to_le_bytes();
    ring.push(i32::from_le_bytes([hi[0], hi[1], hi[2], hi[3]]));
    ring.push(i32::from_le_bytes([hi[4], hi[5], hi[6], hi[7]]));
    ring.push(i32::from_le_bytes([lo[0], lo[1], lo[2], lo[3]]));
    ring.push(i32::from_le_bytes([lo[4], lo[5], lo[6], lo[7]]));
}

/// Unpack all `ObjectGuid` values stored by [`push_guid_to_ring`].
pub(super) fn read_guids_from_ring(ring: &[i32]) -> Vec<ObjectGuid> {
    ring.chunks_exact(4)
        .map(|chunk| {
            let b0 = chunk[0].to_le_bytes();
            let b1 = chunk[1].to_le_bytes();
            let b2 = chunk[2].to_le_bytes();
            let b3 = chunk[3].to_le_bytes();
            let hi = i64::from_le_bytes([b0[0], b0[1], b0[2], b0[3], b1[0], b1[1], b1[2], b1[3]]);
            let lo = i64::from_le_bytes([b2[0], b2[1], b2[2], b2[3], b3[0], b3[1], b3[2], b3[3]]);
            ObjectGuid::new(hi, lo)
        })
        .collect()
}

/// Returns true if `spell_id` is a Rogue finishing move (a spell with a
/// `POWER_COMBO_POINTS` cost, mirroring C++ `IsFinishingMove` at
/// `spell_rogue.cpp:100-103`).
pub(super) const fn is_finishing_move_spell_id(spell_id: u32) -> bool {
    matches!(
        spell_id,
        // Eviscerate (WotLK ranks + 3.4.3/modern ID) & Dispatch
        2_098
            | 6_760
            | 6_761
            | 6_762
            | 8_623
            | 8_624
            | 11_299
            | 11_300
            | 26_865
            | 31_016
            | 48_667
            | 48_668
            | 196_819
            // Envenom (WotLK ranks + 3.4.3 ID)
            | 32_645
            | 32_684
            | 57_992
            | 57_993
            // Rupture (WotLK ranks + 3.4.3 ID)
            | 1_943
            | 8_639
            | 8_640
            | 11_273
            | 11_274
            | 11_275
            | 26_867
            | 48_671
            | 48_672
            // Kidney Shot
            | 408
            | 8_643
            // Slice and Dice (WotLK ranks + 3.4.3 ID)
            | 5_171
            | 6_774
            | SPELL_ROGUE_SLICE_AND_DICE
            // Expose Armor & Deadly Throw
            | 8_647
            | 26_679
            | 48_673
            | 48_674
            // Outlaw / Sub / Sin finishers
            | SPELL_ROGUE_BETWEEN_THE_EYES
            | SPELL_ROGUE_DEATH_FROM_ABOVE
            | 121_411
            | 193_316
            | 195_452
            | 280_719
            | 315_508
            | 319_175
    )
}

/// Mirror C++ `GetFinishingMoveCPCost(Spell const*)` (`spell_rogue.cpp:90-96`):
/// returns `Some(spent_cp)` when `ctx.proc_spell_id` is a finishing move,
/// reading combo points from `ctx.owner.combo_points` (flooring to `1` when
/// already deducted prior to proc dispatch).
pub(super) fn finishing_move_cp_cost(ctx: &AuraScriptCtxLikeCpp) -> Option<i32> {
    if !is_finishing_move_spell_id(ctx.proc_spell_id) {
        return None;
    }
    let spent = if ctx.owner.combo_points > 0 {
        i32::from(ctx.owner.combo_points)
    } else {
        1
    };
    Some(spent)
}

/// Integer-safe C++ `Unit::CountPctFromMaxHealth(pct)` returning `u64`.
pub(super) fn count_pct_from_max_health_u64(max_health: u64, pct: i32) -> u64 {
    if pct <= 0 || max_health == 0 {
        return 0;
    }
    let val = u128::from(max_health).saturating_mul(u128::from(pct.unsigned_abs())) / 100;
    u64::try_from(val).unwrap_or(u64::MAX)
}

/// Check whether the aura caster snapshot carries `aura_spell_id` (supplied via
/// `ctx.target` on cross-unit auras or `ctx.owner` on self-cast auras).
pub(super) fn caster_snapshot_has_aura(ctx: &AuraScriptCtxLikeCpp, aura_spell_id: u32) -> bool {
    if ctx.caster_guid.is_empty() {
        return false;
    }
    ctx.target
        .as_ref()
        .filter(|snap| snap.guid == ctx.caster_guid || snap.guid.is_empty())
        .is_some_and(|caster| caster.has_aura(aura_spell_id))
        || (ctx.owner.guid == ctx.caster_guid && ctx.owner.has_aura(aura_spell_id))
}

/// Emit a `ScriptActionLikeCpp::CastSpell` action from an `AuraScript` hook
/// with explicit `TriggerCastFlags`, optional `BP0`, and triggering aura ID.
pub(super) fn aura_cast_with_flags(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
    bp0: Option<i32>,
    triggering_aura_spell_id: Option<u32>,
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [bp0, None, None],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    });
}

/// Emit a `TRIGGERED_FULL_MASK` `CastSpell` action from an `AuraScript` hook.
pub(super) fn aura_cast_triggered(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggering_aura_spell_id: Option<u32>,
) {
    aura_cast_with_flags(
        ctx,
        caster,
        target,
        spell_id,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        triggering_aura_spell_id,
    );
}
