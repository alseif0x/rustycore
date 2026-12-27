// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Complete C++ 3.4.3 `AuraEffect::HandleAuraModShapeshift` (`SpellAuraEffects.cpp:1792-1933`),
//! `Unit::RemoveAurasByShapeShift` (`Unit.cpp:4169-4182`), Polymorph break, mutual exclusion,
//! `SpellAuraInterruptFlags::Shapeshifting` (`0x8000`) removal, Warrior/Druid rage & energy
//! handling, Druid Dash speed recalculation, and `Player::InitDataForForm` (`Player.cpp:22076-22098`).

use wow_constants::{PowerType, SpellAuraInterruptFlags};
use wow_core::urand_like_cpp;
use wow_data::spell::{aura_types, shapeshift_form_flags};
use wow_world_spell::RepresentedShapeshiftMutationLikeCpp;

use super::AuraRemovalCxLikeCpp;

const CLASS_DRUID_LIKE_CPP: u8 = 11;
const MECHANIC_ROOT_LIKE_CPP: u32 = 7;
const MECHANIC_SNARE_LIKE_CPP: u32 = 11;
const MECHANIC_POLYMORPH_LIKE_CPP: u32 = 17;
const SPELL_FAMILY_ROGUE_LIKE_CPP: u8 = 8;

const FORM_CAT_LIKE_CPP: u32 = 1;
const FORM_TREE_OF_LIFE_LIKE_CPP: u32 = 2;
const FORM_TRAVEL_LIKE_CPP: u32 = 3;
const FORM_AQUATIC_LIKE_CPP: u32 = 4;
const FORM_BEAR_LIKE_CPP: u32 = 5;
const FORM_DIRE_BEAR_LIKE_CPP: u32 = 8;
const FORM_BATTLE_STANCE_LIKE_CPP: u32 = 17;
const FORM_DEFENSIVE_STANCE_LIKE_CPP: u32 = 18;
const FORM_BERSERKER_STANCE_LIKE_CPP: u32 = 19;
const FORM_FLIGHT_EPIC_LIKE_CPP: u32 = 27;
const FORM_FLIGHT_LIKE_CPP: u32 = 29;
const FORM_MOONKIN_LIKE_CPP: u32 = 31;

/// C++ `SpellAuraEffects.cpp:1808-1829` + WotLK `FORM_DIRE_BEAR_FORM` (`8`).
const fn is_druid_shift_breaking_form_like_cpp(form_id: u32) -> bool {
    matches!(
        form_id,
        FORM_CAT_LIKE_CPP
            | FORM_TREE_OF_LIFE_LIKE_CPP
            | FORM_TRAVEL_LIKE_CPP
            | FORM_AQUATIC_LIKE_CPP
            | FORM_BEAR_LIKE_CPP
            | FORM_DIRE_BEAR_LIKE_CPP
            | FORM_FLIGHT_EPIC_LIKE_CPP
            | FORM_FLIGHT_LIKE_CPP
            | FORM_MOONKIN_LIKE_CPP
    )
}

const fn is_warrior_stance_form_like_cpp(form_id: u32) -> bool {
    matches!(
        form_id,
        FORM_BATTLE_STANCE_LIKE_CPP
            | FORM_DEFENSIVE_STANCE_LIKE_CPP
            | FORM_BERSERKER_STANCE_LIKE_CPP
    )
}

/// C++ `SPELL_ATTR0_CU_AURA_CC` (`SpellMgr.cpp:3012-3024, 3233`):
/// CC auras excluded from `Unit::RemoveAurasByShapeShift` (`Unit.cpp:4175`).
fn spell_has_cu_aura_cc_like_cpp(spell_id: i32, effects: &[wow_data::SpellEffectInfo]) -> bool {
    if spell_id == 5_729 {
        return true; // Stoneclaw Totem
    }
    effects.iter().any(|eff| {
        matches!(
            eff.effect_aura,
            aura_types::SPELL_AURA_MOD_POSSESS
                | aura_types::SPELL_AURA_MOD_CONFUSE
                | aura_types::SPELL_AURA_MOD_CHARM
                | aura_types::SPELL_AURA_AOE_CHARM
                | aura_types::SPELL_AURA_MOD_FEAR
                | aura_types::SPELL_AURA_MOD_STUN
        )
    })
}

impl AuraRemovalCxLikeCpp<'_> {
    /// Pre-apply phase of C++ `AuraEffect::HandleAuraModShapeshift` (`SpellAuraEffects.cpp:1807-1833`):
    /// 1. For Druid forms, breaks snares/roots (`Unit::RemoveAurasByShapeShift`) and Polymorph.
    /// 2. Enforces mutual exclusion by removing any other active `SPELL_AURA_MOD_SHAPESHIFT` aura
    ///    (preserving Rogue Stealth + Shadow Dance coexistence).
    pub(super) fn prepare_shapeshift_apply_like_cpp(&mut self, new_spell_id: i32, form_id: u32) {
        if form_id == 0 {
            return;
        }
        if is_druid_shift_breaking_form_like_cpp(form_id) {
            self.remove_auras_by_shapeshift_like_cpp();
            self.remove_polymorph_transform_on_shapeshift_like_cpp();
        }
        let is_rogue_spell = u32::try_from(new_spell_id)
            .ok()
            .and_then(|id| {
                self.spell_class_options_store
                    .and_then(|s| s.entry_for_spell_like_cpp(id))
            })
            .is_some_and(|opts| opts.spell_class_set == SPELL_FAMILY_ROGUE_LIKE_CPP);
        if is_rogue_spell {
            return;
        }
        let Some(spell_store) = self.spell_store.cloned() else {
            return;
        };
        let other_slots: Vec<u8> = self
            .player
            .visible_auras_snapshot_like_cpp()
            .unwrap_or_default()
            .values()
            .filter(|aura| {
                aura.spell_id != new_spell_id
                    && spell_store
                        .get(aura.spell_id)
                        .and_then(wow_world_spell::shapeshift_form_of_spell_like_cpp)
                        .is_some_and(|f| f != 0)
            })
            .map(|aura| aura.slot)
            .collect();
        for slot in other_slots {
            let _ = self.remove_aura_like_cpp(slot);
        }
    }

    /// C++ `Unit::RemoveAurasByShapeShift` (`Unit.cpp:4169-4182`):
    /// strips active auras carrying `MECHANIC_SNARE` (`11`) or `MECHANIC_ROOT` (`7`)
    /// unless flagged `SPELL_ATTR0_CU_AURA_CC`.
    pub(super) fn remove_auras_by_shapeshift_like_cpp(&mut self) -> usize {
        let Some(spell_store) = self.spell_store.cloned() else {
            return 0;
        };
        let mechanic_mask: u64 =
            (1u64 << MECHANIC_SNARE_LIKE_CPP) | (1u64 << MECHANIC_ROOT_LIKE_CPP);
        let slots: Vec<u8> = self
            .player
            .visible_auras_snapshot_like_cpp()
            .unwrap_or_default()
            .values()
            .filter(|aura| {
                let effects = spell_store
                    .effects_for_difficulty_like_cpp(
                        aura.spell_id,
                        aura.difficulty_id,
                        self.difficulty_store,
                    )
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        spell_store
                            .get(aura.spell_id)
                            .map(wow_data::SpellInfo::effects)
                    });
                let Some(effects) = effects else {
                    return false;
                };
                if spell_has_cu_aura_cc_like_cpp(aura.spell_id, effects) {
                    return false;
                }
                effects.iter().any(|eff| {
                    u32::try_from(eff.effect_mechanic)
                        .ok()
                        .is_some_and(|m| m < 64 && ((1u64 << m) & mechanic_mask) != 0)
                })
            })
            .map(|aura| aura.slot)
            .collect();
        let mut removed = 0;
        for slot in slots {
            if self.remove_aura_like_cpp(slot).is_ok() {
                removed += 1;
            }
        }
        removed
    }

    /// C++ `SpellAuraEffects.cpp:1823-1824`:
    /// `if (target->IsPolymorphed()) target->RemoveAurasDueToSpell(target->GetTransformSpell());`
    fn remove_polymorph_transform_on_shapeshift_like_cpp(&mut self) {
        let Some(spell_store) = self.spell_store.cloned() else {
            return;
        };
        let transform_spell = self
            .player
            .aura_subsystem_snapshot_like_cpp()
            .map_or(0, |a| a.transform_spell_like_cpp());
        let poly_bit = 1u64 << MECHANIC_POLYMORPH_LIKE_CPP;
        let slots: Vec<u8> = self
            .player
            .visible_auras_snapshot_like_cpp()
            .unwrap_or_default()
            .values()
            .filter(|aura| {
                let is_transform_match = transform_spell != 0 && aura.spell_id == transform_spell;
                let effects = spell_store
                    .effects_for_difficulty_like_cpp(
                        aura.spell_id,
                        aura.difficulty_id,
                        self.difficulty_store,
                    )
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        spell_store
                            .get(aura.spell_id)
                            .map(wow_data::SpellInfo::effects)
                    });
                let has_poly_mech = effects.is_some_and(|list| {
                    list.iter().any(|eff| {
                        u32::try_from(eff.effect_mechanic)
                            .ok()
                            .is_some_and(|m| m < 64 && ((1u64 << m) & poly_bit) != 0)
                    })
                });
                let is_negative_transform = (aura.aura_flags & 0x0010 != 0
                    || spell_store
                        .get(aura.spell_id)
                        .is_some_and(|i| !wow_data::represented_spell_is_positive_like_cpp(i)))
                    && effects.is_some_and(|list| {
                        list.iter()
                            .any(|eff| eff.effect_aura == aura_types::SPELL_AURA_TRANSFORM)
                    });
                (is_transform_match && (has_poly_mech || is_negative_transform)) || has_poly_mech
            })
            .map(|aura| aura.slot)
            .collect();
        for slot in slots {
            let _ = self.remove_aura_like_cpp(slot);
        }
    }

    /// C++ `SpellAuraEffects.cpp:1851-1852`:
    /// remove auras carrying `SpellAuraInterruptFlags::Shapeshifting` (`0x8000`) when
    /// entering a non-Stance shapeshift form.
    fn remove_shapeshifting_interrupted_auras_like_cpp(
        &mut self,
        form_id: u32,
        except_spell_id: i32,
    ) {
        let is_stance = self
            .form_store
            .and_then(|s| s.get(form_id))
            .is_some_and(|entry| entry.flags & shapeshift_form_flags::STANCE != 0);
        if is_stance {
            return;
        }
        let Some(spell_store) = self.spell_store.cloned() else {
            return;
        };
        let mask = SpellAuraInterruptFlags::SHAPESHIFTING.bits();
        let slots: Vec<u8> = self
            .player
            .visible_auras_snapshot_like_cpp()
            .unwrap_or_default()
            .values()
            .filter(|aura| {
                if aura.spell_id == except_spell_id {
                    return false;
                }
                let flags = if aura.aura_interrupt_flags != 0 {
                    aura.aura_interrupt_flags
                } else {
                    spell_store
                        .aura_interrupt_flags_for_difficulty_like_cpp(
                            aura.spell_id,
                            aura.difficulty_id,
                            self.difficulty_store,
                        )
                        .map_or(0, |f| f[0])
                };
                flags & mask != 0
            })
            .map(|aura| aura.slot)
            .collect();
        for slot in slots {
            let _ = self.remove_aura_like_cpp(slot);
        }
    }

    /// Apply Warrior Stance Mastery / Tactical Mastery rage retention cap on stance exit
    /// and Druid Furor rage/energy handling on Bear/Cat entry.
    fn apply_shapeshift_power_transition_like_cpp(
        &mut self,
        mutation: RepresentedShapeshiftMutationLikeCpp,
    ) {
        match mutation {
            RepresentedShapeshiftMutationLikeCpp::Applied { form_id } => {
                if !matches!(
                    form_id,
                    FORM_CAT_LIKE_CPP | FORM_BEAR_LIKE_CPP | FORM_DIRE_BEAR_LIKE_CPP
                ) {
                    return;
                }
                let furor_chance = self.resolve_druid_furor_pct_like_cpp();
                let _ = self.player.mutate_owned_player_unit_like_cpp(|unit| {
                    match form_id {
                        FORM_BEAR_LIKE_CPP | FORM_DIRE_BEAR_LIKE_CPP => {
                            let rage = if furor_chance > 0
                                && urand_like_cpp(0, 99) < furor_chance as u32
                            {
                                100 // 10 Rage (`spell 17057`)
                            } else {
                                0
                            };
                            unit.set_power(PowerType::Rage, rage);
                        }
                        FORM_CAT_LIKE_CPP => {
                            let old_energy = unit.get_power(PowerType::Energy).max(0);
                            let kept = old_energy.min(furor_chance);
                            unit.set_power(PowerType::Energy, kept);
                        }
                        _ => {}
                    }
                });
            }
            RepresentedShapeshiftMutationLikeCpp::Removed { removed_form, .. } => {
                if !is_warrior_stance_form_like_cpp(removed_form) {
                    return;
                }
                let retained_rage = self.resolve_warrior_stance_rage_cap_like_cpp();
                let _ = self.player.mutate_owned_player_unit_like_cpp(|unit| {
                    let cur = unit.get_power(PowerType::Rage).max(0);
                    if cur > retained_rage {
                        unit.set_power(PowerType::Rage, retained_rage);
                    }
                });
            }
        }
    }

    /// Resolve Druid *Furor* (`17056`/`17058`/`17059`/`17060`/`17061`) chance/energy amount (`0..=100`).
    fn resolve_druid_furor_pct_like_cpp(&self) -> i32 {
        const FUROR_RANKS: &[(i32, i32)] = &[
            (17_056, 20),
            (17_058, 40),
            (17_059, 60),
            (17_060, 80),
            (17_061, 100),
        ];
        let mut best = 0_i32;
        if let Some(auras) = self.player.visible_auras_snapshot_like_cpp() {
            for aura in auras.values() {
                if let Some(&(_, default_pct)) =
                    FUROR_RANKS.iter().find(|&&(id, _)| id == aura.spell_id)
                {
                    let amt = self
                        .spell_store
                        .and_then(|s| s.get(aura.spell_id))
                        .and_then(|i| i.effects().first())
                        .map(|e| e.calc_value_no_caster_like_cpp())
                        .filter(|&v| v > 0)
                        .unwrap_or(default_pct);
                    best = best.max(amt);
                }
            }
        }
        best.clamp(0, 100)
    }

    /// Resolve Warrior *Stance Mastery* (`12678`: 10 Rage = `100`) + *Tactical Mastery*
    /// (`12295`/`12676`/`12677`: +5/+10/+15 Rage = `50`/`100`/`150`) retention cap.
    fn resolve_warrior_stance_rage_cap_like_cpp(&self) -> i32 {
        const STANCE_MASTERY: i32 = 12_678;
        const TACTICAL_MASTERY: &[(i32, i32)] = &[(12_295, 5), (12_676, 10), (12_677, 15)];
        let known = self.spell.known_spell_ids_for_aura_with_access_like_cpp(
            &self.player.spell_acquisition_access_like_cpp(),
            self.consumer_test,
        );
        let auras = self
            .player
            .visible_auras_snapshot_like_cpp()
            .unwrap_or_default();
        let has_spell = |id: i32| known.contains(&id) || auras.values().any(|a| a.spell_id == id);
        let mut rage_points = 0_i32;
        if has_spell(STANCE_MASTERY) {
            rage_points += 10;
        }
        let mut tactical_best = 0_i32;
        for &(sid, default_pts) in TACTICAL_MASTERY {
            if has_spell(sid) {
                let pts = self
                    .spell_store
                    .and_then(|s| s.get(sid))
                    .and_then(|i| i.effects().first())
                    .map(|e| e.calc_value_no_caster_like_cpp())
                    .filter(|&v| v > 0)
                    .unwrap_or(default_pts);
                tactical_best = tactical_best.max(pts);
            }
        }
        rage_points += tactical_best;
        rage_points.saturating_mul(10)
    }

    pub fn sync_shapeshift_form_like_cpp(
        &mut self,
        mutation: RepresentedShapeshiftMutationLikeCpp,
        mutated_spell_id: i32,
    ) {
        let attack_time_synced = self.apply_shapeshift_base_attack_time_like_cpp();
        match mutation {
            RepresentedShapeshiftMutationLikeCpp::Applied { form_id } => {
                self.remove_shapeshifting_interrupted_auras_like_cpp(form_id, mutated_spell_id);
                if attack_time_synced {
                    self.apply_shapeshift_boosts_like_cpp(form_id);
                }
            }
            RepresentedShapeshiftMutationLikeCpp::Removed {
                removed_form,
                new_form,
            } => {
                if new_form == 0 && self.is_druid_class_like_cpp() {
                    // C++ `SpellAuraEffects.cpp:1861-1865`: Druid shifting out breaks snares/roots.
                    self.remove_auras_by_shapeshift_like_cpp();
                }
                if attack_time_synced {
                    self.remove_shapeshift_boosts_like_cpp(removed_form, new_form);
                }
            }
        }
        self.apply_shapeshift_power_transition_like_cpp(mutation);
        self.sync_display_power_like_cpp();
        self.sync_shapeshift_display_and_collision_like_cpp(mutation, mutated_spell_id);
        if self.is_druid_class_like_cpp() {
            // C++ `SpellAuraEffects.cpp:1900-1904`: recalc Druid Dash / speed modifiers on form change.
            self.mount
                .recompute_represented_run_speed_rate_like_cpp(&self.player);
        }
        if !attack_time_synced {
            return;
        }
        self.refresh_item_effects_at_form_change_like_cpp();
        let player = self.stats.reborrow_like_cpp(
            &self.player,
            #[cfg(any(test, feature = "test-fixtures"))]
            &*self.shapeshift_form,
        );
        let mut stats = wow_world_inventory::CharacterStatsApplicationCxLikeCpp::new(
            player,
            &*self.inventory,
            self.player.packet_publication_like_cpp(),
        );
        let _ = stats.send_stat_update_like_cpp();
    }

    fn is_druid_class_like_cpp(&self) -> bool {
        self.player.player_class_like_cpp(
            #[cfg(any(test, feature = "test-fixtures"))]
            self.player_class,
        ) == CLASS_DRUID_LIKE_CPP
    }

    pub(super) fn apply_shapeshift_base_attack_time_like_cpp(&mut self) -> bool {
        let stats = self.stats.reborrow_like_cpp(
            &self.player,
            #[cfg(any(test, feature = "test-fixtures"))]
            &*self.shapeshift_form,
        );
        self.inventory
            .apply_represented_shapeshift_base_attack_time_with_access_like_cpp(&stats)
    }

    fn apply_owned_aura_spell_like_cpp(&mut self, spell_id: i32) -> bool {
        let Some(player_guid) = self.player.player_guid_like_cpp() else {
            return false;
        };
        let Some(spell_info) = self.spell_store.and_then(|s| s.get(spell_id)).cloned() else {
            return false;
        };
        let effect_mask = wow_world_spell::unit_owned_apply_aura_effect_mask_like_cpp(&spell_info);
        if effect_mask == 0 {
            return false;
        }
        self.apply_aura_with_effect_mask_like_cpp(
            spell_id,
            player_guid,
            0,
            wow_world_core::session::AFLAG_NOCASTER_LIKE_CPP | 0x0000_0100 | 0x0000_0200,
            effect_mask,
        )
        .is_ok()
    }

    pub fn apply_shapeshift_boosts_like_cpp(&mut self, form_id: u32) -> usize {
        let boost_ids = self
            .spell
            .represented_shapeshift_boost_spell_ids_with_access_like_cpp(&self.player, form_id);
        let mut applied = 0usize;
        for spell_id in &boost_ids {
            if self.apply_owned_aura_spell_like_cpp(*spell_id) {
                applied += 1;
            }
        }
        let Some(spell_store) = self.spell_store.cloned() else {
            return applied;
        };
        let Some(stance_mask) = form_id
            .checked_sub(1)
            .and_then(|shift| 1_u64.checked_shl(shift))
        else {
            return applied;
        };
        for spell_id in self
            .spell
            .known_spell_ids_for_aura_with_access_like_cpp(
                &self.player.spell_acquisition_access_like_cpp(),
                self.consumer_test,
            )
            .to_vec()
        {
            if spell_id <= 0
                || boost_ids.contains(&spell_id)
                || self.player.player_has_visible_aura_spell_like_cpp(spell_id) == Some(true)
            {
                continue;
            }
            let (stances, _) = spell_store.shapeshift_masks_like_cpp(spell_id);
            if stances == 0 || stances & stance_mask == 0 {
                continue;
            }
            if !spell_store.is_passive_like_cpp(spell_id)
                && !self.player.spell_has_attribute_like_cpp(
                    self.spell_store.map(|s| s.as_ref()),
                    self.difficulty_store,
                    spell_id,
                    0,
                    wow_data::spell::attributes::SPELL_ATTR0_DO_NOT_DISPLAY_SPELLBOOK_AURA_ICON_COMBAT_LOG,
                )
            {
                continue;
            }
            if self.apply_owned_aura_spell_like_cpp(spell_id) {
                applied += 1;
            }
        }
        applied
    }

    fn remove_owned_aura_spell_like_cpp(&mut self, spell_id: i32) -> usize {
        let Some(player_guid) = self.player.player_guid_like_cpp() else {
            return 0;
        };
        let slots: Vec<u8> = self
            .player
            .visible_auras_snapshot_like_cpp()
            .unwrap_or_default()
            .values()
            .filter(|aura| aura.spell_id == spell_id && aura.caster_guid == player_guid)
            .map(|aura| aura.slot)
            .collect();
        let mut removed = 0usize;
        for slot in slots {
            if self.remove_aura_like_cpp(slot).is_ok() {
                removed += 1;
            }
        }
        removed
    }

    pub fn remove_shapeshift_boosts_like_cpp(&mut self, removed_form: u32, new_form: u32) -> usize {
        let mut removed = 0usize;
        for spell_id in self
            .spell
            .represented_shapeshift_boost_spell_ids_with_access_like_cpp(&self.player, removed_form)
        {
            removed += self.remove_owned_aura_spell_like_cpp(spell_id);
        }
        let Some(player_guid) = self.player.player_guid_like_cpp() else {
            return removed;
        };
        let Some(spell_store) = self.spell_store.cloned() else {
            return removed;
        };
        let new_stance = new_form
            .checked_sub(1)
            .and_then(|shift| 1_u64.checked_shl(shift))
            .unwrap_or(0);
        let slots: Vec<u8> = self
            .player
            .visible_auras_snapshot_like_cpp()
            .unwrap_or_default()
            .values()
            .filter(|aura| aura.caster_guid == player_guid)
            .filter(|aura| {
                let (stances, _) = spell_store.shapeshift_masks_like_cpp(aura.spell_id);
                stances != 0
                    && !self.player.spell_has_attribute_like_cpp(
                        self.spell_store.map(|s| s.as_ref()),
                        self.difficulty_store,
                        aura.spell_id,
                        2,
                        wow_data::spell::attributes::SPELL_ATTR2_ALLOW_WHILE_NOT_SHAPESHIFTED_CASTER_FORM,
                    )
                    && !self.player.spell_has_attribute_like_cpp(
                        self.spell_store.map(|s| s.as_ref()),
                        self.difficulty_store,
                        aura.spell_id,
                        0,
                        wow_data::spell::attributes::SPELL_ATTR0_NOT_SHAPESHIFTED,
                    )
                    && stances & new_stance == 0
            })
            .map(|aura| aura.slot)
            .collect();
        for slot in slots {
            if self.remove_aura_like_cpp(slot).is_ok() {
                removed += 1;
            }
        }
        removed
    }

    pub(super) fn shapeshift_ownership_phase_like_cpp(
        &mut self,
        spell_id: i32,
    ) -> Option<RepresentedShapeshiftMutationLikeCpp> {
        self.spell
            .sync_shapeshift_form_ownership_with_access_like_cpp(
                &self.player,
                self.spell_store,
                spell_id,
                self.consumer_test,
                #[cfg(any(test, feature = "test-fixtures"))]
                &mut *self.shapeshift_form,
            )
    }

    pub(super) fn display_power_phase_like_cpp(&mut self, spell_id: i32) {
        if self
            .spell
            .represented_spell_has_power_display_effect_with_store_like_cpp(
                self.spell_store.map(|store| store.as_ref()),
                spell_id,
            )
        {
            self.sync_display_power_like_cpp();
        }
    }

    fn sync_display_power_like_cpp(&mut self) -> bool {
        self.spell.sync_display_power_with_access_like_cpp(
            &self.player,
            self.classes_store,
            self.spell_store.map(|store| store.as_ref()),
            #[cfg(any(test, feature = "test-fixtures"))]
            self.player_class,
        )
    }
}
