// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pet scaling and passive `AuraScript` implementations faithfully ported 1:1
//! from TrinityCore 3.4.3 `src/server/scripts/Spells/spell_pet.cpp` (all `22`
//! `SpellScriptLoader` classes and exact `ScriptName` registrations).
//!
//! Reference-only C++ enum entries in `spell_pet.cpp:32-87` not directly
//! referenced by script logic (`SPELL_TAMED_PET_PASSIVE_07..10`,
//! `SPELL_HUNTER_PET_SCALING_01..03`, `SPELL_PET_PASSIVE_DAMAGE_TAKEN`,
//! `SPELL_WARLOCK_PET_SCALING_01..04`, `SPELL_DEATH_KNIGHT_RUNE_WEAPON_02`,
//! `SPELL_DEATH_KNIGHT_PET_SCALING_01..02`, `SPELL_FERAL_SPIRIT_PET_UNK_01..03`,
//! `SPELL_FERAL_SPIRIT_PET_SCALING_04`, `SPELL_MAGE_PET_PASSIVE_ELEMENTAL`,
//! `SPELL_PET_HEALTH_SCALING`, `SPELL_PET_UNK_01..02`) are omitted as Rust
//! constants to keep zero `dead_code` warnings.

mod pet_1;
mod pet_2;

#[cfg(test)]
pub(crate) use pet_1::{warlock_pet_health_mod, warlock_pet_mana_mod};

use wow_core::ObjectGuid;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All `22` exact `ScriptName` strings from `SpellScriptLoader("...")`
/// constructors in `src/server/scripts/Spells/spell_pet.cpp`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES: &[&str] = &[
    "spell_gen_pet_calculate",
    "spell_warl_pet_scaling_01",
    "spell_warl_pet_scaling_02",
    "spell_warl_pet_scaling_03",
    "spell_warl_pet_scaling_04",
    "spell_warl_pet_scaling_05",
    "spell_warl_pet_passive",
    "spell_warl_pet_passive_damage_done",
    "spell_warl_pet_passive_voidwalker",
    "spell_sha_pet_scaling_04",
    "spell_hun_pet_scaling_01",
    "spell_hun_pet_scaling_02",
    "spell_hun_pet_scaling_03",
    "spell_hun_pet_scaling_04",
    "spell_hun_pet_passive_crit",
    "spell_hun_pet_passive_damage_done",
    "spell_hun_animal_handler",
    "spell_dk_avoidance_passive",
    "spell_dk_pet_scaling_01",
    "spell_dk_pet_scaling_02",
    "spell_dk_pet_scaling_03",
    "spell_dk_rune_weapon_scaling_02",
];

// ── Exact C++ constants from `spell_pet.cpp:32-87` ───────────────────────────
pub(super) const SPELL_TAMED_PET_PASSIVE_06: u32 = 19_591;
pub(super) const SPELL_HUNTER_PET_SCALING_04: u32 = 61_017;
pub(super) const SPELL_HUNTER_ANIMAL_HANDLER: u32 = 34_453;
pub(super) const SPELL_HUNTER_ANIMAL_HANDLER_R2: u32 = 34_454;

pub(super) const SPELL_PET_PASSIVE_CRIT: u32 = 35_695;
pub(super) const SPELL_WARLOCK_PET_SCALING_05: u32 = 61_013;
pub(super) const ENTRY_FELGUARD: u32 = 17_252;
pub(super) const ENTRY_VOIDWALKER: u32 = 1_860;
pub(super) const ENTRY_FELHUNTER: u32 = 417;
pub(super) const ENTRY_SUCCUBUS: u32 = 1_863;
pub(super) const ENTRY_IMP: u32 = 416;
pub(super) const SPELL_WARLOCK_GLYPH_OF_FELGUARD: u32 = 56_246;
pub(super) const SPELL_WARLOCK_GLYPH_OF_VOIDWALKER: u32 = 56_247;

pub(super) const SPELL_DEATH_KNIGHT_PET_SCALING_03: u32 = 61_697;
pub(super) const SPELL_NIGHT_OF_THE_DEAD: u32 = 55_620;
pub(super) const SPELL_NIGHT_OF_THE_DEAD_R2: u32 = 55_623;
pub(super) const ENTRY_ARMY_OF_THE_DEAD_GHOUL: u32 = 24_207;

/// Reserved runtime-state sentinel key storing per-owner [`PetOwnerStatsLikeCpp`]
/// inside `GLOBAL_AURA_SCRIPT_STATES` (automatically evicted on logout/despawn
/// by `cleanup_all_aura_states_for_unit_like_cpp`).
const PET_OWNER_STATS_STATE_ID: u32 = u32::MAX - 101;
const PET_OWNER_STATS_SEEDED_FLAG: u32 = 1 << 0;
const OWNER_STATS_RING_LEN: usize = 29;

/// Runtime-state flag bit marking that `SetCreateHealth` / `SetCreateMana` was
/// applied in `AfterEffectApply` (`spell_warl_pet_scaling_01` / `_02`).
pub(super) const PET_CREATE_STAT_APPLIED_FLAG: u32 = 1 << 0;
/// Runtime-state flag bit marking that `SetCreateHealth` / `SetCreateMana` was
/// reset to base `PetLevelInfo` in `OnEffectRemove`.
pub(super) const PET_CREATE_STAT_RESET_FLAG: u32 = 1 << 1;
/// Runtime-state flag bit marking that `Guardian::SetBonusDamage` was recorded
/// by `spell_dk_rune_weapon_scaling_02`.
pub(super) const RUNE_WEAPON_BONUS_DAMAGE_FLAG: u32 = 1 << 0;

/// Extended owner and pet-level scaling inputs mirrored from C++ `Player` /
/// `PetLevelInfo` accessors used across `spell_pet.cpp`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PetOwnerStatsLikeCpp {
    pub stamina: i32,
    pub intellect: i32,
    pub strength: i32,
    pub armor: i32,
    pub res_fire: i32,
    pub res_frost: i32,
    pub res_arcane: i32,
    pub res_nature: i32,
    pub res_shadow: i32,
    pub fire_damage_done: i32,
    pub shadow_damage_done: i32,
    pub melee_attack_power: i32,
    pub ranged_attack_power: i32,
    pub base_attack_damage: i32,
    pub mod_attack_speed_pct_base: f32,
    pub mod_spell_crit_chance: f32,
    pub mod_weapon_crit_pct: f32,
    pub mod_crit_pct: f32,
    pub rating_crit_spell: f32,
    pub rating_crit_melee: f32,
    pub mod_hit_chance: f32,
    pub rating_hit_melee: f32,
    pub mod_spell_hit_chance: f32,
    pub rating_hit_spell: f32,
    pub mod_expertise: f32,
    pub rating_expertise: f32,
    pub pet_base_health: u32,
    pub pet_base_mana: u32,
    pub pet_base_attack_power: f32,
}

impl Default for PetOwnerStatsLikeCpp {
    fn default() -> Self {
        Self {
            stamina: 0,
            intellect: 0,
            strength: 0,
            armor: 0,
            res_fire: 0,
            res_frost: 0,
            res_arcane: 0,
            res_nature: 0,
            res_shadow: 0,
            fire_damage_done: 0,
            shadow_damage_done: 0,
            melee_attack_power: 0,
            ranged_attack_power: 0,
            base_attack_damage: 0,
            mod_attack_speed_pct_base: 1.0,
            mod_spell_crit_chance: 0.0,
            mod_weapon_crit_pct: 0.0,
            mod_crit_pct: 0.0,
            rating_crit_spell: 0.0,
            rating_crit_melee: 0.0,
            mod_hit_chance: 0.0,
            rating_hit_melee: 0.0,
            mod_spell_hit_chance: 0.0,
            rating_hit_spell: 0.0,
            mod_expertise: 0.0,
            rating_expertise: 0.0,
            pet_base_health: 0,
            pet_base_mana: 0,
            pet_base_attack_power: 0.0,
        }
    }
}

/// Register all `22` pet `AuraScript` bindings from `spell_pet.cpp` into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    pet_1::register(reg);
    pet_2::register(reg);
}

#[cfg_attr(not(test), allow(dead_code))]
#[inline]
fn f32_to_i32_bits(val: f32) -> i32 {
    i32::from_le_bytes(val.to_le_bytes())
}

#[inline]
fn i32_bits_to_f32(raw: i32) -> f32 {
    f32::from_le_bytes(raw.to_le_bytes())
}

#[cfg_attr(not(test), allow(dead_code))]
#[inline]
fn u32_to_i32_bits(val: u32) -> i32 {
    i32::from_le_bytes(val.to_le_bytes())
}

#[inline]
fn i32_bits_to_u32(raw: i32) -> u32 {
    u32::from_le_bytes(raw.to_le_bytes())
}

/// Store extended owner scaling stats in `GLOBAL_AURA_SCRIPT_STATES` keyed by
/// `owner_guid` (evicted automatically by
/// `cleanup_all_aura_states_for_unit_like_cpp(owner_guid)`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn set_pet_owner_stats(owner_guid: ObjectGuid, stats: &PetOwnerStatsLikeCpp) {
    with_aura_script_state_mut_like_cpp(owner_guid, PET_OWNER_STATS_STATE_ID, owner_guid, |st| {
        st.flag_bits = PET_OWNER_STATS_SEEDED_FLAG;
        st.ring_i32 = vec![
            stats.stamina,
            stats.intellect,
            stats.strength,
            stats.armor,
            stats.res_fire,
            stats.res_frost,
            stats.res_arcane,
            stats.res_nature,
            stats.res_shadow,
            stats.fire_damage_done,
            stats.shadow_damage_done,
            stats.melee_attack_power,
            stats.ranged_attack_power,
            stats.base_attack_damage,
            f32_to_i32_bits(stats.mod_attack_speed_pct_base),
            f32_to_i32_bits(stats.mod_spell_crit_chance),
            f32_to_i32_bits(stats.mod_weapon_crit_pct),
            f32_to_i32_bits(stats.mod_crit_pct),
            f32_to_i32_bits(stats.rating_crit_spell),
            f32_to_i32_bits(stats.rating_crit_melee),
            f32_to_i32_bits(stats.mod_hit_chance),
            f32_to_i32_bits(stats.rating_hit_melee),
            f32_to_i32_bits(stats.mod_spell_hit_chance),
            f32_to_i32_bits(stats.rating_hit_spell),
            f32_to_i32_bits(stats.mod_expertise),
            f32_to_i32_bits(stats.rating_expertise),
            u32_to_i32_bits(stats.pet_base_health),
            u32_to_i32_bits(stats.pet_base_mana),
            f32_to_i32_bits(stats.pet_base_attack_power),
        ];
    });
}

/// Resolve owner scaling stats from `GLOBAL_AURA_SCRIPT_STATES`, falling back
/// to available [`UnitScriptSnapshotLikeCpp`] fields when unseeded.
pub(super) fn resolve_owner_stats(
    ctx: &AuraScriptCtxLikeCpp,
    owner_guid: ObjectGuid,
) -> PetOwnerStatsLikeCpp {
    let fallback_health = u32::try_from(ctx.owner.max_health).unwrap_or(u32::MAX);
    let fallback_mana = u32::try_from(ctx.owner.max_power.max(0)).unwrap_or(0);
    let fallback_pet_ap = f64::from(ctx.owner.attack_power) as f32;

    if let Some(st) =
        get_aura_script_state_like_cpp(owner_guid, PET_OWNER_STATS_STATE_ID, owner_guid)
        && (st.flag_bits & PET_OWNER_STATS_SEEDED_FLAG) != 0
        && st.ring_i32.len() == OWNER_STATS_RING_LEN
    {
        let r = &st.ring_i32;
        let base_health = i32_bits_to_u32(r[26]);
        let base_mana = i32_bits_to_u32(r[27]);
        let base_ap = i32_bits_to_f32(r[28]);
        return PetOwnerStatsLikeCpp {
            stamina: r[0],
            intellect: r[1],
            strength: r[2],
            armor: r[3],
            res_fire: r[4],
            res_frost: r[5],
            res_arcane: r[6],
            res_nature: r[7],
            res_shadow: r[8],
            fire_damage_done: r[9],
            shadow_damage_done: r[10],
            melee_attack_power: r[11],
            ranged_attack_power: r[12],
            base_attack_damage: r[13],
            mod_attack_speed_pct_base: i32_bits_to_f32(r[14]),
            mod_spell_crit_chance: i32_bits_to_f32(r[15]),
            mod_weapon_crit_pct: i32_bits_to_f32(r[16]),
            mod_crit_pct: i32_bits_to_f32(r[17]),
            rating_crit_spell: i32_bits_to_f32(r[18]),
            rating_crit_melee: i32_bits_to_f32(r[19]),
            mod_hit_chance: i32_bits_to_f32(r[20]),
            rating_hit_melee: i32_bits_to_f32(r[21]),
            mod_spell_hit_chance: i32_bits_to_f32(r[22]),
            rating_hit_spell: i32_bits_to_f32(r[23]),
            mod_expertise: i32_bits_to_f32(r[24]),
            rating_expertise: i32_bits_to_f32(r[25]),
            pet_base_health: if base_health > 0 {
                base_health
            } else {
                fallback_health
            },
            pet_base_mana: if base_mana > 0 {
                base_mana
            } else {
                fallback_mana
            },
            pet_base_attack_power: if base_ap.abs() > f32::EPSILON {
                base_ap
            } else {
                fallback_pet_ap
            },
        };
    }

    let (owner_ap, owner_sp) = ctx
        .target
        .as_ref()
        .map_or((0, 0), |owner| (owner.attack_power, owner.spell_power));
    PetOwnerStatsLikeCpp {
        fire_damage_done: owner_sp,
        shadow_damage_done: owner_sp,
        melee_attack_power: owner_ap,
        ranged_attack_power: owner_ap,
        pet_base_health: fallback_health,
        pet_base_mana: fallback_mana,
        pet_base_attack_power: fallback_pet_ap,
        ..PetOwnerStatsLikeCpp::default()
    }
}

/// Mirrors C++ `Load()` check across `spell_pet.cpp`:
/// `GetCaster() && GetCaster()->GetOwner() && GetCaster()->GetOwner()->GetTypeId() == TYPEID_PLAYER`.
pub(super) fn load_player_owner_guid(ctx: &AuraScriptCtxLikeCpp) -> Option<ObjectGuid> {
    if ctx.caster_guid.is_empty() && ctx.owner.guid.is_empty() {
        return None;
    }
    if let Some(target) = ctx.target.as_ref() {
        return (target.is_player && !target.guid.is_empty()).then_some(target.guid);
    }
    ctx.caster_guid.is_player().then_some(ctx.caster_guid)
}

/// Resolve any non-empty owner GUID for scripts without a `TYPEID_PLAYER`
/// `Load()` gate (`spell_hun_pet_scaling_01`).
pub(super) fn resolve_any_owner_guid(ctx: &AuraScriptCtxLikeCpp) -> Option<ObjectGuid> {
    if let Some(target) = ctx.target.as_ref() {
        return (!target.guid.is_empty()).then_some(target.guid);
    }
    (!ctx.caster_guid.is_empty() && ctx.caster_guid != ctx.owner.guid).then_some(ctx.caster_guid)
}

pub(super) fn owner_has_aura(ctx: &AuraScriptCtxLikeCpp, spell_id: u32) -> bool {
    ctx.target
        .as_ref()
        .is_some_and(|owner| owner.has_aura(spell_id))
}

pub(super) fn is_pet(unit: &UnitScriptSnapshotLikeCpp) -> bool {
    unit.guid.is_pet()
}

pub(super) fn is_guardian(unit: &UnitScriptSnapshotLikeCpp) -> bool {
    !unit.is_player && (unit.is_creature || unit.guid.is_creature_or_pet())
}

pub(super) fn pet_entry(unit: &UnitScriptSnapshotLikeCpp) -> u32 {
    if unit.entry != 0 {
        unit.entry
    } else {
        unit.guid.entry()
    }
}

pub(super) fn effective_aura_caster(ctx: &AuraScriptCtxLikeCpp) -> ObjectGuid {
    if ctx.caster_guid.is_empty() {
        ctx.owner.guid
    } else {
        ctx.caster_guid
    }
}

/// Integer-safe C++ `CalculatePct(int32 base, int32 pct)`.
pub(super) fn calculate_pct_i32(base: i32, pct: i32) -> i32 {
    let prod = i64::from(base).saturating_mul(i64::from(pct)) / 100;
    prod.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Floating-point C++ `CalculatePct(float base, int32 pct)`.
pub(super) fn calculate_pct_f32(base: f32, pct: i32) -> f32 {
    base * (f64::from(pct) as f32) / 100.0_f32
}

pub(super) fn owner_crit_spell(stats: &PetOwnerStatsLikeCpp) -> f32 {
    5.0_f32 + stats.mod_spell_crit_chance + stats.mod_crit_pct + stats.rating_crit_spell
}

pub(super) fn owner_crit_melee(stats: &PetOwnerStatsLikeCpp) -> f32 {
    5.0_f32 + stats.mod_weapon_crit_pct + stats.mod_crit_pct + stats.rating_crit_melee
}

pub(super) fn owner_hit_melee(stats: &PetOwnerStatsLikeCpp) -> f32 {
    stats.mod_hit_chance + stats.rating_hit_melee
}

pub(super) fn owner_hit_spell(stats: &PetOwnerStatsLikeCpp) -> f32 {
    stats.mod_spell_hit_chance + stats.rating_hit_spell
}

pub(super) fn owner_expertise(stats: &PetOwnerStatsLikeCpp) -> f32 {
    stats.mod_expertise + stats.rating_expertise
}

pub(super) fn owner_melee_haste(stats: &PetOwnerStatsLikeCpp) -> i32 {
    ((1.0_f32 - stats.mod_attack_speed_pct_base) * 100.0_f32) as i32
}
