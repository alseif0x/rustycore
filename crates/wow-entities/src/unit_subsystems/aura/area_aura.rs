// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical `UnitAura` area-aura ownership state (`SpellAuras.cpp:619-735, 2493-2601`).
//!
//! Tracks live `SPELL_EFFECT_APPLY_AREA_AURA_{PARTY,RAID,PET,FRIEND,ENEMY,OWNER,SUMMONS,PARTY_NONRANDOM}`
//! and `SPELL_EFFECT_APPLY_AURA_ON_PET` auras directly on the owning canonical `Unit`'s
//! [`AuraSubsystem`] (players, creatures, raid bosses, pets, and totems).

use wow_core::ObjectGuid;

use super::AuraSubsystem;

/// C++ `UPDATE_TARGET_MAP_INTERVAL` (`SpellAuraDefines.h` / `SpellAuras.cpp:624`):
/// periodic `Aura::UpdateTargetMap` target reconciliation cadence (500 ms).
pub const UPDATE_TARGET_MAP_INTERVAL_MS_LIKE_CPP: u32 = 500;

/// One effect row inside an active [`OwnedUnitAreaAuraLikeCpp`].
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedUnitAreaAuraEffectLikeCpp {
    pub effect_index: u32,
    pub effect_type: u32,
    pub aura_type: i32,
    pub amount: i32,
    pub misc_value_1: i32,
    pub radius: f32,
}

/// Canonical owner-side state of a live C++ `UnitAura` carrying one or more
/// area-aura effects (`UnitAura::FillTargetMap` / `Aura::UpdateTargetMap`).
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedUnitAreaAuraLikeCpp {
    pub spell_id: i32,
    pub difficulty_id: u8,
    pub caster_guid: ObjectGuid,
    pub cast_id: ObjectGuid,
    pub spell_visual_id: u32,
    /// Total aura duration in ms (`-1` for permanent/passive area auras).
    pub duration_ms: i32,
    /// Remaining aura duration in ms (`None` when permanent).
    pub remaining_ms: Option<i32>,
    /// Countdown until the next `Aura::UpdateTargetMap` pass (reset to `500ms`).
    pub update_target_map_timer_ms: u32,
    /// Whether `SPELL_ATTR7_DISABLE_AURA_WHILE_DEAD` suppresses targets while dead.
    pub disable_while_dead: bool,
    /// Whether the aura persists through owner death (`SPELL_ATTR0_ALLOW_WHILE_DEAD` /
    /// Paladin auras / passive boss auras).
    pub death_persistent: bool,
    /// Active area-aura effect descriptors resolved from DB2 on cast/apply.
    pub effects: Vec<OwnedUnitAreaAuraEffectLikeCpp>,
    /// Currently applied targets and their applied effect mask (`Aura::m_applications`).
    pub applied_targets: Vec<(ObjectGuid, u32)>,
}

impl OwnedUnitAreaAuraLikeCpp {
    /// Combined bitmask of all area-aura effect indices carried by this aura.
    #[must_use]
    pub fn combined_effect_mask(&self) -> u32 {
        self.effects.iter().fold(0u32, |mask, eff| {
            1u32.checked_shl(eff.effect_index)
                .map_or(mask, |bit| mask | bit)
        })
    }
}

impl AuraSubsystem {
    /// Read all live owned unit area auras (`UnitAura` with area-aura effects).
    #[must_use]
    pub fn owned_unit_area_auras_like_cpp(&self) -> &[OwnedUnitAreaAuraLikeCpp] {
        &self.owned_unit_area_auras_like_cpp
    }

    /// Mutably access live owned unit area auras.
    pub fn owned_unit_area_auras_mut_like_cpp(&mut self) -> &mut Vec<OwnedUnitAreaAuraLikeCpp> {
        &mut self.owned_unit_area_auras_like_cpp
    }

    /// Insert or refresh a canonical owned unit area aura keyed by `(spell_id, caster_guid)`.
    /// Returns any replaced record so callers can strip orphaned targets if needed.
    pub fn register_owned_unit_area_aura_like_cpp(
        &mut self,
        mut aura: OwnedUnitAreaAuraLikeCpp,
    ) -> Option<OwnedUnitAreaAuraLikeCpp> {
        if let Some(pos) = self
            .owned_unit_area_auras_like_cpp
            .iter()
            .position(|existing| {
                existing.spell_id == aura.spell_id && existing.caster_guid == aura.caster_guid
            })
        {
            let previous = self.owned_unit_area_auras_like_cpp.remove(pos);
            aura.applied_targets = previous.applied_targets.clone();
            self.owned_unit_area_auras_like_cpp.push(aura);
            return Some(previous);
        }
        self.owned_unit_area_auras_like_cpp.push(aura);
        None
    }

    /// Remove and return the owned unit area aura matching `(spell_id, caster_guid)`.
    pub fn take_owned_unit_area_aura_like_cpp(
        &mut self,
        spell_id: i32,
        caster_guid: ObjectGuid,
    ) -> Option<OwnedUnitAreaAuraLikeCpp> {
        let pos = self
            .owned_unit_area_auras_like_cpp
            .iter()
            .position(|a| a.spell_id == spell_id && a.caster_guid == caster_guid)?;
        Some(self.owned_unit_area_auras_like_cpp.remove(pos))
    }

    /// Remove and return all owned unit area auras (used on despawn/transfer/logout).
    pub fn take_all_owned_unit_area_auras_like_cpp(&mut self) -> Vec<OwnedUnitAreaAuraLikeCpp> {
        std::mem::take(&mut self.owned_unit_area_auras_like_cpp)
    }
}
