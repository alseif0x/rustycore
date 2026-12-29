// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 Crowd Control & Taunt Diminishing Returns (`SpellInfo::_LoadSpellDiminishInfo`,
//! `Spell::DoSpellHitOnUnit`, `Unit::GetDiminishing`/`IncrDiminishing`/`ApplyDiminishingToDuration`/
//! `ApplyDiminishingAura`, and `UnitAura::_ApplyForTarget`/`_UnapplyForTarget`) for Wave P2.190.
//!
//! C++ anchors:
//! - `SpellInfo.cpp:2788-3277` (`_LoadSpellDiminishInfo`)
//! - `Spell.cpp:3158-3194` (`Spell::DoSpellHitOnUnit` DR evaluation & `SPELL_MISS_IMMUNE`)
//! - `Unit.cpp:8650-8776` (`GetDiminishing`, `IncrDiminishing`, `ApplyDiminishingToDuration`, `ApplyDiminishingAura`)
//! - `SpellAuras.cpp:2468-2485` (`UnitAura::_ApplyForTarget`/`_UnapplyForTarget`)

use wow_constants::CreatureFlagsExtra;
use wow_core::ObjectGuid;
use wow_data::spell::{aura_types, spell_effect_types};
use wow_data::{DifficultyStore, SpellClassOptionsStore, SpellInfo, SpellStore};
use wow_entities::{
    AuraSubsystem, DIMINISHING_AOE_KNOCKBACK, DIMINISHING_DISORIENT, DIMINISHING_INCAPACITATE,
    DIMINISHING_LIMITONLY, DIMINISHING_NONE, DIMINISHING_ROOT, DIMINISHING_SILENCE,
    DIMINISHING_STUN, DIMINISHING_TAUNT, DiminishingLevel,
};

use crate::SpellExecutionHostLikeCpp;

const SPELLFAMILY_GENERIC: u8 = 0;
const SPELLFAMILY_MAGE: u8 = 3;
const SPELLFAMILY_WARRIOR: u8 = 4;
const SPELLFAMILY_WARLOCK: u8 = 5;
const SPELLFAMILY_PRIEST: u8 = 6;
const SPELLFAMILY_DRUID: u8 = 7;
const SPELLFAMILY_ROGUE: u8 = 8;
const SPELLFAMILY_HUNTER: u8 = 9;
const SPELLFAMILY_PALADIN: u8 = 10;
const SPELLFAMILY_SHAMAN: u8 = 11;
const SPELLFAMILY_DEATHKNIGHT: u8 = 15;
const SPELLFAMILY_WARLOCK_PET: u8 = 17;
const SPELLFAMILY_MONK: u8 = 53;
const SPELLFAMILY_DEMON_HUNTER: u8 = 107;

/// C++ `DiminishingReturnsType` (`SharedDefines.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiminishingReturnsTypeLikeCpp {
    None,
    Player,
    All,
}

/// C++ `SpellDiminishInfo` (`SpellInfo.h`, `SpellInfo.cpp:2788-3256`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellDiminishInfoLikeCpp {
    pub group: usize,
    pub return_type: DiminishingReturnsTypeLikeCpp,
    pub max_level: DiminishingLevel,
    pub limit_duration_ms: i32,
}

impl Default for SpellDiminishInfoLikeCpp {
    fn default() -> Self {
        Self {
            group: DIMINISHING_NONE,
            return_type: DiminishingReturnsTypeLikeCpp::None,
            max_level: DiminishingLevel::Immune,
            limit_duration_ms: 8_000,
        }
    }
}

/// Result of C++ `Spell::DoSpellHitOnUnit` + `Unit::ApplyDiminishingToDuration`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiminishingResolutionLikeCpp {
    pub group: usize,
    pub duration_ms: i32,
    pub immune: bool,
}

/// C++ `SpellInfo::_LoadSpellDiminishInfo` (`SpellInfo.cpp:2788-3256`).
pub fn classify_spell_diminish_info_like_cpp(
    spell_info: &SpellInfo,
    difficulty_id: u8,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
) -> SpellDiminishInfoLikeCpp {
    if wow_data::represented_spell_is_positive_like_cpp(spell_info) {
        return SpellDiminishInfoLikeCpp::default();
    }

    let id = spell_info.spell_id;
    let has_taunt = spell_info
        .effects()
        .iter()
        .any(|e| e.effect_aura == aura_types::SPELL_AURA_MOD_TAUNT)
        || spell_info.aura_type == Some(aura_types::SPELL_AURA_MOD_TAUNT);

    let family = class_options.and_then(|store| {
        wow_data::spell::resolve_spell_family(store, id, difficulty_id, difficulties).ok()
    });
    let family_name = family.map_or(SPELLFAMILY_GENERIC, |(name, _)| {
        u8::try_from(name).unwrap_or(SPELLFAMILY_GENERIC)
    });
    let flags = family.map_or([0_u32; 4], |(_, f)| f);

    let group = if has_taunt {
        DIMINISHING_TAUNT
    } else {
        classify_diminish_group_like_cpp(id, family_name, flags)
    };

    let return_type = match group {
        DIMINISHING_TAUNT | DIMINISHING_STUN => DiminishingReturnsTypeLikeCpp::All,
        DIMINISHING_LIMITONLY | DIMINISHING_NONE => DiminishingReturnsTypeLikeCpp::None,
        _ => DiminishingReturnsTypeLikeCpp::Player,
    };

    let max_level = match group {
        DIMINISHING_TAUNT => DiminishingLevel::TauntImmune,
        DIMINISHING_AOE_KNOCKBACK => DiminishingLevel::Level2,
        _ => DiminishingLevel::Immune,
    };

    let limit_duration_ms = classify_limit_duration_ms_like_cpp(id, family_name, flags);

    SpellDiminishInfoLikeCpp {
        group,
        return_type,
        max_level,
        limit_duration_ms,
    }
}

fn classify_diminish_group_like_cpp(id: i32, family_name: u8, flags: [u32; 4]) -> usize {
    // Explicit boss/encounter exemptions (`SpellInfo.cpp:2819-2838`).
    if matches!(id, 48_400 | 66_689 | 64_155 | 51_750 | 48_179) {
        return DIMINISHING_NONE;
    }
    // Global explicit IDs (`SpellInfo.cpp:2798-2814`), plus WotLK Hunter Freezing Trap
    // effect ranks (`3355`, `14308`, `14309`, `60210`) so trap-originated incapacitates
    // still classify accurately when `SpellClassOptionsStore` is omitted on a map tick.
    match id {
        20_549 | 24_394 | 118_345 | 118_905 | 47_481 => return DIMINISHING_STUN,
        3_355 | 14_308 | 14_309 | 60_210 | 107_079 => return DIMINISHING_INCAPACITATE,
        155_145 => return DIMINISHING_SILENCE,
        108_199 | 191_244 => return DIMINISHING_AOE_KNOCKBACK,
        _ => {}
    }

    match family_name {
        SPELLFAMILY_MAGE => {
            if flags[0] & 0x40 != 0 || flags[2] & 0x200 != 0 {
                return DIMINISHING_ROOT;
            }
            if flags[0] & 0x0080_0000 != 0
                || flags[0] & 0x0100_0000 != 0
                || flags[2] & 0x40 != 0
                || flags[2] & 0x0080_0000 != 0
            {
                return DIMINISHING_INCAPACITATE;
            }
        }
        SPELLFAMILY_WARRIOR => {
            if flags[1] & 0x8000 != 0 || flags[2] & 0x1000 != 0 {
                return DIMINISHING_STUN;
            }
            if flags[0] & 0x0004_0000 != 0 {
                return DIMINISHING_DISORIENT;
            }
        }
        SPELLFAMILY_WARLOCK => {
            if flags[0] & 0x0008_0000 != 0 || flags[1] & 0x0800_0000 != 0 {
                return DIMINISHING_INCAPACITATE;
            }
            if flags[1] & 0x400 != 0 || flags[1] & 0x8 != 0 {
                return DIMINISHING_DISORIENT;
            }
            if flags[1] & 0x1000 != 0 || flags[0] & 0x1000 != 0 {
                return DIMINISHING_STUN;
            }
            if id == 170_995 {
                return DIMINISHING_LIMITONLY;
            }
        }
        SPELLFAMILY_WARLOCK_PET => {
            if flags[0] & 0x0800_0000 != 0 {
                return DIMINISHING_AOE_KNOCKBACK;
            }
            if flags[0] & 0x0200_0000 != 0 {
                return DIMINISHING_DISORIENT;
            }
            if flags[1] & 0x4 != 0 {
                return DIMINISHING_STUN;
            }
        }
        SPELLFAMILY_DRUID => {
            if flags[1] & 0x80 != 0 || flags[0] & 0x2000 != 0 || id == 163_505 {
                return DIMINISHING_STUN;
            }
            if flags[1] & 0x1 != 0 {
                return DIMINISHING_INCAPACITATE;
            }
            if flags[1] & 0x20 != 0 {
                return DIMINISHING_DISORIENT;
            }
            if id == 81_261 {
                return DIMINISHING_SILENCE;
            }
            if flags[1] & 0x0100_0000 != 0 || id == 118_283 {
                return DIMINISHING_AOE_KNOCKBACK;
            }
            if flags[0] & 0x200 != 0 || flags[2] & 0x4 != 0 {
                return DIMINISHING_ROOT;
            }
        }
        SPELLFAMILY_ROGUE => {
            if flags[0] & 0x0080_0000 != 0 || flags[0] & 0x400 != 0 || flags[0] & 0x0020_0000 != 0 {
                return DIMINISHING_STUN;
            }
            if flags[0] & 0x8 != 0 || flags[0] & 0x80 != 0 {
                return DIMINISHING_INCAPACITATE;
            }
            if flags[0] & 0x0100_0000 != 0 {
                return DIMINISHING_DISORIENT;
            }
            if flags[1] & 0x2000_0000 != 0 {
                return DIMINISHING_SILENCE;
            }
        }
        SPELLFAMILY_HUNTER => {
            if matches!(id, 53_148 | 200_108 | 212_638) {
                return DIMINISHING_ROOT;
            }
            if id == 117_526 {
                return DIMINISHING_STUN;
            }
            if flags[0] & 0x8 != 0 || flags[1] & 0x1000 != 0 {
                return DIMINISHING_INCAPACITATE;
            }
            if flags[2] & 0x40 != 0 || flags[2] & 0x8000 != 0 {
                return DIMINISHING_DISORIENT;
            }
            if id == 202_933 {
                return DIMINISHING_SILENCE;
            }
        }
        SPELLFAMILY_PALADIN => {
            if flags[0] & 0x4 != 0 {
                return DIMINISHING_INCAPACITATE;
            }
            if id == 105_421 {
                return DIMINISHING_DISORIENT;
            }
            if flags[0] & 0x4000 != 0 {
                return DIMINISHING_SILENCE;
            }
            if flags[0] & 0x800 != 0 {
                return DIMINISHING_STUN;
            }
        }
        SPELLFAMILY_SHAMAN => {
            if flags[1] & 0x8000 != 0 {
                return DIMINISHING_INCAPACITATE;
            }
            if flags[1] & 0x2000 != 0 {
                return DIMINISHING_AOE_KNOCKBACK;
            }
            if flags[2] & 0x4000 != 0 {
                return DIMINISHING_ROOT;
            }
            if flags[3] & 0x0200_0000 != 0 {
                return DIMINISHING_STUN;
            }
        }
        SPELLFAMILY_DEATHKNIGHT => {
            if id == 96_294 {
                return DIMINISHING_ROOT;
            }
            if id == 207_167 {
                return DIMINISHING_DISORIENT;
            }
            if flags[0] & 0x200 != 0 {
                return DIMINISHING_SILENCE;
            }
            if flags[2] & 0x0010_0000 != 0 || matches!(id, 91_800 | 91_797 | 207_171) {
                return DIMINISHING_STUN;
            }
        }
        SPELLFAMILY_PRIEST => {
            if id == 226_943 || id == 200_200 {
                return DIMINISHING_STUN;
            }
            if flags[0] & 0x0002_0000 != 0 || id == 200_196 {
                return DIMINISHING_INCAPACITATE;
            }
            if flags[0] & 0x0001_0000 != 0 {
                return DIMINISHING_DISORIENT;
            }
            if flags[1] & 0x0020_0000 != 0 {
                return DIMINISHING_SILENCE;
            }
            if id == 204_263 {
                return DIMINISHING_AOE_KNOCKBACK;
            }
        }
        SPELLFAMILY_MONK => {
            if id == 116_706 {
                return DIMINISHING_ROOT;
            }
            if (flags[1] & 0x0080_0000 != 0 && flags[2] & 0x8 == 0) || flags[1] & 0x200 != 0 {
                return DIMINISHING_STUN;
            }
            if id == 202_274 || flags[2] & 0x0080_0000 != 0 {
                return DIMINISHING_INCAPACITATE;
            }
            if id == 198_909 {
                return DIMINISHING_DISORIENT;
            }
        }
        SPELLFAMILY_DEMON_HUNTER => match id {
            179_057 | 211_881 | 200_166 | 205_630 => return DIMINISHING_STUN,
            217_832 | 221_527 => return DIMINISHING_INCAPACITATE,
            _ => {}
        },
        _ => {}
    }

    // Fallback for canonical WotLK spell IDs when `SpellClassOptionsStore` is absent in fixtures.
    if family_name == SPELLFAMILY_GENERIC && flags == [0; 4] {
        return match id {
            408 | 1_833 | 853 | 5_211 | 22_570 | 30_283 | 46_968 | 12_809 | 22_703 => {
                DIMINISHING_STUN
            }
            118 | 12_826 | 28_271 | 28_272 | 61_305 | 61_721 | 61_780 | 6_770 | 1_776 | 3_355
            | 19_386 | 20_066 | 51_514 | 31_661 | 6_789 | 710 | 605 => DIMINISHING_INCAPACITATE,
            5_782 | 6_215 | 5_484 | 8_122 | 5_246 | 2_094 | 6_358 | 33_786 => DIMINISHING_DISORIENT,
            122 | 33_395 | 339 | 53_308 => DIMINISHING_ROOT,
            15_487 | 47_476 | 31_935 | 1_330 => DIMINISHING_SILENCE,
            51_490 | 61_391 => DIMINISHING_AOE_KNOCKBACK,
            _ => DIMINISHING_NONE,
        };
    }

    DIMINISHING_NONE
}

fn classify_limit_duration_ms_like_cpp(id: i32, family_name: u8, flags: [u32; 4]) -> i32 {
    match family_name {
        SPELLFAMILY_MAGE if flags[0] & 0x0080_0000 != 0 => 3_000,
        SPELLFAMILY_WARLOCK if id == 170_995 => 4_000,
        SPELLFAMILY_HUNTER if id == 117_526 => 3_000,
        SPELLFAMILY_HUNTER if flags[1] & 0x1000 != 0 => 6_000,
        SPELLFAMILY_MONK if flags[2] & 0x0080_0000 != 0 => 4_000,
        SPELLFAMILY_DEMON_HUNTER if matches!(id, 217_832 | 221_527) => 4_000,
        _ if id == 31_661 => 3_000,
        _ if id == 19_386 => 6_000,
        _ => 8_000,
    }
}

/// Evaluate & advance C++ `Unit::GetDiminishing` / `IncrDiminishing` /
/// `ApplyDiminishingToDuration` (`Unit.cpp:8650-8753`, `Spell.cpp:3158-3194`).
#[allow(clippy::too_many_arguments)]
pub fn resolve_and_advance_diminishing_on_unit_like_cpp(
    target_auras: &mut AuraSubsystem,
    target_is_player: bool,
    target_creature_flags_extra: u32,
    caster_is_player: bool,
    spell_info: &SpellInfo,
    base_duration_ms: i32,
    now_ms: u64,
    difficulty_id: u8,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
) -> DiminishingResolutionLikeCpp {
    let info = classify_spell_diminish_info_like_cpp(
        spell_info,
        difficulty_id,
        difficulties,
        class_options,
    );
    if base_duration_ms == -1 || info.group == DIMINISHING_NONE {
        return DiminishingResolutionLikeCpp {
            group: info.group,
            duration_ms: base_duration_ms,
            immune: false,
        };
    }

    let target_affected = target_is_player
        || (target_creature_flags_extra & CreatureFlagsExtra::ALL_DIMINISH.bits() != 0);
    let previous = target_auras.get_diminishing(info.group, now_ms);
    if info.return_type == DiminishingReturnsTypeLikeCpp::All
        || (info.return_type == DiminishingReturnsTypeLikeCpp::Player && target_affected)
    {
        target_auras.incr_diminishing(info.group, info.max_level, now_ms);
    }

    let mut duration = base_duration_ms;
    if info.limit_duration_ms > 0
        && duration > info.limit_duration_ms
        && target_affected
        && caster_is_player
    {
        duration = info.limit_duration_ms;
    }

    let modifier = match info.group {
        DIMINISHING_TAUNT => {
            if !target_is_player
                && (target_creature_flags_extra
                    & CreatureFlagsExtra::OBEYS_TAUNT_DIMINISHING_RETURNS.bits()
                    != 0)
            {
                match previous {
                    DiminishingLevel::Level1 => 1.0_f32,
                    DiminishingLevel::Level2 => 0.65_f32,
                    DiminishingLevel::Level3 => 0.4225_f32,
                    DiminishingLevel::Immune => 0.274625_f32,
                    DiminishingLevel::TauntImmune => 0.0_f32,
                }
            } else {
                1.0_f32
            }
        }
        DIMINISHING_AOE_KNOCKBACK => {
            if info.return_type == DiminishingReturnsTypeLikeCpp::All
                || (info.return_type == DiminishingReturnsTypeLikeCpp::Player && target_affected)
            {
                match previous {
                    DiminishingLevel::Level1 => 1.0_f32,
                    _ => 0.0_f32,
                }
            } else {
                1.0_f32
            }
        }
        _ => {
            if info.return_type == DiminishingReturnsTypeLikeCpp::All
                || (info.return_type == DiminishingReturnsTypeLikeCpp::Player && target_affected)
            {
                match previous {
                    DiminishingLevel::Level1 => 1.0_f32,
                    DiminishingLevel::Level2 => 0.5_f32,
                    DiminishingLevel::Level3 => 0.25_f32,
                    DiminishingLevel::Immune | DiminishingLevel::TauntImmune => 0.0_f32,
                }
            } else {
                1.0_f32
            }
        }
    };

    duration = (duration as f32 * modifier) as i32;
    let pure_apply_aura = if spell_info.effects().is_empty() {
        spell_info.effect_type == spell_effect_types::SPELL_EFFECT_APPLY_AURA
    } else {
        spell_info
            .effects()
            .iter()
            .all(|eff| eff.effect == 0 || eff.effect == spell_effect_types::SPELL_EFFECT_APPLY_AURA)
    };
    let immune = duration == 0 && pure_apply_aura;

    DiminishingResolutionLikeCpp {
        group: info.group,
        duration_ms: duration,
        immune,
    }
}

/// Decrement DR stack and stamp `hit_time_ms` (`Unit::ApplyDiminishingAura(group, false)`)
/// when a player aura is removed (`SpellAuras.cpp:2482-2485`).
pub fn on_player_aura_removed_diminishing_like_cpp(
    auras: &mut AuraSubsystem,
    spell_id: i32,
    difficulty_id: u8,
    spell_store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
) {
    let Some(spell_info) = spell_store.and_then(|s| s.get(spell_id)) else {
        return;
    };
    let info = classify_spell_diminish_info_like_cpp(
        spell_info,
        difficulty_id,
        difficulties,
        class_options,
    );
    if info.group != DIMINISHING_NONE {
        let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
        auras.apply_diminishing_aura(info.group, false, now_ms);
    }
}

/// Reconcile creature CC flags/`UnitState` and DR stack release after expired
/// creature auras have been removed (`UnitAura::_UnapplyForTarget`).
pub fn on_creature_auras_expired_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    expired: &[(ObjectGuid, i32)],
) {
    if expired.is_empty() {
        return;
    }
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
    let (spell_store, difficulties, class_options) = {
        let hub = host.hub_ref();
        (
            hub.catalogs.spell_store().cloned(),
            hub.catalogs.difficulty_store().cloned(),
            hub.catalogs.spell_class_options_store().cloned(),
        )
    };
    let mut touched_creatures = Vec::new();
    for &(creature_guid, spell_id) in expired {
        if !touched_creatures.contains(&creature_guid) {
            touched_creatures.push(creature_guid);
        }
        if let Some(spell_info) = spell_store.as_deref().and_then(|s| s.get(spell_id)) {
            let info = classify_spell_diminish_info_like_cpp(
                spell_info,
                difficulty_id,
                difficulties.as_deref(),
                class_options.as_deref(),
            );
            if info.group != DIMINISHING_NONE {
                let _ = host.core_mut().mutate_canonical_creature_by_guid_like_cpp(
                    creature_guid,
                    |creature| {
                        creature
                            .unit_mut()
                            .subsystems_mut()
                            .auras
                            .apply_diminishing_aura(info.group, false, now_ms);
                    },
                );
            }
            let has_charm_effect = spell_info.effects().iter().any(|eff| {
                matches!(
                    eff.effect_aura,
                    wow_data::spell::aura_types::SPELL_AURA_MOD_POSSESS
                        | wow_data::spell::aura_types::SPELL_AURA_MOD_CHARM
                        | wow_data::spell::aura_types::SPELL_AURA_AOE_CHARM
                        | wow_data::spell::aura_types::SPELL_AURA_MOD_POSSESS_PET
                )
            });
            if has_charm_effect {
                let _ = wow_world_entities::remove_charm_or_possess_aura_from_core_like_cpp(
                    host.core(),
                    creature_guid,
                    None,
                );
            }
            let has_control_vehicle = spell_info.effects().iter().any(|eff| {
                eff.effect_aura == wow_data::spell::aura_types::SPELL_AURA_CONTROL_VEHICLE
            });
            if has_control_vehicle {
                let passengers: Vec<ObjectGuid> = host
                    .core()
                    .read_world_creature_like_cpp(creature_guid, |creature| {
                        creature
                            .unit()
                            .subsystems()
                            .vehicle
                            .kit
                            .as_ref()
                            .and_then(|k| k.vehicle.as_ref())
                            .map_or_else(Vec::new, |v| {
                                v.seats()
                                    .values()
                                    .filter_map(|s| {
                                        (!s.passenger.is_empty()).then_some(s.passenger.guid)
                                    })
                                    .collect()
                            })
                    })
                    .unwrap_or_default();
                for passenger in passengers {
                    let _ = wow_world_entities::exit_vehicle_from_core_like_cpp(
                        host.core(),
                        passenger,
                        false,
                        None,
                    );
                }
            }
        }
    }
    for creature_guid in touched_creatures {
        crate::sync_creature_cc_unit_flags_like_cpp(host, creature_guid);
    }
}

/// Evaluate & advance Diminishing Returns for a target (self player, remote player,
/// or canonical creature) in `Spell::DoSpellHitOnUnit` (`Spell.cpp:3158-3194`).
///
/// Returns `None` when diminished to `0` on a pure `APPLY_AURA` spell (emits
/// `SMSG_SPELL_MISS_LOG(SPELL_MISS_IMMUNE = 4)` to the session); otherwise
/// returns `Some((dr_group, effective_duration_ms))`.
pub fn resolve_diminishing_for_host_target_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    spell_info: &SpellInfo,
    difficulty_id: u8,
    base_duration_ms: i32,
) -> Option<(usize, i32)> {
    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
    let (difficulties, class_options) = {
        let hub = host.hub_ref();
        (
            hub.catalogs.difficulty_store().cloned(),
            hub.catalogs.spell_class_options_store().cloned(),
        )
    };
    let caster_is_player = caster_guid.is_player();
    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);

    let resolution = if target_guid == player_guid && target_guid.is_player() {
        host.core()
            .mutate_canonical_player_like_cpp(|player| {
                resolve_and_advance_diminishing_on_unit_like_cpp(
                    &mut player.unit_mut().subsystems_mut().auras,
                    true,
                    0,
                    caster_is_player,
                    spell_info,
                    base_duration_ms,
                    now_ms,
                    difficulty_id,
                    difficulties.as_deref(),
                    class_options.as_deref(),
                )
            })
            .unwrap_or(DiminishingResolutionLikeCpp {
                group: DIMINISHING_NONE,
                duration_ms: base_duration_ms,
                immune: false,
            })
    } else if target_guid.is_player() {
        let Some(manager) = host.core().canonical_map_manager.as_ref().cloned() else {
            return Some((DIMINISHING_NONE, base_duration_ms));
        };
        let (map_id, instance_id) = host.core().current_runtime_map_key_like_cpp();
        let res = manager
            .lock()
            .ok()
            .and_then(|mut mgr| {
                let map = mgr.find_map_mut(u32::from(map_id), instance_id)?.map_mut();
                let victim = map.get_typed_player_mut(target_guid)?;
                Some(resolve_and_advance_diminishing_on_unit_like_cpp(
                    &mut victim.unit_mut().subsystems_mut().auras,
                    true,
                    0,
                    caster_is_player,
                    spell_info,
                    base_duration_ms,
                    now_ms,
                    difficulty_id,
                    difficulties.as_deref(),
                    class_options.as_deref(),
                ))
            })
            .unwrap_or(DiminishingResolutionLikeCpp {
                group: DIMINISHING_NONE,
                duration_ms: base_duration_ms,
                immune: false,
            });
        res
    } else if target_guid.is_creature_or_vehicle() {
        host.core_mut()
            .mutate_canonical_creature_by_guid_like_cpp(target_guid, |creature| {
                let flags_extra = creature.lifecycle_metadata().flags_extra;
                resolve_and_advance_diminishing_on_unit_like_cpp(
                    &mut creature.unit_mut().subsystems_mut().auras,
                    false,
                    flags_extra,
                    caster_is_player,
                    spell_info,
                    base_duration_ms,
                    now_ms,
                    difficulty_id,
                    difficulties.as_deref(),
                    class_options.as_deref(),
                )
            })
            .unwrap_or(DiminishingResolutionLikeCpp {
                group: DIMINISHING_NONE,
                duration_ms: base_duration_ms,
                immune: false,
            })
    } else {
        return Some((DIMINISHING_NONE, base_duration_ms));
    };

    if resolution.immune {
        host.send_packet(&wow_packet::packets::combat::SpellMissLog {
            spell_id: spell_info.spell_id,
            caster: caster_guid,
            entries: vec![wow_packet::packets::combat::SpellMissLogEntry {
                victim: target_guid,
                miss_reason: 4, // SPELL_MISS_IMMUNE
            }],
        });
        return None;
    }

    Some((resolution.group, resolution.duration_ms))
}

/// Record `Unit::ApplyDiminishingAura(group, true)` after an aura enters a target.
pub fn record_diminishing_aura_applied_for_host_target_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    target_guid: ObjectGuid,
    group: usize,
) {
    if group == DIMINISHING_NONE {
        return;
    }
    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);
    if target_guid == player_guid && target_guid.is_player() {
        let _ = host.core().mutate_canonical_player_like_cpp(|player| {
            player
                .unit_mut()
                .subsystems_mut()
                .auras
                .apply_diminishing_aura(group, true, now_ms);
        });
    } else if target_guid.is_player() {
        let Some(manager) = host.core().canonical_map_manager.as_ref().cloned() else {
            return;
        };
        let (map_id, instance_id) = host.core().current_runtime_map_key_like_cpp();
        if let Ok(mut mgr) = manager.lock()
            && let Some(map_entry) = mgr.find_map_mut(u32::from(map_id), instance_id)
            && let Some(victim) = map_entry.map_mut().get_typed_player_mut(target_guid)
        {
            victim
                .unit_mut()
                .subsystems_mut()
                .auras
                .apply_diminishing_aura(group, true, now_ms);
        }
    } else if target_guid.is_creature_or_vehicle() {
        let _ =
            host.core_mut()
                .mutate_canonical_creature_by_guid_like_cpp(target_guid, |creature| {
                    creature
                        .unit_mut()
                        .subsystems_mut()
                        .auras
                        .apply_diminishing_aura(group, true, now_ms);
                });
    }
}
