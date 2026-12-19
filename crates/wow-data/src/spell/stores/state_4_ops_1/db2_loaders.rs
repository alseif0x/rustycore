// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! DB2 cast-time, cooldown, aura, and auxiliary store application for [`SpellStore`].

use super::super::*;

impl SpellStore {
    /// [M0.1/#14] Apply DB2 cast times onto already-built SpellInfo rows.
    ///
    /// Mirrors the C++ SpellInfo ctor `CastTimeEntry =
    /// sSpellCastTimesStore.LookupEntry(_misc->CastingTimeIndex)` (SpellInfo.cpp:1185)
    /// + `CalcCastTime`: cast time = `max(Base, Minimum)`, clamped to ≥ 0
    /// (SpellInfo.cpp:3922). Must run AFTER the hotfix merge, which overwrites
    /// `cast_time_ms` (and would clobber this back to 0).
    pub(in crate::spell) fn apply_db2_cast_times_like_cpp(
        &mut self,
        spell_misc_store: &crate::spell_db2::SpellMiscStore,
        spell_cast_times_store: &crate::spell_db2::SpellCastTimesStore,
    ) {
        self.cast_time_payload_loaded_like_cpp = true;
        for misc in spell_misc_store.entries_like_cpp() {
            let spell_id = misc.spell_id as i32;
            let cast_time = spell_cast_times_store
                .get(u32::from(misc.casting_time_index))
                .map(|entry| entry.base.max(entry.minimum).max(0) as u32);
            self.cast_times_by_difficulty_like_cpp.insert(
                (spell_id, misc.difficulty_id),
                (misc.casting_time_index, cast_time),
            );
            if misc.difficulty_id == 0
                && let Some(spell) = self.spells.get_mut(&spell_id)
                && let Some(cast_time) = cast_time
            {
                spell.cast_time_ms = cast_time;
            }
        }
    }
    /// [M0.1/#14] Apply DB2 per-spell cooldowns onto already-built SpellInfo rows.
    ///
    /// Mirrors C++ SpellInfo `RecoveryTime/CategoryRecoveryTime` from
    /// `sSpellCooldownsStore` (SpellInfo.cpp:1263) and `GetRecoveryTime() =
    /// max(RecoveryTime, CategoryRecoveryTime)` (SpellInfo.cpp:3981) — the per-spell
    /// cooldown the cast gate checks (`recovery_time_ms`). `StartRecoveryTime` (the
    /// GCD) is a separate mechanic and is intentionally left to the GCD path.
    /// Must run AFTER the hotfix merge (which overwrites `recovery_time_ms`).
    pub(in crate::spell) fn apply_db2_cooldowns_like_cpp(
        &mut self,
        spell_cooldowns_store: &crate::spell_db2::SpellCooldownsStore,
    ) {
        self.cooldown_payload_loaded_like_cpp = true;
        for entry in spell_cooldowns_store.entries_like_cpp() {
            let spell_id = entry.spell_id as i32;
            let cooldown = entry.start_recovery_time.max(0) as u32;
            let recovery = entry.recovery_time.max(0) as u32;
            let category_recovery = entry.category_recovery_time.max(0) as u32;
            self.cooldowns_by_difficulty_like_cpp.insert(
                (spell_id, entry.difficulty_id),
                (cooldown, recovery, category_recovery),
            );
            if entry.difficulty_id != 0 {
                continue;
            }
            if let Some(spell) = self.spells.get_mut(&spell_id) {
                spell.cooldown_ms = cooldown;
                spell.recovery_time_ms = recovery.max(category_recovery);
            }
        }
    }
    /// [M0.1/#72] Apply DB2 power costs onto already-built SpellInfo rows.
    ///
    /// Mirrors C++ `SpellMgr::LoadSpellInfoStore`, which stores
    /// `SpellPowerEntry` rows in `SpellInfo::PowerCosts` keyed by
    /// `SpellID`/difficulty/order (`SpellMgr.cpp:2550`, `DB2Stores.cpp:301`).
    /// C++ `SpellMgr::LoadSpellInfoStore` copies
    /// `SpellCastingRequirements::RequiresSpellFocus` into an already
    /// constructed `SpellInfo`. It never creates a spell from this table, so a
    /// requirements row for an unknown spell stays inert.
    pub(in crate::spell) fn apply_db2_casting_requirements_like_cpp(
        &mut self,
        spell_casting_requirements_store: &crate::spell_db2::SpellCastingRequirementsStore,
    ) {
        // C++'s DB2 iteration assigns this DIFFICULTY_NONE slot in record-ID
        // order, so a duplicated SpellID resolves to the highest record ID.
        let mut effective_by_spell: HashMap<i32, (u32, u16, u8, u16)> = HashMap::new();
        for entry in spell_casting_requirements_store.entries_like_cpp() {
            effective_by_spell
                .entry(entry.spell_id)
                .and_modify(|current| {
                    if entry.id > current.0 {
                        *current = (
                            entry.id,
                            entry.requires_spell_focus,
                            entry.facing_caster_flags,
                            entry.required_areas_id,
                        );
                    }
                })
                .or_insert((
                    entry.id,
                    entry.requires_spell_focus,
                    entry.facing_caster_flags,
                    entry.required_areas_id,
                ));
        }

        self.spell_focus_requirements_like_cpp = effective_by_spell
            .iter()
            .map(|(&spell_id, &(_, requires_spell_focus, _, _))| {
                (spell_id, u32::from(requires_spell_focus))
            })
            .collect();
        self.spell_facing_caster_flags_like_cpp = effective_by_spell
            .iter()
            .filter_map(|(&spell_id, &(_, _, facing_caster_flags, _))| {
                (facing_caster_flags != 0).then_some((spell_id, facing_caster_flags))
            })
            .collect();
        self.spell_required_areas_id_like_cpp = effective_by_spell
            .iter()
            .filter_map(|(&spell_id, &(_, _, _, required_areas_id))| {
                (required_areas_id != 0).then_some((spell_id, required_areas_id))
            })
            .collect();

        for spell in self.spells.values_mut() {
            spell.requires_spell_focus = effective_by_spell
                .get(&spell.spell_id)
                .map_or(0, |(_, requires_spell_focus, _, _)| {
                    u32::from(*requires_spell_focus)
                });
        }
    }
    pub(in crate::spell) fn apply_db2_power_costs_like_cpp(
        &mut self,
        spell_power_store: &crate::spell_db2::SpellPowerStore,
        spell_power_difficulty_store: &crate::spell_db2::SpellPowerDifficultyStore,
    ) {
        self.power_cost_payload_loaded_like_cpp = true;
        for spell in self.spells.values_mut() {
            spell.power_costs.clear();
        }
        self.power_costs_by_difficulty_like_cpp.clear();

        // C++ walks `sSpellPowerStore` through its record-ID ordered index, so
        // two rows that collide on the same spell and order index must resolve
        // to the highest record ID rather than to a `HashMap` iteration order.
        for power in spell_power_store.entries_by_record_id_like_cpp() {
            if power.spell_id == 0 {
                continue;
            }
            let spell_id = power.spell_id as i32;

            let (difficulty_id, order_index) = spell_power_difficulty_store
                .get(power.id)
                .map(|difficulty| (difficulty.difficulty_id, difficulty.order_index))
                .unwrap_or((0, power.order_index));
            let power_cost = SpellPowerCostInfoLikeCpp {
                order_index,
                power_type: power.power_type,
                mana_cost: power.mana_cost,
                mana_cost_per_level: power.mana_cost_per_level,
                mana_per_second: power.mana_per_second,
                power_cost_pct: power.power_cost_pct,
                power_cost_max_pct: power.power_cost_max_pct,
                power_pct_per_second: power.power_pct_per_second,
                required_aura_spell_id: power.required_aura_spell_id,
                optional_cost: power.optional_cost,
            };

            let by_difficulty = self
                .power_costs_by_difficulty_like_cpp
                .entry((spell_id, difficulty_id))
                .or_default();
            if let Some(existing) = by_difficulty
                .iter_mut()
                .find(|existing| existing.order_index == order_index)
            {
                *existing = power_cost;
            } else {
                by_difficulty.push(power_cost);
            }
            by_difficulty.sort_by_key(|entry| entry.order_index);
        }
        for (&(spell_id, difficulty_id), costs) in &self.power_costs_by_difficulty_like_cpp {
            if difficulty_id == 0
                && let Some(spell) = self.spells.get_mut(&spell_id)
            {
                spell.power_costs = costs.clone();
            }
        }
    }
    /// Look up a spell by ID.
    pub fn get(&self, spell_id: i32) -> Option<&SpellInfo> {
        self.spells.get(&spell_id)
    }
    /// C++ `SpellInfo::Stances` / `StancesNot` for login passive-cast gates.
    pub fn shapeshift_masks_like_cpp(&self, spell_id: i32) -> (u64, u64) {
        self.spell_shapeshift_masks
            .get(&spell_id)
            .copied()
            .unwrap_or((0, 0))
    }
    /// C++ `SpellInfo::IsPassive`, for the represented paths that currently
    /// only need the `SPELL_ATTR0_PASSIVE` gate.
    pub fn is_passive_like_cpp(&self, spell_id: i32) -> bool {
        self.has_attribute0_like_cpp(spell_id, attributes::SPELL_ATTR0_PASSIVE)
    }
    /// C++ `SpellInfo::IsChanneled`.
    pub fn is_channeled_like_cpp(&self, spell_id: i32) -> bool {
        self.has_attribute1_like_cpp(
            spell_id,
            attributes::SPELL_ATTR1_IS_CHANNELLED | attributes::SPELL_ATTR1_IS_SELF_CHANNELLED,
        )
    }
    /// Resolve the C++ `SpellInterrupts` row for one spell/difficulty.
    ///
    /// `SpellMgr::GetSpellInfo` tries the exact map difficulty before walking
    /// `DifficultyEntry::FallbackDifficultyID`. Keep both aura and channel
    /// words coupled to the same selected row rather than merging metadata
    /// across difficulties.
    pub fn interrupt_flags_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Option<([u32; 2], [u32; 2])> {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(flags) = self
                .spell_interrupt_flags
                .get(&(spell_id, difficulty_id))
                .copied()
            {
                return Some(flags);
            }

            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return None;
            }
            *visited_entry = true;

            difficulty_id = difficulty_store?.fallback_difficulty_id_like_cpp(difficulty_id)?;
        }
    }
    /// Resolve C++ `SpellInfo::InterruptFlags` (`SpellInterrupts.InterruptFlags`)
    /// through the map difficulty fallback chain.
    pub fn cast_interrupt_flags_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> u32 {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(&flags) = self
                .spell_cast_interrupt_flags
                .get(&(spell_id, difficulty_id))
            {
                return flags;
            }
            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return 0;
            }
            *visited_entry = true;
            let Some(next) = difficulty_store
                .and_then(|store| store.fallback_difficulty_id_like_cpp(difficulty_id))
            else {
                return if difficulty_id != 0 {
                    self.spell_cast_interrupt_flags
                        .get(&(spell_id, 0))
                        .copied()
                        .unwrap_or(0)
                } else {
                    0
                };
            };
            difficulty_id = next;
        }
    }
    /// C++ `SpellInfo::FacingCasterFlags` from `SpellCastingRequirements.db2`.
    pub fn facing_caster_flags_like_cpp(&self, spell_id: i32) -> u8 {
        self.spell_facing_caster_flags_like_cpp
            .get(&spell_id)
            .copied()
            .unwrap_or(0)
    }
    /// C++ `SpellInfo::RequiredAreasID` from `SpellCastingRequirements.db2`.
    pub fn required_areas_id_like_cpp(&self, spell_id: i32) -> u16 {
        self.spell_required_areas_id_like_cpp
            .get(&spell_id)
            .copied()
            .unwrap_or(0)
    }
    /// Resolve `SpellMisc.RangeIndex` through the map difficulty fallback chain.
    pub fn range_index_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Option<u16> {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(misc) = self
                .spell_hit_misc_by_difficulty
                .get(&(spell_id, difficulty_id))
            {
                return Some(misc.range_index);
            }
            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return None;
            }
            *visited_entry = true;
            let Some(next) = difficulty_store
                .and_then(|store| store.fallback_difficulty_id_like_cpp(difficulty_id))
            else {
                return if difficulty_id != 0 {
                    self.spell_hit_misc_by_difficulty
                        .get(&(spell_id, 0))
                        .map(|misc| misc.range_index)
                } else {
                    None
                };
            };
            difficulty_id = next;
        }
    }
    /// C++ `SpellMisc.Speed` and `SpellMisc.LaunchDelay` resolved via
    /// difficulty fallback (`Spell.cpp:855-870`, `2455-2478`).
    pub fn speed_and_launch_delay_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> (f32, f32) {
        self.hit_misc_for_difficulty_like_cpp(spell_id, requested_difficulty_id, difficulty_store)
            .map_or((0.0, 0.0), |misc| (misc.speed, misc.launch_delay))
    }

    /// C++ `SpellMisc.DurationIndex` resolved via difficulty fallback.
    pub fn duration_index_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Option<u16> {
        self.hit_misc_for_difficulty_like_cpp(spell_id, requested_difficulty_id, difficulty_store)
            .map(|misc| misc.duration_index)
    }

    /// C++ `SpellMisc.SchoolMask` resolved via difficulty fallback.
    pub fn school_mask_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Option<u8> {
        self.hit_misc_for_difficulty_like_cpp(spell_id, requested_difficulty_id, difficulty_store)
            .map(|misc| misc.school_mask)
    }

    fn hit_misc_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Option<&SpellHitMiscRowLikeCpp> {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(misc) = self
                .spell_hit_misc_by_difficulty
                .get(&(spell_id, difficulty_id))
            {
                return Some(misc);
            }
            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return None;
            }
            *visited_entry = true;
            let Some(next) = difficulty_store
                .and_then(|store| store.fallback_difficulty_id_like_cpp(difficulty_id))
            else {
                return if difficulty_id != 0 {
                    self.spell_hit_misc_by_difficulty.get(&(spell_id, 0))
                } else {
                    None
                };
            };
            difficulty_id = next;
        }
    }

    /// C++ `SpellCategories.DispelType` resolved via difficulty fallback.
    pub fn dispel_type_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> u32 {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(cat) = self
                .spell_hit_categories_by_difficulty
                .get(&(spell_id, difficulty_id))
            {
                return u32::try_from(cat.dispel_type).unwrap_or(0);
            }
            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return 0;
            }
            *visited_entry = true;
            let Some(next) = difficulty_store
                .and_then(|store| store.fallback_difficulty_id_like_cpp(difficulty_id))
            else {
                return if difficulty_id != 0 {
                    self.spell_hit_categories_by_difficulty
                        .get(&(spell_id, 0))
                        .and_then(|cat| u32::try_from(cat.dispel_type).ok())
                        .unwrap_or(0)
                } else {
                    0
                };
            };
            difficulty_id = next;
        }
    }

    /// C++ `SpellEffect.EffectAuraPeriod` (ms) resolved via difficulty fallback.
    pub fn effect_aura_period_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        effect_index: u32,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> i32 {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(row) = self
                .spell_hit_effect_mechanics_by_difficulty
                .get(&(spell_id, difficulty_id))
                .and_then(|map| map.get(&effect_index))
            {
                return row.aura_period;
            }
            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return 0;
            }
            *visited_entry = true;
            let Some(next) = difficulty_store
                .and_then(|store| store.fallback_difficulty_id_like_cpp(difficulty_id))
            else {
                return if difficulty_id != 0 {
                    self.spell_hit_effect_mechanics_by_difficulty
                        .get(&(spell_id, 0))
                        .and_then(|map| map.get(&effect_index))
                        .map_or(0, |row| row.aura_period)
                } else {
                    0
                };
            };
            difficulty_id = next;
        }
    }

    /// C++ `SpellInfo::HasAuraInterruptFlag` for the two
    /// `SpellAuraInterruptFlags` words loaded from difficulty zero.
    ///
    /// Transitional callers without map context retain the original base-row
    /// behavior; live paths should call the difficulty-aware variant.
    pub fn aura_interrupt_flags_like_cpp(&self, spell_id: i32) -> Option<[u32; 2]> {
        self.aura_interrupt_flags_for_difficulty_like_cpp(spell_id, 0, None)
    }
}
