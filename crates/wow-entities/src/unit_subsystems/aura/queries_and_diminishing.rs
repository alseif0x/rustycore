// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Aura query, visibility, death-removal, interrupt, state, and diminishing-returns methods.

use super::*;

impl AuraSubsystem {
    pub fn has_aura_spell_like_cpp(&self, spell_id: u32) -> bool {
        self.applied_auras
            .iter()
            .any(|aura| aura.spell_id == spell_id)
    }

    /// C++ `Unit::GetAuraEffectsByType(auraType).front()->GetCaster()` (`SpellHandler.cpp:460`).
    pub fn first_aura_caster_by_type_like_cpp(&self, aura_type: i32) -> Option<ObjectGuid> {
        self.applied_aura_types
            .get(&aura_type)
            .and_then(|list| list.first())
            .map(|aura| aura.caster_guid)
    }

    /// C++ `Unit::HasAuraTypeWithMiscvalue(auraType, miscvalue)` (`SpellHandler.cpp:561`).
    pub fn has_aura_type_with_misc_value_like_cpp(&self, aura_type: i32, misc_value: i32) -> bool {
        self.applied_aura_types
            .get(&aura_type)
            .into_iter()
            .flatten()
            .any(|aura| self.applied_aura_misc_values.get(aura).copied() == Some(misc_value))
    }

    /// Return `(slot, spell_id, effect_mask, misc_value, amount)` for each applied aura
    /// effect of `aura_type` on this unit, sorted deterministically by `(slot, spell_id)`.
    pub fn applied_aura_effects_of_type_like_cpp(
        &self,
        aura_type: i32,
    ) -> Vec<(u8, u32, u32, Option<i32>, i32)> {
        let mut out: Vec<(u8, u32, u32, Option<i32>, i32)> = self
            .applied_aura_types
            .get(&aura_type)
            .into_iter()
            .flatten()
            .map(|aura| {
                (
                    aura.slot,
                    aura.spell_id,
                    aura.effect_mask,
                    self.applied_aura_misc_values.get(aura).copied(),
                    self.applied_aura_amounts.get(aura).copied().unwrap_or(0),
                )
            })
            .collect();
        out.sort_unstable_by_key(|&(slot, spell_id, effect_mask, _, _)| {
            (slot, spell_id, effect_mask)
        });
        out
    }

    pub fn add_self_cast_addon_aura_like_cpp(
        &mut self,
        spell_id: u32,
        caster_guid: ObjectGuid,
    ) -> bool {
        self.add_self_cast_addon_aura_application_slot_like_cpp(spell_id, caster_guid, 0, 0)
            .is_some()
    }

    pub fn add_self_cast_addon_aura_application_like_cpp(
        &mut self,
        spell_id: u32,
        caster_guid: ObjectGuid,
        effect_mask: u32,
        flags: u32,
    ) -> bool {
        self.add_self_cast_addon_aura_application_slot_like_cpp(
            spell_id,
            caster_guid,
            effect_mask,
            flags,
        )
        .is_some()
    }

    /// Add one represented self-cast addon aura and return the newly admitted
    /// visible slot. The slot is the transient identity needed by the map
    /// owner to settle the C++ `Aura` cast provenance after this Unit-owned
    /// application is admitted.
    pub fn add_self_cast_addon_aura_application_slot_like_cpp(
        &mut self,
        spell_id: u32,
        caster_guid: ObjectGuid,
        effect_mask: u32,
        flags: u32,
    ) -> Option<u8> {
        if self
            .applied_auras
            .iter()
            .any(|aura| aura.spell_id == spell_id && aura.caster_guid == caster_guid)
        {
            return None;
        }

        let Some(slot) = (0..u8::MAX).find(|slot| !self.visible_auras.contains_key(slot)) else {
            return None;
        };
        let owned = OwnedAuraRef::new(spell_id, caster_guid, None);
        let applied = AppliedAuraRef::new(spell_id, caster_guid, slot, effect_mask);
        let aura_ref = applied.aura_ref();
        self.add_owned(owned);
        self.add_applied(applied);
        self.set_visible_with_application_like_cpp(
            slot,
            aura_ref,
            VisibleAuraApplicationLikeCpp::new(flags, Vec::new()),
        );
        Some(slot)
    }

    /// C++ `Unit::AddAura(spellInfo, MAX_EFFECT_MASK, target)` for the spawn
    /// addon path (`Creature::LoadCreaturesAddon`, `Creature.cpp:2777-2798` →
    /// `Unit::AddAura`, `Unit.cpp:11473-11517`): create the application and
    /// register one represented effect per `AuraEffect` the data seam resolved
    /// for the owner build mask (`Aura::BuildEffectMaskForOwner`,
    /// `SpellAuras.cpp:344-357`).
    ///
    /// The effect data uses the per-effect-slot `AppliedAuraRef` convention the
    /// pet-load and threat-snapshot paths already establish, so an aura with
    /// several effect slots keeps each slot's own amount and misc value for
    /// `has_aura_type_like_cpp`, `total_aura_modifier_like_cpp` and
    /// `aura_school_mask_like_cpp`. A record with no resolved effects keeps the
    /// bare mask-only application, as fixture records do.
    pub fn add_self_cast_addon_aura_application_with_effects_like_cpp(
        &mut self,
        spell_id: u32,
        caster_guid: ObjectGuid,
        effect_mask: u32,
        flags: u32,
        effects: &[CreatureAddonAuraEffectLikeCpp],
    ) -> bool {
        self.add_self_cast_addon_aura_application_with_effects_slot_like_cpp(
            spell_id,
            caster_guid,
            effect_mask,
            flags,
            effects,
        )
        .is_some()
    }

    /// Effects-aware form of
    /// [`Self::add_self_cast_addon_aura_application_slot_like_cpp`].
    pub fn add_self_cast_addon_aura_application_with_effects_slot_like_cpp(
        &mut self,
        spell_id: u32,
        caster_guid: ObjectGuid,
        effect_mask: u32,
        flags: u32,
        effects: &[CreatureAddonAuraEffectLikeCpp],
    ) -> Option<u8> {
        if effects.is_empty() {
            return self.add_self_cast_addon_aura_application_slot_like_cpp(
                spell_id,
                caster_guid,
                effect_mask,
                flags,
            );
        }
        if self
            .applied_auras
            .iter()
            .any(|aura| aura.spell_id == spell_id && aura.caster_guid == caster_guid)
        {
            return None;
        }
        let Some(slot) = (0..u8::MAX).find(|slot| !self.visible_auras.contains_key(slot)) else {
            return None;
        };
        self.add_owned(OwnedAuraRef::new(spell_id, caster_guid, None));
        for effect in effects {
            let effect_ref = AppliedAuraRef::new(
                spell_id,
                caster_guid,
                slot,
                1_u32 << u32::from(effect.effect_index),
            );
            self.register_applied_aura_effect_like_cpp(
                effect_ref,
                effect.aura_type,
                effect.amount,
                effect.misc_value,
            );
        }
        self.set_visible_with_application_like_cpp(
            slot,
            AuraRef::new(spell_id, caster_guid),
            VisibleAuraApplicationLikeCpp::new(
                flags,
                effects
                    .iter()
                    .map(|effect| VisibleAuraEffectAmountLikeCpp {
                        effect_index: effect.effect_index,
                        amount: effect.amount,
                    })
                    .collect(),
            ),
        );
        Some(slot)
    }

    pub fn has_aura_type_like_cpp(&self, aura_type: i32) -> bool {
        self.applied_aura_types
            .get(&aura_type)
            .is_some_and(|auras| !auras.is_empty())
    }

    pub fn has_aura_type_with_caster_like_cpp(
        &self,
        aura_type: i32,
        caster_guid: ObjectGuid,
    ) -> bool {
        self.applied_aura_types
            .get(&aura_type)
            .is_some_and(|auras| auras.iter().any(|aura| aura.caster_guid == caster_guid))
    }

    pub fn total_aura_modifier_like_cpp(&self, aura_type: i32) -> i32 {
        self.applied_aura_types
            .get(&aura_type)
            .into_iter()
            .flatten()
            .map(|aura| self.applied_aura_amounts.get(aura).copied().unwrap_or(0))
            .sum()
    }

    /// C++ `Unit::GetSchoolImmunityMask` / `GetDamageImmunityMask` reduce
    /// the misc values of the corresponding aura effects to a school mask.
    pub fn aura_school_mask_like_cpp(&self, aura_type: i32) -> u32 {
        self.applied_aura_types
            .get(&aura_type)
            .into_iter()
            .flatten()
            .fold(0_u32, |mask, aura| {
                mask | self
                    .applied_aura_misc_values
                    .get(aura)
                    .copied()
                    .unwrap_or(0) as u32
            })
    }

    /// C++ `GetTotalAuraMultiplierByMiscMask`: multiply percentage aura
    /// amounts whose `MiscValue` intersects the requested school mask.
    pub fn total_aura_multiplier_by_misc_mask_like_cpp(
        &self,
        aura_type: i32,
        misc_mask: u32,
    ) -> f32 {
        self.applied_aura_types
            .get(&aura_type)
            .into_iter()
            .flatten()
            .filter(|aura| {
                self.applied_aura_misc_values
                    .get(aura)
                    .is_some_and(|value| (*value as u32) & misc_mask != 0)
            })
            .fold(1.0_f32, |multiplier, aura| {
                let amount = self.applied_aura_amounts.get(aura).copied().unwrap_or(0);
                multiplier * (1.0 + amount as f32 / 100.0)
            })
    }

    /// C++ `Unit::GetTotalAuraMultiplier`: multiply percentage aura amounts for `aura_type`.
    pub fn total_aura_multiplier_like_cpp(&self, aura_type: i32) -> f32 {
        self.applied_aura_types
            .get(&aura_type)
            .into_iter()
            .flatten()
            .fold(1.0_f32, |multiplier, aura| {
                let amount = self.applied_aura_amounts.get(aura).copied().unwrap_or(0);
                multiplier * (1.0 + amount as f32 / 100.0)
            })
    }

    /// C++ `Unit::GetTotalAuraModifierByMiscMask`: sum flat aura amounts whose
    /// `MiscValue` intersects `misc_mask`.
    pub fn total_aura_modifier_by_misc_mask_like_cpp(&self, aura_type: i32, misc_mask: u32) -> i32 {
        self.applied_aura_types
            .get(&aura_type)
            .into_iter()
            .flatten()
            .filter(|aura| {
                self.applied_aura_misc_values
                    .get(aura)
                    .is_some_and(|value| (*value as u32) & misc_mask != 0)
            })
            .fold(0_i32, |sum, aura| {
                let amount = self.applied_aura_amounts.get(aura).copied().unwrap_or(0);
                sum.saturating_add(amount)
            })
    }

    /// C++ `Unit::IsImmunedToDamage(SpellSchoolMask)` (`Unit.cpp:7320-7336`):
    /// returns `true` when active `SPELL_AURA_SCHOOL_IMMUNITY` (`39`) or
    /// `SPELL_AURA_DAMAGE_IMMUNITY` (`40`) covers every school in `school_mask`.
    pub fn is_immuned_to_damage_school_like_cpp(&self, school_mask: u32) -> bool {
        const SPELL_AURA_SCHOOL_IMMUNITY: i32 = 39;
        const SPELL_AURA_DAMAGE_IMMUNITY: i32 = 40;
        if school_mask == 0 {
            return false;
        }
        let school_immune = self.aura_school_mask_like_cpp(SPELL_AURA_SCHOOL_IMMUNITY);
        if (school_immune & school_mask) == school_mask {
            return true;
        }
        let damage_immune = self.aura_school_mask_like_cpp(SPELL_AURA_DAMAGE_IMMUNITY);
        (damage_immune & school_mask) == school_mask
    }

    /// C++ `SPELL_AURA_DISPEL_IMMUNITY` (`41`, `Unit.cpp:7404-7410`):
    /// returns `true` when an active dispel-immunity aura protects `dispel_type`.
    pub fn is_immuned_to_dispel_type_like_cpp(&self, dispel_type: u32) -> bool {
        const SPELL_AURA_DISPEL_IMMUNITY: i32 = 41;
        if dispel_type == 0 {
            return false;
        }
        let Ok(target_val) = i32::try_from(dispel_type) else {
            return false;
        };
        self.applied_aura_types
            .get(&SPELL_AURA_DISPEL_IMMUNITY)
            .into_iter()
            .flatten()
            .any(|aura| self.applied_aura_misc_values.get(aura).copied() == Some(target_val))
    }

    /// C++ `SPELL_AURA_MECHANIC_IMMUNITY` (`77`) & `SPELL_AURA_MECHANIC_IMMUNITY_MASK` (`147`)
    /// (`Unit.cpp:7420-7440`): returns `true` when immune to `mechanic`.
    pub fn is_immuned_to_mechanic_like_cpp(&self, mechanic: u32) -> bool {
        const SPELL_AURA_MECHANIC_IMMUNITY: i32 = 77;
        const SPELL_AURA_MECHANIC_IMMUNITY_MASK: i32 = 147;
        if mechanic == 0 {
            return false;
        }
        if let Ok(mech_i32) = i32::try_from(mechanic)
            && self
                .applied_aura_types
                .get(&SPELL_AURA_MECHANIC_IMMUNITY)
                .into_iter()
                .flatten()
                .any(|aura| self.applied_aura_misc_values.get(aura).copied() == Some(mech_i32))
        {
            return true;
        }
        if mechanic <= u32::BITS {
            let bit = 1u32 << (mechanic - 1);
            let mask = self.aura_school_mask_like_cpp(SPELL_AURA_MECHANIC_IMMUNITY_MASK);
            if (mask & bit) != 0 {
                return true;
            }
        }
        false
    }

    /// C++ `Unit::GetMechanicImmunityMask` (`Unit.cpp:7485-7493`): returns the
    /// bitmask `(1u64 << mechanic)` across active `SPELL_AURA_MECHANIC_IMMUNITY`
    /// (`77`) and `SPELL_AURA_MECHANIC_IMMUNITY_MASK` (`147`) auras.
    pub fn mechanic_immunity_mask_like_cpp(&self) -> u64 {
        const SPELL_AURA_MECHANIC_IMMUNITY: i32 = 77;
        const SPELL_AURA_MECHANIC_IMMUNITY_MASK: i32 = 147;
        let mut mask = 0u64;
        for aura in self
            .applied_aura_types
            .get(&SPELL_AURA_MECHANIC_IMMUNITY)
            .into_iter()
            .flatten()
        {
            if let Some(&mech) = self.applied_aura_misc_values.get(aura)
                && let Ok(mech_u32) = u32::try_from(mech)
                && mech_u32 > 0
                && mech_u32 < u64::BITS
            {
                mask |= 1u64 << mech_u32;
            }
        }
        // `SPELL_AURA_MECHANIC_IMMUNITY_MASK` stores 0-indexed bits `(1 << (mech - 1))`
        // matching `is_immuned_to_mechanic_like_cpp`; shift left by 1 into C++
        // `Unit::GetMechanicImmunityMask` `(1 << mech)` bit positions.
        let raw_mask = self.aura_school_mask_like_cpp(SPELL_AURA_MECHANIC_IMMUNITY_MASK);
        mask |= u64::from(raw_mask) << 1;
        mask
    }

    /// C++ `Unit::SpellHealingBonusTaken` percentage multiplier combining
    /// `SPELL_AURA_MOD_HEALING_PCT` (`118`, max-positive * min-negative) and
    /// multiplicative `SPELL_AURA_MOD_HEALING_RECEIVED` (`283`), clamped `>= 0.0`.
    pub fn healing_taken_multiplier_like_cpp(&self) -> f32 {
        const SPELL_AURA_MOD_HEALING_PCT: i32 = 118;
        const SPELL_AURA_MOD_HEALING_RECEIVED: i32 = 283;
        let mut min_neg = 0i32;
        let mut max_pos = 0i32;
        for aura in self
            .applied_aura_types
            .get(&SPELL_AURA_MOD_HEALING_PCT)
            .into_iter()
            .flatten()
        {
            let amt = self.applied_aura_amounts.get(aura).copied().unwrap_or(0);
            min_neg = min_neg.min(amt);
            max_pos = max_pos.max(amt);
        }
        let mut mult = 1.0_f32;
        if min_neg != 0 {
            mult *= 1.0 + min_neg as f32 / 100.0;
        }
        if max_pos != 0 {
            mult *= 1.0 + max_pos as f32 / 100.0;
        }
        mult *= self.total_aura_multiplier_like_cpp(SPELL_AURA_MOD_HEALING_RECEIVED);
        mult.max(0.0)
    }

    /// Unified C++ `Unit::SpellDamageBonusTaken` (`14`, `87`) + `CalcAbsorbResist`
    /// (`69` `SCHOOL_ABSORB`, `97` `MANA_SHIELD`) pipeline for players and creatures.
    /// Returns `(final_damage, total_absorbed, depleted_auras)`.
    pub fn apply_incoming_damage_mitigation_and_absorbs_like_cpp(
        &mut self,
        school_mask: u32,
        incoming_damage: u32,
        current_mana: &mut u32,
    ) -> (u32, u32, Vec<AppliedAuraRef>) {
        let flat = self.damage_taken_flat_modifier_like_cpp(school_mask);
        let pct = self.damage_taken_percent_multiplier_like_cpp(school_mask);
        let modified = if flat != 0 || (pct - 1.0).abs() > 1e-5 {
            let with_flat = (i64::from(incoming_damage) + i64::from(flat)).max(0);
            ((with_flat as f64) * f64::from(pct))
                .round()
                .clamp(0.0, f64::from(u32::MAX)) as u32
        } else {
            incoming_damage
        };
        let (school_abs, mut depleted) = self.consume_school_absorb_like_cpp(school_mask, modified);
        let after_school = modified.saturating_sub(school_abs);
        let (mana_abs, mana_dep) =
            self.consume_mana_shield_like_cpp(school_mask, after_school, current_mana);
        depleted.extend(mana_dep);
        let total_abs = school_abs.saturating_add(mana_abs);
        (modified.saturating_sub(total_abs), total_abs, depleted)
    }

    /// C++ `Unit::SpellDamageBonusTaken` flat term (`SPELL_AURA_MOD_DAMAGE_TAKEN = 14`,
    /// `SpellAuraDefines.h:109`).
    pub fn damage_taken_flat_modifier_like_cpp(&self, school_mask: u32) -> i32 {
        const SPELL_AURA_MOD_DAMAGE_TAKEN: i32 = 14;
        self.total_aura_modifier_by_misc_mask_like_cpp(SPELL_AURA_MOD_DAMAGE_TAKEN, school_mask)
    }

    /// C++ `Unit::SpellDamageBonusTaken` percentage multiplier
    /// (`SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN = 87`, `SpellAuraDefines.h:182`),
    /// clamped non-negative so negative damage reductions cannot heal the victim.
    pub fn damage_taken_percent_multiplier_like_cpp(&self, school_mask: u32) -> f32 {
        const SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN: i32 = 87;
        self.total_aura_multiplier_by_misc_mask_like_cpp(
            SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
            school_mask,
        )
        .max(0.0)
    }

    /// C++ `Unit::CalcAbsorbResist` `SPELL_AURA_SCHOOL_ABSORB` (`69`) consumption.
    ///
    /// Consumes matching school absorb shields in registration order, updating each
    /// shield's remaining capacity in `applied_aura_amounts` and automatically
    /// unapplying depleted shields (`AURA_REMOVE_BY_ENEMY_SPELL = 1`).
    /// Returns `(total_absorbed, depleted_auras)`.
    pub fn consume_school_absorb_like_cpp(
        &mut self,
        school_mask: u32,
        incoming_damage: u32,
    ) -> (u32, Vec<AppliedAuraRef>) {
        const SPELL_AURA_SCHOOL_ABSORB: i32 = 69;
        if incoming_damage == 0 || school_mask == 0 {
            return (0, Vec::new());
        }
        let candidates: Vec<AppliedAuraRef> = self
            .applied_aura_types
            .get(&SPELL_AURA_SCHOOL_ABSORB)
            .into_iter()
            .flatten()
            .copied()
            .filter(|aura| {
                let misc = self
                    .applied_aura_misc_values
                    .get(aura)
                    .copied()
                    .unwrap_or(0) as u32;
                misc == 0 || (misc & school_mask) != 0
            })
            .collect();

        let mut remaining = incoming_damage;
        let mut total_absorbed = 0u32;
        let mut depleted = Vec::new();

        for aura in candidates {
            if remaining == 0 {
                break;
            }
            let shield_cap = self.applied_aura_amounts.get(&aura).copied().unwrap_or(0);
            if shield_cap <= 0 {
                depleted.push(aura);
                continue;
            }
            let absorb = remaining.min(shield_cap as u32);
            remaining -= absorb;
            total_absorbed = total_absorbed.saturating_add(absorb);
            let next_cap = shield_cap - (absorb as i32);
            if next_cap <= 0 {
                depleted.push(aura);
            } else {
                self.applied_aura_amounts.insert(aura, next_cap);
            }
        }

        for &aura in &depleted {
            self.unapply_aura(aura, 1);
        }
        (total_absorbed, depleted)
    }

    /// C++ `Unit::CalcAbsorbResist` `SPELL_AURA_MANA_SHIELD` (`97`) consumption.
    ///
    /// Absorbs remaining damage 1:1 against `current_mana` up to each matching
    /// shield's remaining capacity, unapplying depleted shields.
    pub fn consume_mana_shield_like_cpp(
        &mut self,
        school_mask: u32,
        incoming_damage: u32,
        current_mana: &mut u32,
    ) -> (u32, Vec<AppliedAuraRef>) {
        const SPELL_AURA_MANA_SHIELD: i32 = 97;
        if incoming_damage == 0 || school_mask == 0 || *current_mana == 0 {
            return (0, Vec::new());
        }
        let candidates: Vec<AppliedAuraRef> = self
            .applied_aura_types
            .get(&SPELL_AURA_MANA_SHIELD)
            .into_iter()
            .flatten()
            .copied()
            .filter(|aura| {
                let misc = self
                    .applied_aura_misc_values
                    .get(aura)
                    .copied()
                    .unwrap_or(0) as u32;
                misc == 0 || (misc & school_mask) != 0
            })
            .collect();

        let mut remaining = incoming_damage;
        let mut total_absorbed = 0u32;
        let mut depleted = Vec::new();

        for aura in candidates {
            if remaining == 0 || *current_mana == 0 {
                break;
            }
            let shield_cap = self.applied_aura_amounts.get(&aura).copied().unwrap_or(0);
            if shield_cap <= 0 {
                depleted.push(aura);
                continue;
            }
            let absorb = remaining.min(shield_cap as u32).min(*current_mana);
            if absorb == 0 {
                break;
            }
            remaining -= absorb;
            *current_mana -= absorb;
            total_absorbed = total_absorbed.saturating_add(absorb);
            let next_cap = shield_cap - (absorb as i32);
            if next_cap <= 0 {
                depleted.push(aura);
            } else {
                self.applied_aura_amounts.insert(aura, next_cap);
            }
        }

        for &aura in &depleted {
            self.unapply_aura(aura, 1);
        }
        (total_absorbed, depleted)
    }

    /// C++ `WorldObject::SpellHitResult` reflect chance (`Object.cpp:2649-2650`):
    /// `GetTotalAuraModifier(SPELL_AURA_REFLECT_SPELLS) +
    ///  GetTotalAuraModifierByMiscMask(SPELL_AURA_REFLECT_SPELLS_SCHOOL, school_mask)`.
    pub fn spell_reflect_chance_like_cpp(&self, school_mask: u32) -> i32 {
        const SPELL_AURA_REFLECT_SPELLS: i32 = 28;
        const SPELL_AURA_REFLECT_SPELLS_SCHOOL: i32 = 74;
        self.total_aura_modifier_like_cpp(SPELL_AURA_REFLECT_SPELLS)
            .saturating_add(self.total_aura_modifier_by_misc_mask_like_cpp(
                SPELL_AURA_REFLECT_SPELLS_SCHOOL,
                school_mask,
            ))
    }

    /// C++ `Unit::HasBreakableByDamageAuraType` requires the requested aura
    /// type and a damage interrupt flag on the same aura application.
    pub fn has_breakable_by_damage_aura_type_like_cpp(&self, aura_type: i32) -> bool {
        let damage_flag = wow_constants::SpellAuraInterruptFlags::DAMAGE.bits();
        self.applied_aura_types
            .get(&aura_type)
            .into_iter()
            .flatten()
            .any(|aura| {
                self.aura_interrupt_flags
                    .get(aura)
                    .is_some_and(|(flags, _)| flags & damage_flag != 0)
            })
    }

    pub fn remove_auras_by_type_like_cpp(&mut self, aura_type: i32) -> Vec<AppliedAuraRef> {
        let removed = self
            .applied_aura_types
            .remove(&aura_type)
            .unwrap_or_default();
        for aura in &removed {
            self.unapply_aura(*aura, 1);
        }
        removed
    }

    /// Bounded representation of C++ `Unit::RemoveAurasDueToSpell`.
    ///
    /// This removes represented applied aura refs matching `spell_id`, optional
    /// caster, and required effect mask. It does not run aura scripts/procs or
    /// packet fanout; callers use `removed_auras` evidence for that later layer.
    pub fn remove_auras_due_to_spell_like_cpp(
        &mut self,
        spell_id: u32,
        caster_guid: ObjectGuid,
        req_eff_mask: u32,
    ) -> Vec<AppliedAuraRef> {
        let removed: Vec<_> = self
            .applied_auras
            .iter()
            .copied()
            .filter(|aura| {
                aura.spell_id == spell_id
                    && (aura.effect_mask & req_eff_mask) == req_eff_mask
                    && (caster_guid.is_empty() || aura.caster_guid == caster_guid)
            })
            .collect();
        for aura in &removed {
            self.unapply_aura(*aura, 1);
            self.remove_owned_by_aura_ref_like_cpp(aura.aura_ref());
        }
        removed
    }

    pub fn set_visible(&mut self, slot: u8, aura: AuraRef) {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        self.remove_aura_cast_provenance_like_cpp(slot);
        self.visible_auras.insert(slot, aura);
        self.visible_aura_applications_like_cpp.remove(&slot);
        self.visible_auras_to_update.insert(slot);
    }

    pub fn set_visible_with_application_like_cpp(
        &mut self,
        slot: u8,
        aura: AuraRef,
        application: VisibleAuraApplicationLikeCpp,
    ) {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        self.remove_aura_cast_provenance_like_cpp(slot);
        self.visible_auras.insert(slot, aura);
        self.visible_aura_applications_like_cpp
            .insert(slot, application);
        self.visible_auras_to_update.insert(slot);
    }

    pub fn clear_visible(&mut self, slot: u8) -> Option<AuraRef> {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        self.remove_aura_cast_provenance_like_cpp(slot);
        self.clear_periodic_ticks_for_slot_like_cpp(slot);
        self.visible_auras_to_update.remove(&slot);
        self.visible_aura_applications_like_cpp.remove(&slot);
        self.visible_auras.remove(&slot)
    }

    pub fn mark_removed(&mut self, aura: AuraRef) {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        self.removed_auras.push(aura);
        self.removed_auras_count = self.removed_auras_count.saturating_add(1);
    }

    pub fn set_aura_death_policy_like_cpp(
        &mut self,
        aura: AuraRef,
        passive: bool,
        death_persistent: bool,
    ) {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        if passive {
            self.passive_auras_like_cpp.insert(aura);
        } else {
            self.passive_auras_like_cpp.remove(&aura);
        }
        if death_persistent {
            self.death_persistent_auras_like_cpp.insert(aura);
        } else {
            self.death_persistent_auras_like_cpp.remove(&aura);
        }
    }

    pub fn remove_all_auras_on_death_like_cpp(
        &mut self,
    ) -> (Vec<AppliedAuraRef>, Vec<OwnedAuraRef>) {
        let removable_applied: Vec<_> = self
            .applied_auras
            .iter()
            .copied()
            .filter(|aura| self.aura_removed_on_death_like_cpp(aura.aura_ref()))
            .collect();
        for aura in &removable_applied {
            self.unapply_aura(*aura, 1);
        }

        let removable_owned: Vec<_> = self
            .owned_auras
            .iter()
            .copied()
            .filter(|aura| self.aura_removed_on_death_like_cpp(aura.aura_ref()))
            .collect();
        for aura in &removable_owned {
            if self.remove_owned(*aura) {
                self.mark_removed(aura.aura_ref());
            }
        }

        (removable_applied, removable_owned)
    }

    pub(super) fn aura_removed_on_death_like_cpp(&self, aura: AuraRef) -> bool {
        !self.passive_auras_like_cpp.contains(&aura)
            && !self.death_persistent_auras_like_cpp.contains(&aura)
    }

    pub fn clear_removed(&mut self) {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        self.removed_auras.clear();
        self.removed_auras_count = 0;
    }

    pub fn removed_count(&self) -> usize {
        self.removed_auras.len()
    }

    pub fn register_applied_aura(
        &mut self,
        aura: AppliedAuraRef,
        aura_state: Option<u8>,
        interrupt_flags: u32,
        interrupt_flags2: u32,
    ) {
        self.add_applied(aura);
        if interrupt_flags != 0 || interrupt_flags2 != 0 {
            if !self.interruptible_auras.contains(&aura) {
                self.interruptible_auras.push(aura);
            }
            self.aura_interrupt_flags
                .insert(aura, (interrupt_flags, interrupt_flags2));
            self.interrupt_flags |= interrupt_flags;
            self.interrupt_flags2 |= interrupt_flags2;
        }
        if let Some(aura_state) = aura_state.filter(|state| *state != AURA_STATE_NONE) {
            self.aura_state_auras
                .entry(aura_state)
                .or_default()
                .push(aura);
            self.modify_aura_state(aura_state, true);
        }
    }

    pub fn unapply_aura(&mut self, aura: AppliedAuraRef, remove_mode_marker: u8) -> bool {
        let previous_aura_states = self
            .aura_state_auras
            .keys()
            .fold(0, |mask, state| mask | (1_u32 << (*state - 1)));
        let removed = self.remove_applied(aura);
        if removed {
            self.mark_removed(aura.aura_ref());
            if remove_mode_marker != 0 {
                self.removed_auras_count = self.removed_auras_count.saturating_add(0);
            }
            self.rebuild_aura_state_mask(previous_aura_states);
        }
        removed
    }

    pub fn has_interrupt_flag(&self, flags: u32) -> bool {
        (self.interrupt_flags & flags) != 0
    }

    pub fn has_interrupt_flag2(&self, flags: u32) -> bool {
        (self.interrupt_flags2 & flags) != 0
    }

    pub fn remove_interruptible_auras(&mut self, flags: u32, flags2: u32) -> Vec<AppliedAuraRef> {
        let removed: Vec<_> = self
            .interruptible_auras
            .iter()
            .copied()
            .filter(|aura| {
                self.aura_interrupt_flags
                    .get(aura)
                    .is_some_and(|(known_flags, known_flags2)| {
                        (flags != 0 && (known_flags & flags) != 0)
                            || (flags2 != 0 && (known_flags2 & flags2) != 0)
                    })
            })
            .collect();
        for aura in &removed {
            self.unapply_aura(*aura, AURA_REMOVE_BY_INTERRUPT_LIKE_CPP);
        }
        removed
    }

    pub fn modify_aura_state(&mut self, flag: u8, apply: bool) {
        if flag == AURA_STATE_NONE {
            return;
        }
        self.invalidate_spell_hit_aura_authority_like_cpp();
        let mask = 1 << (flag - 1);
        if apply {
            self.aura_state_mask |= mask;
        } else {
            self.aura_state_mask &= !mask;
        }
    }

    pub fn has_aura_state(&self, flag: u8) -> bool {
        if flag == AURA_STATE_NONE {
            return false;
        }
        (self.aura_state_mask & (1 << (flag - 1))) != 0
    }

    pub fn clear_all_reactives_like_cpp(&mut self) {
        self.modify_aura_state(AURA_STATE_DEFENSIVE, false);
        self.modify_aura_state(AURA_STATE_DEFENSIVE_2, false);
    }

    pub fn build_aura_state_update_for_target(&self, target: ObjectGuid) -> u32 {
        let mut aura_states = self.aura_state_mask & !PER_CASTER_AURA_STATE_MASK;
        for (state, auras) in &self.aura_state_auras {
            let mask = 1 << (*state - 1);
            if (mask & PER_CASTER_AURA_STATE_MASK) != 0
                && auras.iter().any(|aura| aura.caster_guid == target)
            {
                aura_states |= mask;
            }
        }
        aura_states
    }

    pub(crate) fn aura_state_per_caster_contributions_like_cpp(&self) -> Vec<(ObjectGuid, u32)> {
        let mut contributions = Vec::new();
        for (state, auras) in &self.aura_state_auras {
            let mask = 1_u32 << (*state - 1);
            if mask & PER_CASTER_AURA_STATE_MASK != 0 {
                contributions.extend(auras.iter().map(|aura| (aura.caster_guid, mask)));
            }
        }
        contributions.sort_unstable();
        contributions.dedup();
        contributions
    }

    pub fn can_proc(&self) -> bool {
        self.proc_depth == 0
    }

    pub fn set_cant_proc(&mut self, apply: bool) {
        if apply {
            self.proc_depth = self.proc_depth.saturating_add(1);
        } else {
            self.proc_depth = self.proc_depth.saturating_sub(1);
        }
    }

    pub fn get_diminishing(&self, group: usize, now_ms: u64) -> DiminishingLevel {
        let Some(diminish) = self.diminishing.get(group) else {
            return DiminishingLevel::Level1;
        };
        if diminish.hit_count == DiminishingLevel::Level1 {
            return DiminishingLevel::Level1;
        }
        if diminish.stack == 0
            && now_ms.saturating_sub(diminish.hit_time_ms) > DIMINISHING_RESET_INTERVAL_MS
        {
            return DiminishingLevel::Level1;
        }
        diminish.hit_count
    }

    pub fn incr_diminishing(&mut self, group: usize, max_level: DiminishingLevel, now_ms: u64) {
        if group >= DIMINISHING_MAX {
            return;
        }
        let current = self.get_diminishing(group, now_ms);
        if current < max_level {
            self.diminishing[group].hit_count = next_diminishing_level(current, max_level);
        }
    }

    pub fn apply_diminishing_aura(&mut self, group: usize, apply: bool, now_ms: u64) {
        let Some(diminish) = self.diminishing.get_mut(group) else {
            return;
        };
        if apply {
            diminish.stack = diminish.stack.saturating_add(1);
        } else if diminish.stack > 0 {
            diminish.stack -= 1;
            if diminish.stack == 0 {
                diminish.hit_time_ms = now_ms;
            }
        }
    }

    pub fn clear_diminishings(&mut self) {
        for diminish in &mut self.diminishing {
            diminish.clear();
        }
    }

    pub(super) fn update_interrupt_masks(&mut self) {
        self.interrupt_flags = 0;
        self.interrupt_flags2 = 0;
        for (flags, flags2) in self.aura_interrupt_flags.values() {
            self.interrupt_flags |= *flags;
            self.interrupt_flags2 |= *flags2;
        }
    }

    pub(super) fn rebuild_aura_state_mask(&mut self, previous_aura_states: u32) {
        // Aura removal owns only previously contributed bits. Health/reactive
        // states maintained by Unit::Update must survive unrelated removals.
        self.aura_state_mask &= !previous_aura_states;
        let states: Vec<_> = self.aura_state_auras.keys().copied().collect();
        for state in states {
            self.modify_aura_state(state, true);
        }
    }
}

#[cfg(test)]
mod immunity_and_reflect_tests {
    use super::*;

    #[test]
    fn aura_subsystem_immunity_and_reflect_queries_match_cpp() {
        let mut auras = AuraSubsystem::default();
        let caster = ObjectGuid::EMPTY;

        // School immunity to Fire (0x04) + Frost (0x10)
        let r1 = AppliedAuraRef::new(100, caster, 0, 1);
        auras.register_applied_aura_effect_like_cpp(r1, 39, 0, 0x14);
        assert!(auras.is_immuned_to_damage_school_like_cpp(0x04));
        assert!(auras.is_immuned_to_damage_school_like_cpp(0x14));
        assert!(!auras.is_immuned_to_damage_school_like_cpp(0x02));
        assert!(!auras.is_immuned_to_damage_school_like_cpp(0x16));

        // Dispel immunity to Magic (1)
        let r2 = AppliedAuraRef::new(101, caster, 1, 1);
        auras.register_applied_aura_effect_like_cpp(r2, 41, 0, 1);
        assert!(auras.is_immuned_to_dispel_type_like_cpp(1));
        assert!(!auras.is_immuned_to_dispel_type_like_cpp(2));

        // Mechanic immunity (12 = Stun) + Mechanic mask immunity (bit 6 => mechanic 7 = Root)
        let r3 = AppliedAuraRef::new(102, caster, 2, 1);
        auras.register_applied_aura_effect_like_cpp(r3, 77, 0, 12);
        let r4 = AppliedAuraRef::new(103, caster, 3, 1);
        auras.register_applied_aura_effect_like_cpp(r4, 147, 0, 1 << 6);
        assert!(auras.is_immuned_to_mechanic_like_cpp(12));
        assert!(auras.is_immuned_to_mechanic_like_cpp(7));
        assert!(!auras.is_immuned_to_mechanic_like_cpp(5));

        // Global reflect (10%) + Fire school reflect (90%) => 100% Fire, 10% Shadow
        let r5 = AppliedAuraRef::new(104, caster, 4, 1);
        auras.register_applied_aura_effect_like_cpp(r5, 28, 10, 0);
        let r6 = AppliedAuraRef::new(105, caster, 5, 1);
        auras.register_applied_aura_effect_like_cpp(r6, 74, 90, 0x04);
        assert_eq!(auras.spell_reflect_chance_like_cpp(0x04), 100);
        assert_eq!(auras.spell_reflect_chance_like_cpp(0x20), 10);
    }

    #[test]
    fn damage_taken_modifiers_school_absorb_and_mana_shield_match_cpp() {
        let mut auras = AuraSubsystem::default();
        let caster = ObjectGuid::EMPTY;

        // +25 flat Fire damage taken (14) and +13% Fire/Shadow damage taken (87)
        let flat_ref = AppliedAuraRef::new(201, caster, 0, 1);
        auras.register_applied_aura_effect_like_cpp(flat_ref, 14, 25, 0x04);
        let pct_ref = AppliedAuraRef::new(202, caster, 1, 1);
        auras.register_applied_aura_effect_like_cpp(pct_ref, 87, 13, 0x24);
        assert_eq!(auras.damage_taken_flat_modifier_like_cpp(0x04), 25);
        assert_eq!(auras.damage_taken_flat_modifier_like_cpp(0x10), 0);
        assert!((auras.damage_taken_percent_multiplier_like_cpp(0x04) - 1.13).abs() < 1e-5);

        // School absorb shield of 100 across all schools (0x7F): hit for 60 leaves 40, next hit for 90 depletes.
        let pws = AppliedAuraRef::new(17, caster, 2, 1);
        auras.register_applied_aura_effect_like_cpp(pws, 69, 100, 0x7F);
        let (abs1, dep1) = auras.consume_school_absorb_like_cpp(0x04, 60);
        assert_eq!(abs1, 60);
        assert!(dep1.is_empty());
        let (abs2, dep2) = auras.consume_school_absorb_like_cpp(0x04, 90);
        assert_eq!(abs2, 40);
        assert_eq!(dep2, vec![pws]);
        assert!(!auras.has_aura_spell_like_cpp(17));

        // Mana shield of 120 with only 50 mana available absorbs 50, drains mana to 0, keeps remaining 70 capacity.
        let ms = AppliedAuraRef::new(1463, caster, 3, 1);
        auras.register_applied_aura_effect_like_cpp(ms, 97, 120, 0x7F);
        let mut mana = 50u32;
        let (mabs, mdep) = auras.consume_mana_shield_like_cpp(0x01, 80, &mut mana);
        assert_eq!(mabs, 50);
        assert_eq!(mana, 0);
        assert!(mdep.is_empty());
        assert!(auras.has_aura_spell_like_cpp(1463));

        // Healing taken multiplier: Mortal Strike (-50% on 118) * Guardian Spirit (+40% on 283) => 0.70
        let ms_debuff = AppliedAuraRef::new(12294, caster, 4, 1);
        auras.register_applied_aura_effect_like_cpp(ms_debuff, 118, -50, 0);
        let gs_buff = AppliedAuraRef::new(47788, caster, 5, 1);
        auras.register_applied_aura_effect_like_cpp(gs_buff, 283, 40, 0);
        assert!((auras.healing_taken_multiplier_like_cpp() - 0.70).abs() < 1e-5);

        // Unified incoming mitigation + absorb pipeline on remaining Mana Shield (70) with 100 mana
        let mut mana2 = 100u32;
        let (final_dmg, abs_total, dep_all) =
            auras.apply_incoming_damage_mitigation_and_absorbs_like_cpp(0x04, 100, &mut mana2);
        // (100 + 25) * 1.13 = 141.25 -> 141; remaining 70 mana shield absorbs 70 -> final 71, mana 30
        assert_eq!(abs_total, 70);
        assert_eq!(final_dmg, 71);
        assert_eq!(mana2, 30);
        assert_eq!(dep_all, vec![ms]);
    }
}
