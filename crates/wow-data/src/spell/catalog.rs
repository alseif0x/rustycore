// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Effective spell metadata: effects, entries and restrictions.

use super::*;

/// Metadata for a spell from Spell.db2 and related tables.
#[derive(Debug, Clone)]
pub struct SpellInfo {
    /// Spell ID
    pub spell_id: i32,
    /// Cast time in milliseconds (0 = instant)
    pub cast_time_ms: u32,
    /// Global cooldown in milliseconds
    pub cooldown_ms: u32,
    /// Per-spell cooldown in milliseconds (0 = no per-spell cooldown)
    pub recovery_time_ms: u32,
    /// First effect type (primary effect) — e.g., 2 (damage), 6 (aura), 10 (heal)
    pub effect_type: u32,
    /// Base damage/healing before bonuses
    pub effect_base_points: i32,
    /// Spell power / attack power coefficient (0.0 = no scaling)
    pub effect_bonus_coefficient: f32,
    /// Aura type if effect_type == SPELL_EFFECT_APPLY_AURA
    pub aura_type: Option<i32>,
    /// Display flags (channelled, etc.)
    pub display_flags: u32,
    /// C++ `SpellInfo::RequiresSpellFocus`, hydrated from
    /// `SpellCastingRequirementsEntry::RequiresSpellFocus`.
    pub requires_spell_focus: u32,
    /// C++ `SpellInfo::PowerCosts`, hydrated from `SpellPower.db2`.
    pub power_costs: Vec<SpellPowerCostInfoLikeCpp>,
    /// Spell effects keyed by C++ `SpellEffectInfo::EffectIndex`.
    pub effects: Vec<SpellEffectInfo>,
}

/// Represented subset of C++ `SpellPowerEntry` stored on `SpellInfo::PowerCosts`.
#[derive(Debug, Clone, PartialEq)]
pub struct SpellPowerCostInfoLikeCpp {
    pub order_index: u8,
    pub power_type: i8,
    pub mana_cost: i32,
    pub mana_cost_per_level: i32,
    pub mana_per_second: i32,
    pub power_cost_pct: f32,
    pub power_cost_max_pct: f32,
    pub power_pct_per_second: f32,
    pub required_aura_spell_id: i32,
    pub optional_cost: u32,
}

/// Raw `SpellEffect.db2` fields used by C++ polarity and scaling calculations.
/// This type's default represents known zero values; `SpellEffectInfo` defaults
/// its optional metadata to `None` when the raw values are unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SpellEffectPolarityMetadata {
    pub attributes: u32,
    pub real_points_per_level: f32,
    pub scaling_coefficient: f32,
    pub scaling_variance: f32,
}

/// Represented `SpellEffectInfo` fields used by current validation and effect logic.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpellEffectInfo {
    pub effect_index: u32,
    pub effect: u32,
    pub effect_aura: i32,
    pub effect_base_points: i32,
    /// C++ `SpellEffectInfo::Mechanic` (`SpellEffectEntry::EffectMechanic`),
    /// read by `SpellInfo::GetAllEffectsMechanicMask` and
    /// `Unit::SpellDamageBonusTaken` (`Unit.cpp:6783-6791`).
    pub effect_mechanic: i32,
    /// C++ `SpellEffectInfo::Amplitude` (`SpellEffectEntry::EffectAmplitude`,
    /// `DB2Structure.h:3510`): the periodic period and, for
    /// `SPELL_AURA_MANA_SHIELD`, the mana the shield drains per point of damage
    /// through `SpellEffectInfo::CalcValueMultiplier` (`SpellInfo.cpp:624-631`).
    pub effect_amplitude: f32,
    pub effect_die_sides: i32,
    /// C++ `SpellEffectInfo::BonusCoefficientFromAP`
    /// (`DB2Structure.h:3525`, `SpellInfo.cpp:436`): the coefficient
    /// `Unit::SpellDamageBonusDone`/`SpellHealingBonusDone` scale by the
    /// attacker's total attack power.
    pub effect_bonus_coefficient_from_ap: f32,
    pub effect_spell_class_mask: [u32; 4],
    pub effect_misc_value_1: i32,
    pub effect_misc_value_2: i32,
    pub effect_trigger_spell: i32,
    /// C++ `SpellEffectEntry::EffectRadiusIndex[0]` / TargetA radius index.
    pub effect_radius_index_1: u32,
    pub position_facing: f32,
    pub chain_targets: i32,
    pub implicit_target_1: u32,
    pub implicit_target_2: u32,
    /// Exact DB2 inputs used by C++ effect polarity and scaling checks.
    /// `None` means a legacy or synthetic effect has no known raw metadata.
    pub polarity_metadata: Option<SpellEffectPolarityMetadata>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellPetAuraSourceEffectLikeCpp {
    pub effect: u32,
    pub apply_aura_name: i32,
    pub target_a: u32,
    pub calc_value: i32,
}

impl SpellPetAuraSourceEffectLikeCpp {
    pub const fn is_valid_pet_aura_source_like_cpp(self) -> bool {
        self.effect == spell_effect_types::SPELL_EFFECT_DUMMY
            || (self.effect == spell_effect_types::SPELL_EFFECT_APPLY_AURA
                && self.apply_aura_name == SPELL_AURA_DUMMY_LIKE_CPP)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpellThreatEntryLikeCpp {
    pub flat_mod: i32,
    pub pct_mod: f32,
    pub ap_pct_mod: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellLinkedSpellInfoLikeCpp {
    /// Precomputed C++ `SpellEffectInfo::CalcValue()` values paired with
    /// `EffectIndex`. Rust does not have full CalcValue yet, so callers must
    /// pass authoritative values when this warning needs exact parity.
    pub effect_calc_values_by_index: Vec<(u32, i32)>,
}

impl SpellLinkedSpellInfoLikeCpp {
    pub fn from_represented_spell_info_base_points(spell_info: &SpellInfo) -> Self {
        Self {
            effect_calc_values_by_index: spell_info
                .effects()
                .iter()
                .map(|effect| (effect.effect_index, effect.effect_base_points))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpellProcEntryLikeCpp {
    pub school_mask: u8,
    pub spell_family_name: u32,
    pub spell_family_mask: [u32; 4],
    pub proc_flags: [u32; 2],
    pub spell_type_mask: u32,
    pub spell_phase_mask: u32,
    pub hit_mask: u32,
    pub attributes_mask: u32,
    pub disable_effects_mask: u32,
    pub procs_per_minute: f32,
    pub chance: f32,
    pub cooldown_ms: u32,
    pub charges: u32,
}

impl SpellProcEntryLikeCpp {
    pub(super) fn from_row_like_cpp(row: &SpellProcRowLikeCpp) -> Self {
        Self {
            school_mask: row.school_mask,
            spell_family_name: u32::from(row.spell_family_name),
            spell_family_mask: row.spell_family_mask,
            proc_flags: row.proc_flags,
            spell_type_mask: row.spell_type_mask,
            spell_phase_mask: row.spell_phase_mask,
            hit_mask: row.hit_mask,
            attributes_mask: row.attributes_mask,
            disable_effects_mask: row.disable_effects_mask,
            procs_per_minute: row.procs_per_minute,
            chance: row.chance,
            cooldown_ms: row.cooldown_ms,
            charges: u32::from(row.charges),
        }
    }

    pub fn proc_flags_any_like_cpp(&self) -> bool {
        self.proc_flags[0] != 0 || self.proc_flags[1] != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellProcEventSpellInfoLikeCpp {
    pub spell_family_name: u32,
    pub spell_family_mask: [u32; 4],
}

impl SpellProcEventSpellInfoLikeCpp {
    pub fn is_affected_like_cpp(&self, family_name: u32, family_mask: [u32; 4]) -> bool {
        if family_name == 0 {
            return true;
        }

        if family_name != self.spell_family_name {
            return false;
        }

        if family_mask.iter().any(|mask| *mask != 0)
            && !family_mask
                .iter()
                .zip(self.spell_family_mask.iter())
                .any(|(required, actual)| required & actual != 0)
        {
            return false;
        }

        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellProcEventInfoLikeCpp {
    pub type_mask: [u32; 2],
    pub actor_is_player: bool,
    pub action_target_exists: bool,
    pub action_target_is_honor_or_xp: bool,
    pub proc_spell_has_positive_power_cost: Option<bool>,
    pub school_mask: u8,
    pub spell_info: Option<SpellProcEventSpellInfoLikeCpp>,
    pub spell_type_mask: u32,
    pub spell_phase_mask: u32,
    pub hit_mask: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImplicitProcAuraInfoLikeCpp {
    pub spell_type_mask: u32,
    pub triggered_can_proc: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImplicitSpellProcEffectLikeCpp {
    pub effect_index: u32,
    pub is_effect: bool,
    pub is_aura: bool,
    pub aura_type: i32,
    pub spell_class_mask: [u32; 4],
    pub calc_value: i32,
    pub trigger_spell: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpellProcSourceSpellInfoLikeCpp {
    pub spell_id: u32,
    pub difficulty: u32,
    pub first_rank_spell_id: u32,
    pub next_rank_spell_id: Option<u32>,
    pub spell_family_name: u32,
    pub proc_flags: [u32; 2],
    pub proc_charges: u32,
    pub proc_chance: f32,
    pub proc_cooldown_ms: u32,
    pub proc_base_ppm: f32,
    pub attributes3: u32,
    pub effects: Vec<SpellEffectInfo>,
}

impl SpellProcSourceSpellInfoLikeCpp {
    pub fn from_loaded_spell_like_cpp(
        spell_id: u32,
        difficulty_id: u8,
        spells: &SpellStore,
        difficulties: &crate::difficulty::DifficultyStore,
        spell_chains: &SpellChainStoreLikeCpp,
        spell_aura_options: &crate::spell_db2::SpellAuraOptionsStore,
        spell_class_options: &crate::spell_db2::SpellClassOptionsStore,
        spell_procs_per_minute: &crate::spell_db2::SpellProcsPerMinuteStore,
    ) -> Result<Option<Self>> {
        if !spells.contains_spell_info_exact_like_cpp(spell_id, difficulty_id) {
            return Ok(None);
        }

        let spell_id_key = spell_id as i32;
        let aura_options = resolve_spell_aura_options_entry(
            spell_aura_options,
            spell_id,
            difficulty_id,
            Some(difficulties),
        )
        .map_err(|error| anyhow::anyhow!("failed to resolve proc aura options: {error:?}"))?;
        let (spell_family_name, _) = resolve_spell_family(
            spell_class_options,
            spell_id_key,
            difficulty_id,
            Some(difficulties),
        )
        .map_err(|error| anyhow::anyhow!("failed to resolve proc spell family: {error:?}"))?;
        let attributes =
            resolve_spell_attributes(spells, spell_id_key, difficulty_id, Some(difficulties))
                .map_err(|error| {
                    anyhow::anyhow!("failed to resolve proc spell attributes: {error:?}")
                })?;
        let resolved_effects =
            resolve_spell_effect_rows(spells, spell_id_key, difficulty_id, Some(difficulties))
                .map_err(|error| {
                    anyhow::anyhow!("failed to resolve proc spell effects: {error:?}")
                })?;

        let effects_len = resolved_effects
            .last()
            .map_or(0, |effect| effect.effect_index as usize + 1);
        let mut effects = (0..effects_len)
            .map(|effect_index| SpellEffectInfo {
                effect_index: effect_index as u32,
                polarity_metadata: Some(SpellEffectPolarityMetadata::default()),
                ..SpellEffectInfo::default()
            })
            .collect::<Vec<_>>();
        for effect in resolved_effects {
            let effect_index = usize::try_from(effect.effect_index)
                .map_err(|_| anyhow::anyhow!("resolved proc effect index is not addressable"))?;
            effects[effect_index] = effect.clone();
        }

        Ok(Some(Self {
            spell_id,
            difficulty: u32::from(difficulty_id),
            first_rank_spell_id: spell_chains.first_spell_in_chain_like_cpp(spell_id),
            next_rank_spell_id: match spell_chains.next_spell_in_chain_like_cpp(spell_id) {
                0 => None,
                next => Some(next),
            },
            spell_family_name: u32::from(spell_family_name),
            proc_flags: aura_options
                .map(|entry| {
                    [
                        entry.proc_type_mask[0] as u32,
                        entry.proc_type_mask[1] as u32,
                    ]
                })
                .unwrap_or([0, 0]),
            proc_charges: aura_options
                .map(|entry| entry.proc_charges as u32)
                .unwrap_or(0),
            proc_chance: aura_options
                .map(|entry| f32::from(entry.proc_chance))
                .unwrap_or(0.0),
            proc_cooldown_ms: aura_options
                .map(|entry| entry.proc_category_recovery as u32)
                .unwrap_or(0),
            proc_base_ppm: aura_options
                .and_then(|entry| {
                    spell_procs_per_minute.get(u32::from(entry.spell_procs_per_minute_id))
                })
                .map(|entry| entry.base_proc_rate)
                .unwrap_or(0.0),
            attributes3: attributes.map(|attributes| attributes[3]).unwrap_or(0),
            effects,
        }))
    }

    pub fn is_ranked_like_cpp(&self) -> bool {
        self.first_rank_spell_id != self.spell_id || self.next_rank_spell_id.is_some()
    }

    pub fn implicit_proc_source_like_cpp(&self) -> ImplicitSpellProcSourceLikeCpp {
        ImplicitSpellProcSourceLikeCpp {
            spell_id: self.spell_id,
            difficulty: self.difficulty,
            spell_family_name: self.spell_family_name,
            proc_flags: self.proc_flags,
            proc_chance: self.proc_chance,
            proc_cooldown_ms: self.proc_cooldown_ms,
            proc_charges: self.proc_charges,
            proc_base_ppm: self.proc_base_ppm,
            attributes3: self.attributes3,
            effects: self
                .effects
                .iter()
                .map(|effect| ImplicitSpellProcEffectLikeCpp {
                    effect_index: effect.effect_index,
                    is_effect: effect.effect != 0,
                    is_aura: effect.is_aura_like_cpp(),
                    aura_type: effect.effect_aura,
                    spell_class_mask: effect.effect_spell_class_mask,
                    calc_value: effect.calc_value_no_caster_like_cpp(),
                    trigger_spell: effect.effect_trigger_spell as u32,
                })
                .collect(),
        }
    }
}

impl SpellInfo {
    /// Convenience: returns the effective cooldown (per-spell or global, whichever is larger).
    pub fn effective_cooldown_ms(&self) -> u32 {
        self.recovery_time_ms.max(self.cooldown_ms)
    }

    /// Returns true if this spell has a cast time (not instant).
    pub fn has_cast_time(&self) -> bool {
        self.cast_time_ms > 0
    }

    pub fn effects(&self) -> &[SpellEffectInfo] {
        &self.effects
    }

    pub fn has_aura_like_cpp(&self, aura_type: i32) -> bool {
        self.effects
            .iter()
            .any(|effect| effect.effect_aura == aura_type)
    }

    pub fn has_effect_like_cpp(&self, effect_type: u32) -> bool {
        self.effects
            .iter()
            .any(|effect| effect.effect == effect_type)
    }

    /// Returns every distinct primary-profession skill line referenced by a
    /// C++ `SPELL_EFFECT_SKILL` effect.
    ///
    /// C++ treats a missing `SkillLine` as non-primary. Rust's effective store
    /// can know an SQL-only record identity without hydrating category/parent
    /// payload, so an authorization caller must distinguish that case and fail
    /// closed rather than silently granting capacity.
    ///
    /// This returns ordered effect metadata only. It is not the set of skills
    /// learned by `Player::AddSpell`, whose C++ `SpellLearnSkillNode` selects
    /// a narrower outcome; the caller must resolve the actual learn path.
    ///
    /// The caller must first resolve this `SpellInfo` through the effective
    /// spell-key authority. This payload-only predicate cannot prove that a
    /// formerly hydrated spell remains effective after SQL/hotfix removal.
    pub fn primary_profession_skill_effect_ids_like_cpp(
        &self,
        skill_lines: &crate::skill_talent::SkillLineStore,
    ) -> Result<Vec<u32>, PrimaryProfessionSpellClassificationErrorLikeCpp> {
        let mut skill_effects: Vec<_> = self
            .effects
            .iter()
            .filter(|effect| effect.effect == spell_effect_types::SPELL_EFFECT_SKILL)
            .collect();
        skill_effects.sort_by_key(|effect| effect.effect_index);

        let mut seen_primary_skills = BTreeSet::new();
        let mut primary_skills = Vec::new();
        for effect in skill_effects {
            let skill_id = u32::try_from(effect.effect_misc_value_1).map_err(|_| {
                PrimaryProfessionSpellClassificationErrorLikeCpp::InvalidSkillId {
                    spell_id: self.spell_id,
                    effect_index: effect.effect_index,
                    skill_id: effect.effect_misc_value_1,
                }
            })?;
            let Some(is_primary) = skill_lines.is_primary_profession_skill_like_cpp(skill_id)
            else {
                return Err(
                    PrimaryProfessionSpellClassificationErrorLikeCpp::MissingSkillLinePayload {
                        spell_id: self.spell_id,
                        skill_id,
                    },
                );
            };
            if is_primary && seen_primary_skills.insert(skill_id) {
                primary_skills.push(skill_id);
            }
        }

        Ok(primary_skills)
    }

    /// C++ `SpellInfo::IsPrimaryProfession`.
    ///
    /// This is a boolean property of the spell's effects, not a description
    /// of which skills `Player::AddSpell` will learn. If partial metadata
    /// makes one effect undecidable, a later hydrated primary effect still
    /// proves the boolean result; otherwise the missing payload fails closed.
    pub fn is_primary_profession_like_cpp(
        &self,
        skill_lines: &crate::skill_talent::SkillLineStore,
    ) -> Result<bool, PrimaryProfessionSpellClassificationErrorLikeCpp> {
        let mut skill_effects: Vec<_> = self
            .effects
            .iter()
            .filter(|effect| effect.effect == spell_effect_types::SPELL_EFFECT_SKILL)
            .collect();
        skill_effects.sort_by_key(|effect| effect.effect_index);

        let mut undecidable = None;
        for effect in skill_effects {
            let skill_id = match u32::try_from(effect.effect_misc_value_1) {
                Ok(skill_id) => skill_id,
                Err(_) => {
                    undecidable.get_or_insert(
                        PrimaryProfessionSpellClassificationErrorLikeCpp::InvalidSkillId {
                            spell_id: self.spell_id,
                            effect_index: effect.effect_index,
                            skill_id: effect.effect_misc_value_1,
                        },
                    );
                    continue;
                }
            };
            match skill_lines.is_primary_profession_skill_like_cpp(skill_id) {
                Some(true) => return Ok(true),
                Some(false) => {}
                None => {
                    undecidable.get_or_insert(
                        PrimaryProfessionSpellClassificationErrorLikeCpp::MissingSkillLinePayload {
                            spell_id: self.spell_id,
                            skill_id,
                        },
                    );
                }
            }
        }

        undecidable.map_or(Ok(false), Err)
    }

    /// C++ `SpellInfo::IsPrimaryProfessionFirstRank`.
    ///
    /// `SpellInfo::GetRank()` returns one for an unranked spell. That differs
    /// intentionally from Rust's existing `SpellMgr::GetSpellRank`-shaped
    /// accessor, which returns zero when no chain node exists.
    pub fn is_primary_profession_first_rank_like_cpp(
        &self,
        skill_lines: &crate::skill_talent::SkillLineStore,
        spell_chains: &SpellChainStoreLikeCpp,
    ) -> Result<bool, PrimaryProfessionSpellClassificationErrorLikeCpp> {
        let spell_id = u32::try_from(self.spell_id).map_err(|_| {
            PrimaryProfessionSpellClassificationErrorLikeCpp::InvalidSpellId {
                spell_id: self.spell_id,
            }
        })?;
        let rank = match spell_chains.spell_chain_lookup_like_cpp(spell_id) {
            SpellChainLookupLikeCpp::Node(node) => node.rank,
            SpellChainLookupLikeCpp::Unranked => 1,
            SpellChainLookupLikeCpp::Indeterminate(_) => {
                // Preserve the other safe short-circuit in C++'s
                // `IsPrimaryProfession() && GetRank() == 1`: a spell proven
                // non-primary is false regardless of an ambiguous rank.
                return match self.is_primary_profession_like_cpp(skill_lines) {
                    Ok(false) => Ok(false),
                    Ok(true) | Err(_) => Err(
                        PrimaryProfessionSpellClassificationErrorLikeCpp::RankChainIndeterminate {
                            spell_id,
                        },
                    ),
                };
            }
        };
        // With complete C++ data this is equivalent to the original
        // `IsPrimaryProfession() && GetRank() == 1`. Resolving rank first also
        // avoids requiring partial SkillLine payload when rank already proves
        // the result false.
        if rank != 1 {
            return Ok(false);
        }

        self.is_primary_profession_like_cpp(skill_lines)
    }

    pub fn requires_spell_focus_like_cpp(&self) -> bool {
        self.requires_spell_focus != 0
    }

    /// Represented subset of C++ `SpellInfo::CalcPowerCost` (`SpellInfo.cpp:3984`).
    ///
    /// This covers the DB2 `ManaCost` flat amount and mana percentage costs used
    /// by early live casts. Aura/spellmod/NPC scaling and non-mana max-power DB2
    /// lookups are intentionally deferred.
    pub fn calc_power_costs_like_cpp(&self, caster_create_mana: i32) -> Vec<SpellPowerCostLikeCpp> {
        let mut costs = Vec::new();

        for power in &self.power_costs {
            // C++ skips this power entry unless the caster has the required aura.
            // The represented cast path has no full aura query yet, so fail-open
            // by ignoring gated costs rather than charging the wrong row.
            if power.required_aura_spell_id != 0 {
                continue;
            }

            let mut amount = power.mana_cost;
            if power.power_cost_pct != 0.0 {
                if power.power_type == PowerType::Mana as i8 {
                    amount +=
                        calculate_pct_i32_like_cpp(caster_create_mana.max(0), power.power_cost_pct);
                } else {
                    continue;
                }
            }

            Self::push_power_cost_like_cpp(&mut costs, power.power_type, amount);
        }

        costs
    }

    fn push_power_cost_like_cpp(
        costs: &mut Vec<SpellPowerCostLikeCpp>,
        power_type: i8,
        amount: i32,
    ) {
        if amount == 0 {
            return;
        }

        if let Some(existing) = costs.iter_mut().find(|cost| cost.power_type == power_type) {
            existing.amount = existing.amount.saturating_add(amount);
        } else {
            costs.push(SpellPowerCostLikeCpp { power_type, amount });
        }
    }

    pub fn normalized_implicit_target_effect_mask_like_cpp(&self, mut effect_mask: u32) -> u32 {
        let original_mask = effect_mask;
        for effect in &self.effects {
            let bit = 1u32.checked_shl(effect.effect_index).unwrap_or(0);
            if bit == 0 || (original_mask & bit) == 0 {
                continue;
            }

            if !effect.accepts_implicit_target_conditions_like_cpp() {
                effect_mask &= !bit;
            }
        }
        effect_mask
    }
}

impl SpellEffectInfo {
    pub fn is_aura_like_cpp(&self) -> bool {
        use spell_effect_types::*;
        matches!(
            self.effect,
            SPELL_EFFECT_APPLY_AURA
                | SPELL_EFFECT_APPLY_AREA_AURA_PARTY
                | SPELL_EFFECT_APPLY_AREA_AURA_RAID
                | SPELL_EFFECT_APPLY_AREA_AURA_FRIEND
                | SPELL_EFFECT_APPLY_AREA_AURA_ENEMY
                | SPELL_EFFECT_APPLY_AREA_AURA_PET
                | SPELL_EFFECT_APPLY_AREA_AURA_OWNER
                | SPELL_EFFECT_APPLY_AURA_ON_PET
                | SPELL_EFFECT_APPLY_AREA_AURA_SUMMONS
                | SPELL_EFFECT_APPLY_AREA_AURA_PARTY_NONRANDOM
        )
    }

    pub fn calc_value_no_caster_with_die_roll_like_cpp<F>(&self, mut roll_die: F) -> i32
    where
        F: FnMut(i32, i32) -> i32,
    {
        let mut value = f64::from(self.effect_base_points);
        match self.effect_die_sides {
            0 => {}
            1 => value += 1.0,
            die_sides if die_sides > 1 => value += f64::from(roll_die(1, die_sides)),
            die_sides => value += f64::from(roll_die(die_sides, 1)),
        }
        value.round() as i32
    }

    /// C++ `SpellEffectInfo::CalcValueMultiplier` (`SpellInfo.cpp:624-631`):
    /// the effect's `Amplitude`, scaled by the caster's `SpellModOp::Amplitude`
    /// spellmods. The represented paths have no spellmod owner, so the value is
    /// the data amplitude alone, exactly like C++ with a null caster.
    pub fn calc_value_multiplier_like_cpp(&self) -> f32 {
        self.effect_amplitude
    }

    pub fn calc_value_no_caster_like_cpp(&self) -> i32 {
        use rand::Rng;

        self.calc_value_no_caster_with_die_roll_like_cpp(|min, max| {
            rand::thread_rng().gen_range(min..=max)
        })
    }

    pub fn is_mounted_aura_like_cpp(&self) -> bool {
        self.effect == spell_effect_types::SPELL_EFFECT_APPLY_AURA
            && self.effect_aura == aura_types::SPELL_AURA_MOUNTED
    }

    pub fn is_mod_shapeshift_aura_like_cpp(&self) -> bool {
        self.effect == spell_effect_types::SPELL_EFFECT_APPLY_AURA
            && self.effect_aura == aura_types::SPELL_AURA_MOD_SHAPESHIFT
    }

    pub fn is_provide_spell_focus_aura_like_cpp(&self) -> bool {
        self.effect == spell_effect_types::SPELL_EFFECT_APPLY_AURA
            && self.effect_aura == aura_types::SPELL_AURA_PROVIDE_SPELL_FOCUS
    }

    pub fn is_battle_pet_xp_pct_aura_like_cpp(&self) -> bool {
        self.effect == spell_effect_types::SPELL_EFFECT_APPLY_AURA
            && self.effect_aura == aura_types::SPELL_AURA_MOD_BATTLE_PET_XP_PCT
    }

    pub fn has_focus_destination_implicit_target_like_cpp(&self) -> bool {
        matches!(
            self.implicit_target_1,
            implicit_targets::TARGET_DEST_NEARBY_ENTRY
                | implicit_targets::TARGET_DEST_NEARBY_ENTRY_2
                | implicit_targets::TARGET_DEST_NEARBY_ENTRY_OR_DB
        ) || matches!(
            self.implicit_target_2,
            implicit_targets::TARGET_DEST_NEARBY_ENTRY
                | implicit_targets::TARGET_DEST_NEARBY_ENTRY_2
                | implicit_targets::TARGET_DEST_NEARBY_ENTRY_OR_DB
        )
    }

    pub fn accepts_implicit_target_conditions_like_cpp(&self) -> bool {
        self.chain_targets > 0
            || implicit_target_category_accepts_conditions_like_cpp(self.implicit_target_1)
            || implicit_target_category_accepts_conditions_like_cpp(self.implicit_target_2)
            || spell_effect_accepts_implicit_target_conditions_like_cpp(self.effect)
    }

    pub fn has_spell_target_position_target_like_cpp(&self) -> bool {
        matches!(
            self.implicit_target_1,
            implicit_targets::TARGET_DEST_DB | implicit_targets::TARGET_DEST_NEARBY_ENTRY_OR_DB
        ) || matches!(
            self.implicit_target_2,
            implicit_targets::TARGET_DEST_DB | implicit_targets::TARGET_DEST_NEARBY_ENTRY_OR_DB
        )
    }
}

/// In-memory store of all spells loaded from DB2 or hotfixes database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SpellInterruptRowLikeCpp {
    pub(super) key: (i32, u8),
    pub(super) cast_interrupt_flags: u32,
    pub(super) flags: ([u32; 2], [u32; 2]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SpellHitEffectMechanicRowLikeCpp {
    pub(super) record_id: u32,
    pub(super) mechanic: i32,
    pub(super) aura_period: i32,
}

/// Represented C++ `SpellInfo::IsPositive` (`NegativeEffects.none()`).
/// The current spell model does not persist C++'s calculated bitset, so this
/// keeps the target/aura/sign fallback next to the canonical spell metadata.
pub fn represented_spell_is_positive_like_cpp(spell_info: &SpellInfo) -> bool {
    let effects: Vec<(u32, i32, i32, u32, u32)> = if spell_info.effects().is_empty() {
        vec![(
            spell_info.effect_type,
            spell_info.aura_type.unwrap_or(0),
            spell_info.effect_base_points,
            0,
            0,
        )]
    } else {
        spell_info
            .effects()
            .iter()
            .map(|effect| {
                (
                    effect.effect,
                    effect.effect_aura,
                    effect.effect_base_points,
                    effect.implicit_target_1,
                    effect.implicit_target_2,
                )
            })
            .collect()
    };

    const fn target_checks_enemy_like_cpp(target: u32) -> bool {
        matches!(
            target,
            2 | 6 | 15 | 16 | 24 | 28 | 53 | 54 | 93 | 104 | 108 | 115 | 116 | 129 | 134 | 151
        )
    }

    !effects
        .into_iter()
        .any(|(effect, aura, amount, target_a, target_b)| {
            let targets_enemy =
                target_checks_enemy_like_cpp(target_a) || target_checks_enemy_like_cpp(target_b);
            effect == spell_effect_types::SPELL_EFFECT_INSTAKILL
                || effect == spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
                || effect == spell_effect_types::SPELL_EFFECT_ENVIRONMENTAL_DAMAGE
                || effect == spell_effect_types::SPELL_EFFECT_POWER_DRAIN
                || effect == spell_effect_types::SPELL_EFFECT_POWER_BURN
                || effect == spell_effect_types::SPELL_EFFECT_HEALTH_LEECH
                || effect == spell_effect_types::SPELL_EFFECT_THREAT
                || effect == spell_effect_types::SPELL_EFFECT_MODIFY_THREAT_PERCENT
                || effect == spell_effect_types::SPELL_EFFECT_ATTACK_ME
                || effect == spell_effect_types::SPELL_EFFECT_DISTRACT
                || (effect == spell_effect_types::SPELL_EFFECT_APPLY_AURA
                    && (targets_enemy
                        || matches!(
                            aura,
                            aura_types::SPELL_AURA_PERIODIC_DAMAGE
                                | aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT
                                | aura_types::SPELL_AURA_MOD_CONFUSE
                                | aura_types::SPELL_AURA_MOD_FEAR
                                | aura_types::SPELL_AURA_MOD_TAUNT
                                | aura_types::SPELL_AURA_MOD_STUN
                                | aura_types::SPELL_AURA_MOD_ROOT
                                | aura_types::SPELL_AURA_MOD_SILENCE
                                | aura_types::SPELL_AURA_MOD_DECREASE_SPEED
                                | aura_types::SPELL_AURA_GHOST
                                | aura_types::SPELL_AURA_SCHOOL_HEAL_ABSORB
                        )
                        || (matches!(
                            aura,
                            aura_types::SPELL_AURA_MOD_STAT
                                | aura_types::SPELL_AURA_MOD_INCREASE_HEALTH
                                | aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT
                                | aura_types::SPELL_AURA_MOD_SCALE
                                | aura_types::SPELL_AURA_MOD_DAMAGE_PERCENT_DONE
                                | aura_types::SPELL_AURA_MOD_PERCENT_STAT
                        ) && amount < 0)))
        })
}

pub fn represented_spell_power_has_power_like_cpp(
    power_costs: &[SpellPowerCostLikeCpp],
    before_power: &[(i8, i32, i32)],
) -> bool {
    power_costs.iter().all(|cost| {
        if cost.amount <= 0 {
            return true;
        }
        let Some(power_type) = <PowerType as num_traits::FromPrimitive>::from_i8(cost.power_type)
        else {
            return true;
        };
        if matches!(
            power_type,
            PowerType::Health | PowerType::None | PowerType::Max
        ) {
            return true;
        }
        before_power
            .iter()
            .find(|(snapshot_power_type, _, _)| *snapshot_power_type == cost.power_type)
            .map(|(_, current, _)| *current >= cost.amount)
            .unwrap_or(false)
    })
}

pub fn represented_spell_valid_with_seen_like_cpp(
    spell_store: &SpellStore,
    spell_id: i32,
    seen: &mut HashSet<i32>,
) -> bool {
    if !seen.insert(spell_id) {
        return true;
    }

    let Some(spell_info) = spell_store.get(spell_id) else {
        return false;
    };

    spell_info.effects().iter().all(|effect| {
        if effect.effect != spell_effect_types::SPELL_EFFECT_LEARN_SPELL {
            return true;
        }
        if effect.effect_trigger_spell <= 0 {
            return false;
        }
        represented_spell_valid_with_seen_like_cpp(spell_store, effect.effect_trigger_spell, seen)
    })
}

pub fn player_target_spell_effect_is_hit_inert_like_cpp(effect: &SpellEffectInfo) -> bool {
    if effect.effect == spell_effect_types::SPELL_EFFECT_NONE
        || spell_effect_types::is_cpp_null_or_unused_noop(effect.effect)
    {
        return true;
    }
    if effect.effect_trigger_spell != 0 {
        return false;
    }
    match effect.effect {
        spell_effect_types::SPELL_EFFECT_APPLY_AURA => matches!(
            effect.effect_aura,
            aura_types::SPELL_AURA_MOD_STEALTH_DETECT
                | aura_types::SPELL_AURA_MOD_DAMAGE_PERCENT_DONE
                | aura_types::SPELL_AURA_MOD_PERCENT_STAT
                | aura_types::SPELL_AURA_MOD_TOTAL_STAT_PERCENTAGE
                | aura_types::SPELL_AURA_NO_PVP_CREDIT
                | aura_types::SPELL_AURA_MOD_REPUTATION_GAIN
                | aura_types::SPELL_AURA_MOD_XP_PCT
                | aura_types::SPELL_AURA_MOD_EXPERTISE
        ),
        spell_effect_types::SPELL_EFFECT_PARRY
        | spell_effect_types::SPELL_EFFECT_BLOCK
        | spell_effect_types::SPELL_EFFECT_DUAL_WIELD
        | spell_effect_types::SPELL_EFFECT_PROFICIENCY => true,
        _ => false,
    }
}
