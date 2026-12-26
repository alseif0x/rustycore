// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical WotLK 3.4.3 Death Knight 6-slot typed rune state (`Player::m_runes`).
//!
//! C++ anchors: AzerothCore `Player.h:385-415`, `Player.cpp:13678-13796`,
//! `Spell.cpp:5411-5532`, `SpellEffects.cpp:5793-5864`; TrinityCore 3.4.3
//! `Player.cpp:1618-1638, 17810-17822, 25537-25635`, `Spell.cpp:4836-4852`,
//! `Object.cpp:740-752`.
//!
//! Placed as a sibling of `player/` (matching `player_duel.rs` / `player_scene.rs`)
//! so `Player` remains the single canonical owner of `dk_runes` while keeping
//! `crates/wow-entities/src/player/mod.rs` inside its audited hotspot LOC ceiling.

use wow_constants::PowerType;

use crate::Player;

const CLASS_DEATH_KNIGHT_LIKE_CPP: u8 = 6;

/// WotLK Death Knight rune slot count (`Player.h:385`: `MAX_RUNES = 6`).
pub const MAX_RUNES_LIKE_CPP: usize = 6;
/// WotLK base rune recharge duration in ms (`RUNE_BASE_COOLDOWN = 10000`).
pub const RUNE_BASE_COOLDOWN_MS_LIKE_CPP: u32 = 10_000;
/// WotLK rune cooldown when a rune-spending ability misses (`RUNE_MISS_COOLDOWN = 1500`).
pub const RUNE_MISS_COOLDOWN_MS_LIKE_CPP: u32 = 1_500;
/// Bitmask with all 6 WotLK Death Knight rune slots ready (`0x3F`).
pub const RUNE_ALL_READY_MASK_LIKE_CPP: u8 = (1_u8 << MAX_RUNES_LIKE_CPP) - 1;

/// C++ `RuneType` (`Player.h:394-400`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum RuneTypeLikeCpp {
    Blood = 0,
    Unholy = 1,
    Frost = 2,
    Death = 3,
}

impl RuneTypeLikeCpp {
    #[must_use]
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Blood),
            1 => Some(Self::Unholy),
            2 => Some(Self::Frost),
            3 => Some(Self::Death),
            _ => None,
        }
    }

    #[must_use]
    pub const fn from_i32(raw: i32) -> Option<Self> {
        match raw {
            0 => Some(Self::Blood),
            1 => Some(Self::Unholy),
            2 => Some(Self::Frost),
            3 => Some(Self::Death),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self as u32
    }

    const fn base_index(self) -> Option<usize> {
        match self {
            Self::Blood => Some(0),
            Self::Unholy => Some(1),
            Self::Frost => Some(2),
            Self::Death => None,
        }
    }
}

/// Canonical WotLK base rune slot order (`Player.cpp:13755-13763`):
/// `[Blood, Blood, Unholy, Unholy, Frost, Frost]`.
pub const RUNE_BASE_SLOTS_LIKE_CPP: [RuneTypeLikeCpp; MAX_RUNES_LIKE_CPP] = [
    RuneTypeLikeCpp::Blood,
    RuneTypeLikeCpp::Blood,
    RuneTypeLikeCpp::Unholy,
    RuneTypeLikeCpp::Unholy,
    RuneTypeLikeCpp::Frost,
    RuneTypeLikeCpp::Frost,
];

/// State of one Death Knight rune slot (`Player.h::RuneInfo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuneSlotStateLikeCpp {
    pub base_type: RuneTypeLikeCpp,
    pub current_type: RuneTypeLikeCpp,
    pub cooldown_ms: u32,
    pub base_cooldown_ms: u32,
    pub convert_aura_spell_id: Option<i32>,
}

/// Pure entity snapshot matching `3.4.3.54261` `RuneData` (`0x140718f40`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuneDataSnapshotLikeCpp {
    pub start: u8,
    pub count: u8,
    pub cooldowns: Vec<u8>,
}

/// Outcome of a single rune type conversion (`SMSG_CONVERT_RUNE = 0x2C5D`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConvertRuneResultLikeCpp {
    pub slot: u8,
    pub old_type: RuneTypeLikeCpp,
    pub new_type: RuneTypeLikeCpp,
    pub start_mask: u8,
    pub available_mask: u8,
}

/// Outcome of spending runes in `TakeRunePower`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuneSpendResultLikeCpp {
    pub start_mask: u8,
    pub available_mask: u8,
    pub spent_slots: Vec<u8>,
    pub converted_runes: Vec<ConvertRuneResultLikeCpp>,
    pub last_used_rune: Option<RuneTypeLikeCpp>,
}

/// Outcome of activating recharging runes (`SPELL_EFFECT_ACTIVATE_RUNE = 146`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuneActivateResultLikeCpp {
    pub start_mask: u8,
    pub available_mask: u8,
    pub activated_slots: Vec<u8>,
    pub added_runes_mask: u32,
}

/// Canonical 6-slot WotLK Death Knight rune state owned by [`Player`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerDkRuneStateLikeCpp {
    slots: [RuneSlotStateLikeCpp; MAX_RUNES_LIKE_CPP],
    start_mask: u8,
    rune_state: u8,
    last_used_rune: RuneTypeLikeCpp,
}

impl PlayerDkRuneStateLikeCpp {
    /// Initialize all 6 WotLK rune slots (`Player::InitRunes`, `Player.cpp:13765-13787`).
    #[must_use]
    pub fn init_for_death_knight() -> Self {
        let slots = RUNE_BASE_SLOTS_LIKE_CPP.map(|base_type| RuneSlotStateLikeCpp {
            base_type,
            current_type: base_type,
            cooldown_ms: 0,
            base_cooldown_ms: RUNE_BASE_COOLDOWN_MS_LIKE_CPP,
            convert_aura_spell_id: None,
        });
        Self {
            slots,
            start_mask: RUNE_ALL_READY_MASK_LIKE_CPP,
            rune_state: RUNE_ALL_READY_MASK_LIKE_CPP,
            last_used_rune: RuneTypeLikeCpp::Blood,
        }
    }

    #[must_use]
    pub const fn base_rune(&self, idx: usize) -> Option<RuneTypeLikeCpp> {
        if idx < MAX_RUNES_LIKE_CPP {
            Some(self.slots[idx].base_type)
        } else {
            None
        }
    }

    #[must_use]
    pub const fn current_rune(&self, idx: usize) -> Option<RuneTypeLikeCpp> {
        if idx < MAX_RUNES_LIKE_CPP {
            Some(self.slots[idx].current_type)
        } else {
            None
        }
    }

    #[must_use]
    pub const fn cooldown_ms(&self, idx: usize) -> Option<u32> {
        if idx < MAX_RUNES_LIKE_CPP {
            Some(self.slots[idx].cooldown_ms)
        } else {
            None
        }
    }

    #[must_use]
    pub const fn base_cooldown_ms(&self, idx: usize) -> Option<u32> {
        if idx < MAX_RUNES_LIKE_CPP {
            Some(self.slots[idx].base_cooldown_ms)
        } else {
            None
        }
    }

    /// Per-slot `3.4.3.54261` elapsed cooldown wire byte (`0..=255`):
    /// `uint8((baseCd - float(GetRuneCooldown(i))) / baseCd * 255)`
    /// (`Player.cpp:25606`, `Spell.cpp:4849`, `Object.cpp:750`).
    #[must_use]
    pub fn cooldown_wire_byte(&self, idx: usize) -> Option<u8> {
        let slot = self.slots.get(idx)?;
        if slot.cooldown_ms == 0 {
            return Some(255);
        }
        let base_cd = slot.base_cooldown_ms.max(1);
        if slot.cooldown_ms >= base_cd {
            return Some(0);
        }
        let pct = ((base_cd - slot.cooldown_ms) as f32 / base_cd as f32) * 255.0;
        Some(pct.clamp(0.0, 255.0) as u8)
    }

    #[must_use]
    pub const fn start_mask(&self) -> u8 {
        self.start_mask
    }

    #[must_use]
    pub const fn available_mask(&self) -> u8 {
        self.rune_state
    }

    #[must_use]
    pub const fn ready_count(&self) -> i32 {
        self.rune_state.count_ones() as i32
    }

    #[must_use]
    pub const fn last_used_rune(&self) -> RuneTypeLikeCpp {
        self.last_used_rune
    }

    pub fn set_rune_cooldown(
        &mut self,
        idx: usize,
        cooldown_ms: u32,
        base_cooldown_ms: u32,
    ) -> bool {
        let Some(slot) = self.slots.get_mut(idx) else {
            return false;
        };
        slot.cooldown_ms = cooldown_ms;
        slot.base_cooldown_ms = base_cooldown_ms.max(1);
        let bit = 1_u8 << idx;
        if cooldown_ms == 0 {
            self.rune_state |= bit;
        } else {
            self.rune_state &= !bit;
        }
        true
    }

    pub fn set_convert_aura_spell_id(&mut self, idx: usize, spell_id: Option<i32>) -> bool {
        let Some(slot) = self.slots.get_mut(idx) else {
            return false;
        };
        slot.convert_aura_spell_id = spell_id;
        true
    }

    /// WotLK `Spell::CheckRuneCost` (`Spell.cpp:5437-5462`) for typed Blood/Frost/Unholy
    /// rune requirements, optionally allowing `RuneTypeLikeCpp::Death` wildcards.
    #[must_use]
    pub fn check_rune_cost(&self, blood: u8, frost: u8, unholy: u8, death_allowed: bool) -> bool {
        self.check_full_rune_cost(blood, frost, unholy, 0, death_allowed)
    }

    /// Atomic check for typed (`RuneBlood`/`RuneFrost`/`RuneUnholy`) and generic (`Runes`) costs.
    #[must_use]
    pub fn check_full_rune_cost(
        &self,
        blood: u8,
        frost: u8,
        unholy: u8,
        generic: u8,
        death_allowed: bool,
    ) -> bool {
        let mut need = [u32::from(blood), u32::from(unholy), u32::from(frost)];
        let (mut ready_death, mut ready_total) = (0_u32, 0_u32);
        for slot in &self.slots {
            if slot.cooldown_ms != 0 {
                continue;
            }
            ready_total += 1;
            if let Some(i) = slot.current_type.base_index() {
                need[i] = need[i].saturating_sub(1);
            } else {
                ready_death += 1;
            }
        }
        let deficit = need[0] + need[1] + need[2];
        if deficit > 0 && (!death_allowed || ready_death < deficit) {
            return false;
        }
        ready_total >= u32::from(blood) + u32::from(frost) + u32::from(unholy) + u32::from(generic)
    }

    /// WotLK `Spell::TakeRunePower` (`Spell.cpp:5465-5526`). Returns `None` without
    /// mutating state if the rune cost cannot be satisfied.
    pub fn take_rune_power(
        &mut self,
        blood: u8,
        frost: u8,
        unholy: u8,
        convert_to_death_mask: u8,
    ) -> Option<RuneSpendResultLikeCpp> {
        self.take_rune_power_with_options(blood, frost, unholy, 0, true, convert_to_death_mask)
    }

    /// Full `TakeRunePower` supporting generic `PowerType::Runes` count and miss cooldown
    /// (`RUNE_MISS_COOLDOWN_MS_LIKE_CPP = 1500`, keeping Death Rune type on miss).
    pub fn take_rune_power_with_options(
        &mut self,
        blood: u8,
        frost: u8,
        unholy: u8,
        generic: u8,
        did_hit: bool,
        convert_to_death_mask: u8,
    ) -> Option<RuneSpendResultLikeCpp> {
        if !self.check_full_rune_cost(blood, frost, unholy, generic, true) {
            return None;
        }
        let before_mask = self.rune_state;
        self.start_mask = before_mask;
        let apply_cd = if did_hit {
            RUNE_BASE_COOLDOWN_MS_LIKE_CPP
        } else {
            RUNE_MISS_COOLDOWN_MS_LIKE_CPP
        };
        let mut need = [u32::from(blood), u32::from(unholy), u32::from(frost)];
        let (mut spent_slots, mut converted_runes, mut last_used) = (Vec::new(), Vec::new(), None);

        // Pass 1: exact typed slots (`Spell.cpp:5488-5497`).
        for idx in 0..MAX_RUNES_LIKE_CPP {
            let current = self.slots[idx].current_type;
            let Some(type_idx) = current.base_index() else {
                continue;
            };
            if self.slots[idx].cooldown_ms != 0 || need[type_idx] == 0 {
                continue;
            }
            need[type_idx] -= 1;
            self.spend_slot(idx, apply_cd, current, &mut spent_slots, &mut last_used);
            if did_hit
                && (convert_to_death_mask & (1_u8 << idx)) != 0
                && let Some(conv) = self.convert_slot_keeping_start(idx, RuneTypeLikeCpp::Death)
            {
                converted_runes.push(conv);
            }
        }

        // Pass 2: Death Runes as wildcards — matching base type first, then any (`Spell.cpp:5499-5526`).
        for pass in 0..2 {
            let mut deficit = need[0] + need[1] + need[2];
            for idx in 0..MAX_RUNES_LIKE_CPP {
                if deficit == 0 {
                    break;
                }
                if self.slots[idx].cooldown_ms != 0
                    || self.slots[idx].current_type != RuneTypeLikeCpp::Death
                {
                    continue;
                }
                let base_idx = self.slots[idx].base_type.base_index().unwrap_or(0);
                if pass == 0 && need[base_idx] == 0 {
                    continue;
                }
                if pass == 0 {
                    need[base_idx] -= 1;
                } else if let Some(slot_need) = need.iter_mut().find(|c| **c > 0) {
                    *slot_need -= 1;
                }
                deficit -= 1;
                self.spend_slot(
                    idx,
                    apply_cd,
                    RuneTypeLikeCpp::Death,
                    &mut spent_slots,
                    &mut last_used,
                );
                if did_hit
                    && (convert_to_death_mask & (1_u8 << idx)) == 0
                    && let Some(conv) = self.restore_slot_base_keeping_start(idx)
                {
                    converted_runes.push(conv);
                }
            }
        }

        // Pass 3: generic `PowerType::Runes` count (non-Death slots first).
        let mut generic_left = u32::from(generic);
        for allow_death in [false, true] {
            for idx in 0..MAX_RUNES_LIKE_CPP {
                if generic_left == 0 || self.slots[idx].cooldown_ms != 0 {
                    continue;
                }
                let current = self.slots[idx].current_type;
                if !allow_death && current == RuneTypeLikeCpp::Death {
                    continue;
                }
                generic_left -= 1;
                self.spend_slot(idx, apply_cd, current, &mut spent_slots, &mut last_used);
                if !did_hit {
                    continue;
                }
                if (convert_to_death_mask & (1_u8 << idx)) != 0 {
                    if current != RuneTypeLikeCpp::Death
                        && let Some(conv) =
                            self.convert_slot_keeping_start(idx, RuneTypeLikeCpp::Death)
                    {
                        converted_runes.push(conv);
                    }
                } else if current == RuneTypeLikeCpp::Death
                    && let Some(conv) = self.restore_slot_base_keeping_start(idx)
                {
                    converted_runes.push(conv);
                }
            }
        }

        let after_mask = self.rune_state;
        for conv in &mut converted_runes {
            conv.start_mask = before_mask;
            conv.available_mask = after_mask;
        }
        Some(RuneSpendResultLikeCpp {
            start_mask: before_mask,
            available_mask: after_mask,
            spent_slots,
            converted_runes,
            last_used_rune: last_used,
        })
    }

    fn spend_slot(
        &mut self,
        idx: usize,
        apply_cd: u32,
        rune_type: RuneTypeLikeCpp,
        spent_slots: &mut Vec<u8>,
        last_used: &mut Option<RuneTypeLikeCpp>,
    ) {
        self.set_rune_cooldown(idx, apply_cd, RUNE_BASE_COOLDOWN_MS_LIKE_CPP);
        self.last_used_rune = rune_type;
        *last_used = Some(rune_type);
        spent_slots.push(idx as u8);
    }

    fn convert_slot_keeping_start(
        &mut self,
        idx: usize,
        new_type: RuneTypeLikeCpp,
    ) -> Option<ConvertRuneResultLikeCpp> {
        let slot = self.slots.get_mut(idx)?;
        let old_type = slot.current_type;
        slot.current_type = new_type;
        Some(ConvertRuneResultLikeCpp {
            slot: idx as u8,
            old_type,
            new_type,
            start_mask: self.start_mask,
            available_mask: self.rune_state,
        })
    }

    fn restore_slot_base_keeping_start(&mut self, idx: usize) -> Option<ConvertRuneResultLikeCpp> {
        let slot = self.slots.get(idx)?;
        if slot.convert_aura_spell_id.is_some() || slot.current_type == slot.base_type {
            return None;
        }
        let base_type = slot.base_type;
        self.convert_slot_keeping_start(idx, base_type)
    }

    /// Convert a rune slot to `new_type` (`Player::ConvertRune`, `Player.cpp:13726-13734`).
    pub fn convert_rune(
        &mut self,
        idx: usize,
        new_type: RuneTypeLikeCpp,
    ) -> Option<ConvertRuneResultLikeCpp> {
        if idx >= MAX_RUNES_LIKE_CPP {
            return None;
        }
        self.start_mask = self.rune_state;
        self.convert_slot_keeping_start(idx, new_type)
    }

    /// Restore a converted rune back to its base WotLK type (`Player::RestoreBaseRune`,
    /// `Player.cpp:13707-13724`). Keeps the conversion if a non-passive aura owns it.
    pub fn restore_base_rune(&mut self, idx: usize) -> Option<ConvertRuneResultLikeCpp> {
        if idx >= MAX_RUNES_LIKE_CPP {
            return None;
        }
        self.start_mask = self.rune_state;
        self.restore_slot_base_keeping_start(idx)
    }

    /// Activate up to `count` recharging runes (`Spell::EffectActivateRune`,
    /// `SpellEffects.cpp:4827-4865` & `5793-5864`).
    pub fn activate_rune(
        &mut self,
        rune_type: Option<RuneTypeLikeCpp>,
        count: u8,
    ) -> RuneActivateResultLikeCpp {
        let before_mask = self.rune_state;
        self.start_mask = before_mask;
        let mut remaining = count.max(1);
        let (mut activated_slots, mut added_runes_mask) = (Vec::new(), 0_u32);
        for fully_depleted_only in [true, false] {
            for idx in 0..MAX_RUNES_LIKE_CPP {
                if remaining == 0 {
                    break;
                }
                let slot = self.slots[idx];
                if slot.cooldown_ms == 0
                    || rune_type.is_some_and(|target| slot.current_type != target)
                    || (fully_depleted_only && slot.cooldown_ms < slot.base_cooldown_ms)
                {
                    continue;
                }
                self.set_rune_cooldown(idx, 0, RUNE_BASE_COOLDOWN_MS_LIKE_CPP);
                activated_slots.push(idx as u8);
                added_runes_mask |= 1_u32 << idx;
                remaining -= 1;
            }
        }
        RuneActivateResultLikeCpp {
            start_mask: before_mask,
            available_mask: self.rune_state,
            activated_slots,
            added_runes_mask,
        }
    }

    /// Advance all recharging rune cooldowns by `diff_ms` scaled by `haste_mod`
    /// (`UnitData::mod_haste_regen`: `1.0` = 10s, `0.8` = 8s / +25% haste).
    /// Returns the 6-bit mask of slots that finished recharging.
    pub fn tick_recharge_with_ready_mask(&mut self, diff_ms: u32, haste_mod: f32) -> u8 {
        if diff_ms == 0 {
            return 0;
        }
        let factor = if haste_mod.is_finite() && haste_mod > 0.0 {
            haste_mod.clamp(0.1, 10.0)
        } else {
            1.0
        };
        let effective_delta = ((diff_ms as f32) / factor).round().max(1.0) as u32;
        let before_mask = self.rune_state;
        for idx in 0..MAX_RUNES_LIKE_CPP {
            let cd = self.slots[idx].cooldown_ms;
            if cd > 0 {
                let base = self.slots[idx].base_cooldown_ms;
                self.set_rune_cooldown(idx, cd.saturating_sub(effective_delta), base);
            }
        }
        let newly_ready = self.rune_state & !before_mask;
        if newly_ready != 0 {
            self.start_mask = before_mask;
        }
        newly_ready
    }

    /// Advance recharging runes; returns `true` when at least one rune became ready.
    pub fn tick_recharge(&mut self, diff_ms: u32, haste_mod: f32) -> bool {
        self.tick_recharge_with_ready_mask(diff_ms, haste_mod) != 0
    }

    /// Snapshot with the latest transition's `start_mask` (`SpellGo::RemainingRunes`).
    #[must_use]
    pub fn to_rune_data_snapshot(&self) -> RuneDataSnapshotLikeCpp {
        let cooldowns = (0..MAX_RUNES_LIKE_CPP)
            .map(|idx| self.cooldown_wire_byte(idx).unwrap_or(255))
            .collect();
        RuneDataSnapshotLikeCpp {
            start: self.start_mask,
            count: self.rune_state,
            cooldowns,
        }
    }

    /// Full resync snapshot with `start = 0x3F` (`Player::ResyncRunes`, `Object.cpp:746`).
    #[must_use]
    pub fn to_resync_rune_data_snapshot(&self) -> RuneDataSnapshotLikeCpp {
        let mut snap = self.to_rune_data_snapshot();
        snap.start = RUNE_ALL_READY_MASK_LIKE_CPP;
        snap
    }

    /// Per-slot remaining cooldowns in ms for `SMSG_RUNE_REGEN_DEBUG` (`0x25B6`).
    #[must_use]
    pub fn debug_regen_cooldowns_ms(&self) -> Vec<i32> {
        self.slots
            .iter()
            .map(|slot| slot.cooldown_ms.min(i32::MAX as u32) as i32)
            .collect()
    }
}

impl Player {
    #[must_use]
    pub const fn dk_runes(&self) -> Option<&PlayerDkRuneStateLikeCpp> {
        self.dk_runes.as_ref()
    }

    /// Initialize canonical 6-slot Death Knight runes (`Player::InitRunes`) and sync
    /// `PowerType::Runes`. Returns `false` for non-Death Knight classes.
    pub fn init_dk_runes_like_cpp(&mut self) -> bool {
        if self.unit().data().class_id != CLASS_DEATH_KNIGHT_LIKE_CPP {
            return false;
        }
        self.dk_runes = Some(PlayerDkRuneStateLikeCpp::init_for_death_knight());
        self.sync_dk_runes_scalar_power_like_cpp();
        true
    }

    /// Synchronize scalar `PowerType::Runes` (`0..=6`) from canonical `self.dk_runes`.
    pub fn sync_dk_runes_scalar_power_like_cpp(&mut self) {
        let Some(ready) = self
            .dk_runes
            .as_ref()
            .map(PlayerDkRuneStateLikeCpp::ready_count)
        else {
            return;
        };
        if self.unit().get_power_index(PowerType::Runes).is_some() {
            let max_runes = MAX_RUNES_LIKE_CPP as i32;
            if self.unit().get_max_power(PowerType::Runes) < max_runes {
                self.unit_mut().set_max_power(PowerType::Runes, max_runes);
            }
            if self.unit().get_power(PowerType::Runes) != ready {
                self.unit_mut().set_power(PowerType::Runes, ready);
            }
        }
    }

    /// Mutate canonical Death Knight rune state and immediately resync `PowerType::Runes`.
    pub fn mutate_dk_runes_like_cpp<R>(
        &mut self,
        f: impl FnOnce(&mut PlayerDkRuneStateLikeCpp) -> R,
    ) -> Option<R> {
        let result = f(self.dk_runes.as_mut()?);
        self.sync_dk_runes_scalar_power_like_cpp();
        Some(result)
    }

    pub fn take_dk_rune_power_like_cpp(
        &mut self,
        blood: u8,
        frost: u8,
        unholy: u8,
        convert_to_death_mask: u8,
    ) -> Option<RuneSpendResultLikeCpp> {
        self.mutate_dk_runes_like_cpp(|r| {
            r.take_rune_power(blood, frost, unholy, convert_to_death_mask)
        })
        .flatten()
    }

    pub fn take_dk_rune_power_with_options_like_cpp(
        &mut self,
        blood: u8,
        frost: u8,
        unholy: u8,
        generic: u8,
        did_hit: bool,
        convert_to_death_mask: u8,
    ) -> Option<RuneSpendResultLikeCpp> {
        self.mutate_dk_runes_like_cpp(|r| {
            r.take_rune_power_with_options(
                blood,
                frost,
                unholy,
                generic,
                did_hit,
                convert_to_death_mask,
            )
        })
        .flatten()
    }

    pub fn convert_dk_rune_like_cpp(
        &mut self,
        idx: usize,
        new_type: RuneTypeLikeCpp,
    ) -> Option<ConvertRuneResultLikeCpp> {
        self.mutate_dk_runes_like_cpp(|r| r.convert_rune(idx, new_type))
            .flatten()
    }

    pub fn restore_dk_base_rune_like_cpp(
        &mut self,
        idx: usize,
    ) -> Option<ConvertRuneResultLikeCpp> {
        self.mutate_dk_runes_like_cpp(|r| r.restore_base_rune(idx))
            .flatten()
    }

    pub fn activate_dk_rune_like_cpp(
        &mut self,
        rune_type: Option<RuneTypeLikeCpp>,
        count: u8,
    ) -> Option<RuneActivateResultLikeCpp> {
        self.mutate_dk_runes_like_cpp(|r| r.activate_rune(rune_type, count))
    }

    pub fn tick_dk_runes_recharge_like_cpp(&mut self, diff_ms: u32, haste_mod: f32) -> bool {
        self.mutate_dk_runes_like_cpp(|r| r.tick_recharge(diff_ms, haste_mod))
            .unwrap_or(false)
    }

    pub fn tick_dk_runes_recharge_with_mask_like_cpp(
        &mut self,
        diff_ms: u32,
        haste_mod: f32,
    ) -> u8 {
        self.mutate_dk_runes_like_cpp(|r| r.tick_recharge_with_ready_mask(diff_ms, haste_mod))
            .unwrap_or(0)
    }

    #[must_use]
    pub fn dk_runes_data_snapshot_like_cpp(&self) -> Option<RuneDataSnapshotLikeCpp> {
        self.dk_runes
            .as_ref()
            .map(PlayerDkRuneStateLikeCpp::to_rune_data_snapshot)
    }

    #[must_use]
    pub fn dk_runes_resync_snapshot_like_cpp(&self) -> Option<RuneDataSnapshotLikeCpp> {
        self.dk_runes
            .as_ref()
            .map(PlayerDkRuneStateLikeCpp::to_resync_rune_data_snapshot)
    }
}

#[cfg(test)]
#[path = "../unit_tests/dk_runes_tests.rs"]
mod tests;
