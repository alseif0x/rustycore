// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Creature AI spell metadata, target/condition resolution and cooldown
//! profiles.
//!
//! Session-independent: moved out of `wow-world` under #1263 F5.

use wow_core::ObjectGuid;
use wow_data::spell_duration_ms_like_cpp;
use wow_world_core::session::CreatureAggroConfigLikeCpp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CreatureAiSpellTargetLikeCpp {
    SelfTarget,
    Victim,
    Enemy,
    Buff,
    Debuff,
}

impl CreatureAiSpellTargetLikeCpp {
    pub fn requires_random_threat_selection_like_cpp(self) -> bool {
        matches!(self, Self::Enemy | Self::Debuff)
    }

    pub fn resolve_for_single_player_threat_list_like_cpp(
        self,
        caster_guid: ObjectGuid,
        victim_guid: ObjectGuid,
    ) -> ObjectGuid {
        match self {
            Self::SelfTarget | Self::Buff => caster_guid,
            Self::Victim | Self::Enemy | Self::Debuff => victim_guid,
        }
    }
}

pub fn creature_ai_spell_target_like_cpp(
    spell_id: u32,
    spell: &wow_data::SpellInfo,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> CreatureAiSpellTargetLikeCpp {
    const TARGET_UNIT_TARGET_ENEMY_LIKE_CPP: u32 = 6;
    const TARGET_UNIT_DEST_AREA_ENEMY_LIKE_CPP: u32 = 16;
    const TARGET_DEST_TARGET_ENEMY_LIKE_CPP: u32 = 53;

    // C++ does not inspect implicit targets when hostile max range is zero.
    let has_max_range = config
        .spell_misc_store
        .as_ref()
        .and_then(|store| {
            store.entry_for_spell_difficulty_with_fallback_like_cpp(
                spell_id,
                difficulty_id,
                config.difficulty_store.as_deref(),
            )
        })
        .and_then(|misc| {
            config
                .spell_range_store
                .as_ref()
                .and_then(|store| store.get(u32::from(misc.range_index)))
        })
        .is_some_and(|range| range.range_max[0] != 0.0);
    if !has_max_range {
        return CreatureAiSpellTargetLikeCpp::SelfTarget;
    }

    let positive = wow_data::represented_spell_is_positive_like_cpp(spell);
    spell.effects().iter().fold(
        CreatureAiSpellTargetLikeCpp::SelfTarget,
        |selected, effect| {
            // C++ `FillAISpellInfo` intentionally considers TargetA only.
            let target_a = effect.implicit_target_1;
            let mut candidate = match target_a {
                TARGET_UNIT_TARGET_ENEMY_LIKE_CPP | TARGET_DEST_TARGET_ENEMY_LIKE_CPP => {
                    CreatureAiSpellTargetLikeCpp::Victim
                }
                TARGET_UNIT_DEST_AREA_ENEMY_LIKE_CPP => CreatureAiSpellTargetLikeCpp::Enemy,
                _ => CreatureAiSpellTargetLikeCpp::SelfTarget,
            };
            if effect.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA {
                if target_a == TARGET_UNIT_TARGET_ENEMY_LIKE_CPP {
                    candidate = CreatureAiSpellTargetLikeCpp::Debuff;
                } else if positive {
                    candidate = CreatureAiSpellTargetLikeCpp::Buff;
                }
            }
            selected.max(candidate)
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureAiSpellConditionLikeCpp {
    Aggro,
    Combat,
    Die,
}

pub fn creature_ai_spell_condition_like_cpp(
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> CreatureAiSpellConditionLikeCpp {
    const SPELL_ATTR0_ALLOW_CAST_WHILE_DEAD_LIKE_CPP: u32 = 0x0080_0000;
    if i32::try_from(spell_id).ok().is_some_and(|spell_id| {
        config.spell_store.as_ref().is_some_and(|store| {
            store.has_attribute_for_difficulty_like_cpp(
                spell_id,
                difficulty_id,
                config.difficulty_store.as_deref(),
                0,
                SPELL_ATTR0_ALLOW_CAST_WHILE_DEAD_LIKE_CPP,
            )
        })
    }) {
        return CreatureAiSpellConditionLikeCpp::Die;
    }
    let Some(misc) = config.spell_misc_store.as_ref().and_then(|store| {
        store.entry_for_spell_difficulty_with_fallback_like_cpp(
            spell_id,
            difficulty_id,
            config.difficulty_store.as_deref(),
        )
    }) else {
        return CreatureAiSpellConditionLikeCpp::Combat;
    };
    if misc.is_passive_like_cpp()
        || spell_duration_ms_like_cpp(
            u32::from(misc.duration_index),
            config.spell_duration_store.as_deref(),
        ) == -1
    {
        CreatureAiSpellConditionLikeCpp::Aggro
    } else {
        CreatureAiSpellConditionLikeCpp::Combat
    }
}

pub use wow_world_core::session::creature_ai_spell_difficulty_chain_like_cpp;

pub fn creature_ai_spell_has_unrepresented_target_restrictions_like_cpp(
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> bool {
    // C++ resolves one effective `SpellTargetRestrictions` row through the
    // active difficulty fallback chain before `CheckTargetCreatureType`.
    // Creature/player type checks are not represented by M2.6, so missing
    // authority or any effective nonzero mask must keep publication closed.
    let Some(store) = config.spell_target_restrictions_store.as_ref() else {
        return true;
    };
    const REPRESENTED_HOSTILE_UNIT_TARGETS_LIKE_CPP: u32 = 0x0000_0002 | 0x0000_0080;

    store
        .resolved_for_difficulty_chain_like_cpp(
            spell_id,
            creature_ai_spell_difficulty_chain_like_cpp(difficulty_id, config)
                .into_iter()
                .map(u32::from),
        )
        .is_some_and(|restriction| {
            restriction.target_creature_type_mask_like_cpp() != 0
                // C++ seeds ExplicitTargetMask from this signed DB2 field,
                // then synthesizes any required source/destination payload.
                // This slice serializes only one hostile living Unit target;
                // fail closed for every other validation or wire requirement.
                || (restriction.targets as u32 & !REPRESENTED_HOSTILE_UNIT_TARGETS_LIKE_CPP != 0)
        })
}

/// Companion to [`creature_ai_spell_has_unrepresented_target_restrictions_like_cpp`]
/// for the live creature-spell runtime that evaluates
/// `SpellInfo::CheckTargetCreatureType` and `SpellInfo::CheckExplicitTarget`
/// (`Targets` flags) against canonical living hostile player targets.
pub fn creature_ai_spell_has_unrepresented_target_restrictions_for_live_eval_like_cpp(
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> bool {
    let Some(store) = config.spell_target_restrictions_store.as_ref() else {
        return true;
    };

    store
        .resolved_for_difficulty_chain_like_cpp(
            spell_id,
            creature_ai_spell_difficulty_chain_like_cpp(difficulty_id, config)
                .into_iter()
                .map(u32::from),
        )
        .is_some_and(|restriction| {
            let creature_type_unrepresented =
                restriction.target_creature_type_mask_like_cpp() != 0
                    && config.chr_races_store.is_none();
            let targets_unrepresented = (restriction.targets as u32
                & !wow_world_core::session::CREATURE_SPELL_LIVE_EVALUABLE_TARGET_FLAGS_LIKE_CPP)
                != 0;
            creature_type_unrepresented || targets_unrepresented
        })
}

pub fn creature_ai_spell_cooldowns_entry_like_cpp(
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> Option<&wow_data::SpellCooldownsEntry> {
    let store = config.spell_cooldowns_store.as_ref()?;
    creature_ai_spell_difficulty_chain_like_cpp(difficulty_id, config)
        .into_iter()
        .find_map(|difficulty_id| {
            store
                .entries_like_cpp()
                .filter(|entry| entry.spell_id == spell_id && entry.difficulty_id == difficulty_id)
                .max_by_key(|entry| entry.id)
        })
}

#[derive(Debug, Clone, Copy)]
pub struct CreatureSpellCooldownProfileLikeCpp {
    pub spell_id: u32,
    pub category_id: u32,
    pub recovery_time_ms: u64,
    pub category_recovery_time_ms: u64,
    pub charge_category_id: u32,
    pub max_charges: i32,
    pub charge_recovery_time_ms: u32,
    pub passive: bool,
    pub cooldown_starts_on_event: bool,
}

pub fn creature_ai_spell_cooldown_profile_like_cpp(
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> Option<CreatureSpellCooldownProfileLikeCpp> {
    let signed_spell_id = i32::try_from(spell_id).ok()?;
    let spell_store = config.spell_store.as_deref()?;
    let metadata = spell_store.hit_metadata_for_difficulty_like_cpp(
        signed_spell_id,
        difficulty_id,
        config.difficulty_store.as_deref(),
    )?;
    let cooldowns = creature_ai_spell_cooldowns_entry_like_cpp(spell_id, difficulty_id, config);
    let (max_charges, charge_recovery_time_ms) = if metadata.charge_category_id != 0 {
        config
            .spell_category_store
            .as_deref()
            .and_then(|store| store.get(metadata.charge_category_id))
            .map_or((0, 0), |category| {
                (
                    i32::from(category.max_charges),
                    u32::try_from(category.charge_recovery_time).unwrap_or(0),
                )
            })
    } else {
        (0, 0)
    };
    let cooldown_starts_on_event = spell_store.has_attribute_for_difficulty_like_cpp(
        signed_spell_id,
        difficulty_id,
        config.difficulty_store.as_deref(),
        0,
        0x0200_0000,
    ) || (metadata.category_id != 0
        && config
            .spell_category_store
            .as_deref()
            .and_then(|store| store.get(metadata.category_id))
            .is_some_and(|category| category.flags & 0x04 != 0));
    Some(CreatureSpellCooldownProfileLikeCpp {
        spell_id,
        category_id: metadata.category_id,
        recovery_time_ms: cooldowns
            .and_then(|entry| u64::try_from(entry.recovery_time).ok())
            .unwrap_or(0),
        category_recovery_time_ms: cooldowns
            .and_then(|entry| u64::try_from(entry.category_recovery_time).ok())
            .unwrap_or(0),
        charge_category_id: metadata.charge_category_id,
        max_charges,
        charge_recovery_time_ms,
        passive: spell_store.is_passive_like_cpp(signed_spell_id),
        cooldown_starts_on_event,
    })
}

pub fn creature_ai_spell_has_represented_cooldown_semantics_like_cpp(
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> bool {
    const SPELL_ATTR0_COOLDOWN_ON_EVENT_LIKE_CPP: u32 = 0x0200_0000;
    const SPELL_CATEGORY_FLAG_COOLDOWN_STARTS_ON_EVENT_LIKE_CPP: i32 = 0x04;

    let Ok(signed_spell_id) = i32::try_from(spell_id) else {
        return false;
    };
    let Some(spell_store) = config.spell_store.as_deref() else {
        return false;
    };
    let Some(metadata) = spell_store.hit_metadata_for_difficulty_like_cpp(
        signed_spell_id,
        difficulty_id,
        config.difficulty_store.as_deref(),
    ) else {
        return false;
    };
    if spell_store.is_passive_like_cpp(signed_spell_id) {
        return true;
    }
    // C++ `SpellHistory::HandleCooldowns` / `HasCharge` (`SpellHistory.cpp:257, 288, 806-904`):
    // require the `SpellCategory` entry for `charge_category_id` and reject
    // event-gated charge categories until event-start cooldowns are represented.
    if metadata.charge_category_id != 0 {
        let Some(charge_category) = config
            .spell_category_store
            .as_deref()
            .and_then(|store| store.get(metadata.charge_category_id))
        else {
            return false;
        };
        if charge_category.flags & SPELL_CATEGORY_FLAG_COOLDOWN_STARTS_ON_EVENT_LIKE_CPP != 0 {
            return false;
        }
    }
    if spell_store.has_attribute_for_difficulty_like_cpp(
        signed_spell_id,
        difficulty_id,
        config.difficulty_store.as_deref(),
        0,
        SPELL_ATTR0_COOLDOWN_ON_EVENT_LIKE_CPP,
    ) {
        return false;
    }
    if metadata.category_id == 0 {
        return true;
    }
    config
        .spell_category_store
        .as_deref()
        .and_then(|store| store.get(metadata.category_id))
        .is_some_and(|category| {
            category.flags & SPELL_CATEGORY_FLAG_COOLDOWN_STARTS_ON_EVENT_LIKE_CPP == 0
        })
}

pub fn creature_ai_spell_is_combat_forbidden_like_cpp(
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> bool {
    i32::try_from(spell_id).ok().is_none_or(|spell_id| {
        config.spell_store.as_ref().is_none_or(|store| {
            store.has_attribute_for_difficulty_like_cpp(
                spell_id,
                difficulty_id,
                config.difficulty_store.as_deref(),
                0,
                wow_data::spell::attributes::SPELL_ATTR0_NOT_IN_COMBAT_ONLY_PEACEFUL,
            )
        })
    })
}

pub fn creature_ai_effective_spell_info_like_cpp(
    spell: &wow_data::SpellInfo,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> wow_data::SpellInfo {
    let mut effective = spell.clone();
    if let Some(store) = config.spell_store.as_ref() {
        let diff_store = config.difficulty_store.as_deref();
        if let Some(effects) =
            store.effects_for_difficulty_like_cpp(spell.spell_id, difficulty_id, diff_store)
        {
            effective.effects = effects.to_vec();
        }
        if difficulty_id != 0 {
            if let Some(cast_time_ms) = store.cast_time_ms_for_difficulty_like_cpp(
                spell.spell_id,
                difficulty_id,
                diff_store,
            ) {
                effective.cast_time_ms = cast_time_ms;
            }
            if let Some(power_costs) = store.power_costs_for_difficulty_like_cpp(
                spell.spell_id,
                difficulty_id,
                diff_store,
            ) {
                effective.power_costs = power_costs;
            }
        }
    }
    effective
}

/// Returns `true` when active-difficulty (`difficulty_id != 0`) creature cast
/// metadata (`effects`, `cast_time_ms`, and `power_costs`) resolves cleanly along
/// the `Difficulty.db2` fallback chain.
pub fn creature_ai_difficulty_metadata_is_represented_like_cpp(
    spell_id: i32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> bool {
    if difficulty_id == 0 {
        return true;
    }
    let Some(store) = config.spell_store.as_ref() else {
        return false;
    };
    let diff_store = config.difficulty_store.as_deref();
    store
        .effects_for_difficulty_like_cpp(spell_id, difficulty_id, diff_store)
        .is_some()
        && store
            .cast_time_ms_for_difficulty_like_cpp(spell_id, difficulty_id, diff_store)
            .is_some()
        && store
            .power_costs_for_difficulty_like_cpp(spell_id, difficulty_id, diff_store)
            .is_some()
}

/// Returns `true` when any nonzero spell in `spells` lacks complete
/// active-difficulty (`difficulty_id != 0`) cast metadata (`effects`,
/// `cast_time_ms`, and `power_costs`).
pub fn creature_ai_spells_difficulty_metadata_unrepresented_like_cpp(
    spells: &[u32],
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> bool {
    difficulty_id != 0
        && spells.iter().copied().filter(|&s| s != 0).any(|s| {
            i32::try_from(s).ok().is_none_or(|id| {
                !creature_ai_difficulty_metadata_is_represented_like_cpp(id, difficulty_id, config)
            })
        })
}

pub fn creature_ai_has_temporally_unrepresented_noninstant_spell_like_cpp(
    spells: &[u32],
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> bool {
    // Non-instant (`cast_time_ms > 0`) single-unit spells are now scheduled and
    // tracked via `PendingCreatureNonInstantCastLikeCpp` + `UnitState::CASTING`
    // (`SMSG_SPELL_START` -> completion `SMSG_SPELL_GO` or cancel
    // `SMSG_SPELL_FAILURE` + `SMSG_SPELL_FAILED_OTHER`). Keep a creature
    // fail-closed only when a template slot has a non-instant Aggro/Combat
    // spell whose cast lifecycle is STILL unrepresented (channeled, projectile,
    // unsupported effect/target topology, unrepresented target/cooldown/visual
    // metadata), so another slot cannot fire while C++ would hold
    // `UNIT_STATE_CASTING`.
    const SPELL_ATTR1_CHANNELLED_MASK_LIKE_CPP: u32 = 0x0000_0004 | 0x0000_0040;

    spells
        .iter()
        .copied()
        .filter(|spell_id| *spell_id != 0)
        .any(|spell_id| {
            let Some(spell_store) = config.spell_store.as_ref() else {
                return false;
            };
            let Ok(spell_id_i32) = i32::try_from(spell_id) else {
                return false;
            };
            let Some(spell) = spell_store.get(spell_id_i32) else {
                return false;
            };
            let spell = creature_ai_effective_spell_info_like_cpp(spell, difficulty_id, config);
            if spell.cast_time_ms == 0
                || !matches!(
                    creature_ai_spell_condition_like_cpp(spell_id, difficulty_id, config),
                    CreatureAiSpellConditionLikeCpp::Aggro
                        | CreatureAiSpellConditionLikeCpp::Combat
                )
            {
                return false;
            }
            let is_channeled = spell_store.has_attribute_for_difficulty_like_cpp(
                spell_id_i32,
                difficulty_id,
                config.difficulty_store.as_deref(),
                1,
                SPELL_ATTR1_CHANNELLED_MASK_LIKE_CPP,
            );
            if is_channeled {
                return true;
            }
            let requires_projectile =
                crate::creature_spell_planning::creature_ai_spell_requires_projectile_payload_like_cpp(
                    spell_id,
                    difficulty_id,
                    config,
                );
            crate::creature_spell_planning::creature_ai_spell_single_unit_topology_like_cpp(
                &spell,
                ObjectGuid::EMPTY,
                ObjectGuid::EMPTY,
                requires_projectile,
            )
            .is_err()
                || creature_ai_spell_has_unrepresented_target_restrictions_for_live_eval_like_cpp(
                    spell_id,
                    difficulty_id,
                    config,
                )
                || !creature_ai_spell_has_represented_cooldown_semantics_like_cpp(
                    spell_id,
                    difficulty_id,
                    config,
                )
                || creature_ai_spell_x_spell_visual_id_like_cpp(spell_id, difficulty_id, config)
                    .is_err()
        })
}

pub fn creature_ai_spell_initial_cooldown_like_cpp(
    spell_id: u32,
    _spell: &wow_data::SpellInfo,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> u64 {
    // C++ `AISpellInfoType` starts at AI_DEFAULT_COOLDOWN=5000 and
    // `FillAISpellInfo` raises it with raw `RecoveryTime`, deliberately not
    // `GetRecoveryTime()`/CategoryRecoveryTime.
    let recovery_time_ms =
        creature_ai_spell_cooldowns_entry_like_cpp(spell_id, difficulty_id, config)
            .and_then(|entry| u64::try_from(entry.recovery_time).ok())
            .unwrap_or(0);
    recovery_time_ms.max(5_000)
}

pub fn creature_ai_spell_repeat_cooldown_like_cpp(
    spell_id: u32,
    spell: &wow_data::SpellInfo,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> u64 {
    // C++ `CombatAI::UpdateAI` re-schedules in [cooldown, cooldown*2].
    creature_ai_spell_initial_cooldown_like_cpp(spell_id, spell, difficulty_id, config)
}

pub fn creature_ai_spell_x_spell_visual_id_like_cpp(
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> Result<u32, ()> {
    // C++ falls back only when the current difficulty has no visual rows at
    // all. It then orders the selected vector by caster-player condition and
    // evaluates both caster conditions. Viewer conditions likewise make the
    // emitted visual row viewer-specific. This slice can prove only a single
    // unconditional row; a conditional or ambiguous selected vector must not
    // silently fall through to another difficulty or pick a HashMap order.
    let Some(store) = config.spell_x_spell_visual_store.as_ref() else {
        return Err(());
    };
    for difficulty_id in creature_ai_spell_difficulty_chain_like_cpp(difficulty_id, config) {
        let rows = store
            .entries_like_cpp()
            .filter(|entry| entry.spell_id == spell_id && entry.difficulty_id == difficulty_id)
            .collect::<Vec<_>>();
        if rows.is_empty() {
            continue;
        }
        if rows.len() != 1
            || rows[0].viewer_player_condition_id != 0
            || rows[0].viewer_unit_condition_id != 0
            || rows[0].caster_player_condition_id != 0
            || rows[0].caster_unit_condition_id != 0
        {
            return Err(());
        }
        return Ok(rows[0].id);
    }
    Ok(0)
}

pub fn creature_ai_spell_go_cast_flags_like_cpp(
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> u32 {
    const CAST_FLAG_UNKNOWN_9_LIKE_CPP: u32 = 0x0000_0100;
    const CAST_FLAG_NO_GCD_LIKE_CPP: u32 = 0x0004_0000;
    let start_recovery_time =
        creature_ai_spell_cooldowns_entry_like_cpp(spell_id, difficulty_id, config)
            .map_or(0, |entry| entry.start_recovery_time);
    CAST_FLAG_UNKNOWN_9_LIKE_CPP
        | (start_recovery_time == 0)
            .then_some(CAST_FLAG_NO_GCD_LIKE_CPP)
            .unwrap_or(0)
}
