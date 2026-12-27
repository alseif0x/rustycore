// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.63 concrete WotLK 3.4.3 raid boss encounter scripts completing
//! **Vault of Archavon (4/4)** (`map 624`, `L15` / `#48`):
//! - Archavon the Stone Watcher (`BOSS_ID = 0`)
//! - Emalon the Storm Watcher (`BOSS_ID = 1`, Overcharge 10-stack blast & Tempest Minion respawn)
//! - Koralon the Flame Watcher (`BOSS_ID = 2`, stacking Burning Fury)
//! - Toravon the Ice Watcher (`BOSS_ID = 3`, 10/25 Frozen Orb waves & Frozen Mallet)
//!
//! Together with ICC (12/12), Ulduar (14/14), Naxxramas (15/15), ToC (5/5), Onyxia (1/1),
//! Eye of Eternity (1/1), Obsidian Sanctum (1/1), and Ruby Sanctum (1/1), this completes
//! all **9/9** WotLK raid encounters (**54** raid bosses + **7** 5-man bosses = **61**).

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
};
use crate::instance_blueprints_more::INSTANCE_MAP_VAULT_OF_ARCHAVON_LIKE_CPP;
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 NPC Entries & VoA Boss Indices (`vault_of_archavon.h`)

pub const NPC_ARCHAVON_LIKE_CPP: u32 = 31_125;
pub const BOSS_ID_ARCHAVON_LIKE_CPP: u32 = 0;

pub const NPC_EMALON_LIKE_CPP: u32 = 33_993;
pub const NPC_TEMPEST_MINION_LIKE_CPP: u32 = 33_998;
pub const BOSS_ID_EMALON_LIKE_CPP: u32 = 1;

pub const NPC_KORALON_LIKE_CPP: u32 = 35_013;
pub const BOSS_ID_KORALON_LIKE_CPP: u32 = 2;

pub const NPC_TORAVON_LIKE_CPP: u32 = 38_433;
pub const BOSS_ID_TORAVON_LIKE_CPP: u32 = 3;

// ── Exact C++ 3.4.3 Spell IDs ────────────────────────────────────────────────

pub const SPELL_ARCHAVON_ROCK_SHARDS_LIKE_CPP: u32 = 58_678;
pub const SPELL_ARCHAVON_CRUSHING_LEAP_LIKE_CPP: u32 = 58_960;
pub const SPELL_ARCHAVON_STOMP_LIKE_CPP: u32 = 58_663;
pub const SPELL_ARCHAVON_IMPALE_LIKE_CPP: u32 = 58_666;
pub const SPELL_ARCHAVON_BERSERK_LIKE_CPP: u32 = 47_008;

pub const SPELL_EMALON_CHAIN_LIGHTNING_LIKE_CPP: u32 = 64_213;
pub const SPELL_EMALON_LIGHTNING_NOVA_LIKE_CPP: u32 = 64_216;
pub const SPELL_EMALON_OVERCHARGE_LIKE_CPP: u32 = 64_218;
pub const SPELL_EMALON_OVERCHARGED_LIKE_CPP: u32 = 64_217;
pub const SPELL_EMALON_OVERCHARGED_BLAST_LIKE_CPP: u32 = 64_219;
pub const SPELL_EMALON_BERSERK_LIKE_CPP: u32 = 26_662;

pub const SPELL_KORALON_BURNING_BREATH_LIKE_CPP: u32 = 66_665;
pub const SPELL_KORALON_BURNING_FURY_LIKE_CPP: u32 = 66_721;
pub const SPELL_KORALON_FLAME_CINDER_LIKE_CPP: u32 = 66_684;
pub const SPELL_KORALON_METEOR_FISTS_LIKE_CPP: u32 = 66_725;

pub const SPELL_TORAVON_FREEZING_GROUND_LIKE_CPP: u32 = 72_090;
pub const SPELL_TORAVON_FROZEN_ORB_LIKE_CPP: u32 = 72_091;
pub const SPELL_TORAVON_WHITEOUT_LIKE_CPP: u32 = 72_034;
pub const SPELL_TORAVON_FROZEN_MALLET_LIKE_CPP: u32 = 71_993;

/// Selector identifying which Vault of Archavon boss this instance drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoaBossKindLikeCpp {
    Archavon,
    Emalon,
    Koralon,
    Toravon,
}

#[derive(Debug, Clone, Copy)]
struct EncTimer {
    id: u16,
    rem_ms: u32,
    rep_ms: Option<u32>,
}

const fn tm(id: u16, rem_ms: u32, rep_ms: Option<u32>) -> EncTimer {
    EncTimer { id, rem_ms, rep_ms }
}

const fn cast(spell_id: u32, target: BossSpellTargetLikeCpp) -> BossEncounterActionLikeCpp {
    BossEncounterActionLikeCpp::CastSpell {
        spell_id,
        target,
        triggered: false,
    }
}

const fn trig(spell_id: u32, target: BossSpellTargetLikeCpp) -> BossEncounterActionLikeCpp {
    BossEncounterActionLikeCpp::CastSpell {
        spell_id,
        target,
        triggered: true,
    }
}

/// Compact state machine for all 4 Vault of Archavon raid bosses.
#[derive(Debug, Clone)]
pub struct WotlkVoaBossLikeCpp {
    pub kind: VoaBossKindLikeCpp,
    pub difficulty: RaidDifficultyLikeCpp,
    pub engaged: bool,
    /// Multi-purpose stack/charge counter (Emalon Overcharged stacks 0..=10, Koralon Burning Fury).
    pub counter: u8,
    timers: Vec<EncTimer>,
}

impl WotlkVoaBossLikeCpp {
    #[must_use]
    pub fn for_npc_entry_like_cpp(
        npc_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        let kind = match npc_entry {
            NPC_ARCHAVON_LIKE_CPP => VoaBossKindLikeCpp::Archavon,
            NPC_EMALON_LIKE_CPP => VoaBossKindLikeCpp::Emalon,
            NPC_KORALON_LIKE_CPP => VoaBossKindLikeCpp::Koralon,
            NPC_TORAVON_LIKE_CPP => VoaBossKindLikeCpp::Toravon,
            _ => return None,
        };
        Some(Self {
            kind,
            difficulty,
            engaged: false,
            counter: 0,
            timers: Vec::new(),
        })
    }

    #[must_use]
    pub const fn map_id_like_cpp(&self) -> u16 {
        INSTANCE_MAP_VAULT_OF_ARCHAVON_LIKE_CPP
    }

    #[must_use]
    pub const fn boss_id_like_cpp(&self) -> u32 {
        match self.kind {
            VoaBossKindLikeCpp::Archavon => BOSS_ID_ARCHAVON_LIKE_CPP,
            VoaBossKindLikeCpp::Emalon => BOSS_ID_EMALON_LIKE_CPP,
            VoaBossKindLikeCpp::Koralon => BOSS_ID_KORALON_LIKE_CPP,
            VoaBossKindLikeCpp::Toravon => BOSS_ID_TORAVON_LIKE_CPP,
        }
    }

    fn boss_state(&self, state: EncounterStateLikeCpp) -> BossEncounterActionLikeCpp {
        BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: INSTANCE_MAP_VAULT_OF_ARCHAVON_LIKE_CPP,
            boss_id: self.boss_id_like_cpp(),
            state,
        }
    }

    /// Engage encounter (`JustEngagedWith`).
    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        use BossSpellTargetLikeCpp::SelfUnit;
        self.engaged = true;
        self.counter = 0;
        let mut out = vec![self.boss_state(EncounterStateLikeCpp::InProgress)];
        self.timers = match self.kind {
            VoaBossKindLikeCpp::Archavon => vec![
                tm(1, 15_000, Some(15_000)), // Rock Shards
                tm(2, 30_000, Some(30_000)), // Crushing Leap
                tm(3, 45_000, Some(45_000)), // Stomp -> Impale
                tm(4, 300_000, None),        // 5m Berserk
            ],
            VoaBossKindLikeCpp::Emalon => vec![
                tm(1, 5_000, Some(15_000)),  // Chain Lightning
                tm(2, 40_000, Some(40_000)), // Lightning Nova
                tm(3, 45_000, Some(45_000)), // Overcharge random minion
                tm(4, 360_000, None),        // 6m Berserk
            ],
            VoaBossKindLikeCpp::Koralon => vec![
                tm(1, 15_000, Some(45_000)), // Burning Breath
                tm(2, 30_000, Some(30_000)), // Flame Cinder
                tm(3, 75_000, Some(45_000)), // Meteor Fists
                tm(4, 20_000, Some(20_000)), // Burning Fury (+5% dmg stack)
            ],
            VoaBossKindLikeCpp::Toravon => {
                out.push(trig(SPELL_TORAVON_FROZEN_MALLET_LIKE_CPP, SelfUnit));
                vec![
                    tm(1, 13_000, Some(20_000)), // Freezing Ground
                    tm(2, 11_000, Some(38_000)), // Frozen Orb (1 in 10m, 3 in 25m)
                    tm(3, 25_000, Some(38_000)), // Whiteout
                ]
            }
        };
        out
    }

    /// Tick Emalon's active Overcharged Tempest Minion (`boss_emalon.cpp:39-40`).
    /// On the 10th stack, triggers `SPELL_EMALON_OVERCHARGED_BLAST` (`64219`) and resets stacks.
    pub fn on_emalon_overcharged_tick_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != VoaBossKindLikeCpp::Emalon || !self.engaged {
            return Vec::new();
        }
        self.counter = self.counter.saturating_add(1);
        if self.counter >= 10 {
            self.counter = 0;
            vec![trig(
                SPELL_EMALON_OVERCHARGED_BLAST_LIKE_CPP,
                BossSpellTargetLikeCpp::SelfUnit,
            )]
        } else {
            vec![trig(
                SPELL_EMALON_OVERCHARGED_LIKE_CPP,
                BossSpellTargetLikeCpp::SelfUnit,
            )]
        }
    }

    /// Notify Emalon that a Tempest Minion died (clears overcharge counter and respawns 1 minion).
    pub fn on_emalon_minion_died_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != VoaBossKindLikeCpp::Emalon || !self.engaged {
            return Vec::new();
        }
        self.counter = 0;
        vec![BossEncounterActionLikeCpp::SummonCreature {
            entry: NPC_TEMPEST_MINION_LIKE_CPP,
            count: 1,
        }]
    }

    /// Advance encounter timers by `diff_ms`.
    pub fn tick_like_cpp(&mut self, diff_ms: u32) -> Vec<BossEncounterActionLikeCpp> {
        use BossSpellTargetLikeCpp::{CurrentVictim, RandomPlayer, SelfUnit};
        if !self.engaged {
            return Vec::new();
        }
        let mut fired = Vec::new();
        let mut i = 0;
        while i < self.timers.len() {
            if diff_ms >= self.timers[i].rem_ms {
                fired.push(self.timers[i].id);
                if let Some(rep) = self.timers[i].rep_ms {
                    self.timers[i].rem_ms = rep;
                    i += 1;
                } else {
                    self.timers.remove(i);
                }
            } else {
                self.timers[i].rem_ms -= diff_ms;
                i += 1;
            }
        }

        let mut out = Vec::new();
        for id in fired {
            match (self.kind, id) {
                (VoaBossKindLikeCpp::Archavon, 1) => {
                    out.push(cast(SPELL_ARCHAVON_ROCK_SHARDS_LIKE_CPP, RandomPlayer));
                }
                (VoaBossKindLikeCpp::Archavon, 2) => {
                    out.push(cast(SPELL_ARCHAVON_CRUSHING_LEAP_LIKE_CPP, RandomPlayer));
                }
                (VoaBossKindLikeCpp::Archavon, 3) => {
                    out.push(cast(SPELL_ARCHAVON_STOMP_LIKE_CPP, SelfUnit));
                    out.push(trig(SPELL_ARCHAVON_IMPALE_LIKE_CPP, CurrentVictim));
                }
                (VoaBossKindLikeCpp::Archavon, 4) => {
                    out.push(trig(SPELL_ARCHAVON_BERSERK_LIKE_CPP, SelfUnit));
                }
                (VoaBossKindLikeCpp::Emalon, 1) => {
                    out.push(cast(SPELL_EMALON_CHAIN_LIGHTNING_LIKE_CPP, RandomPlayer));
                }
                (VoaBossKindLikeCpp::Emalon, 2) => {
                    out.push(cast(SPELL_EMALON_LIGHTNING_NOVA_LIKE_CPP, SelfUnit));
                }
                (VoaBossKindLikeCpp::Emalon, 3) => {
                    self.counter = 0;
                    out.push(trig(SPELL_EMALON_OVERCHARGE_LIKE_CPP, SelfUnit));
                }
                (VoaBossKindLikeCpp::Emalon, 4) => {
                    out.push(trig(SPELL_EMALON_BERSERK_LIKE_CPP, SelfUnit));
                }
                (VoaBossKindLikeCpp::Koralon, 1) => {
                    out.push(cast(SPELL_KORALON_BURNING_BREATH_LIKE_CPP, SelfUnit));
                }
                (VoaBossKindLikeCpp::Koralon, 2) => {
                    out.push(cast(SPELL_KORALON_FLAME_CINDER_LIKE_CPP, RandomPlayer));
                }
                (VoaBossKindLikeCpp::Koralon, 3) => {
                    out.push(cast(SPELL_KORALON_METEOR_FISTS_LIKE_CPP, SelfUnit));
                }
                (VoaBossKindLikeCpp::Koralon, 4) => {
                    self.counter = self.counter.saturating_add(1);
                    out.push(trig(SPELL_KORALON_BURNING_FURY_LIKE_CPP, SelfUnit));
                }
                (VoaBossKindLikeCpp::Toravon, 1) => {
                    out.push(cast(SPELL_TORAVON_FREEZING_GROUND_LIKE_CPP, RandomPlayer));
                }
                (VoaBossKindLikeCpp::Toravon, 2) => {
                    let count = if self.difficulty.is_25_man() { 3 } else { 1 };
                    for _ in 0..count {
                        out.push(cast(SPELL_TORAVON_FROZEN_ORB_LIKE_CPP, RandomPlayer));
                    }
                }
                (VoaBossKindLikeCpp::Toravon, 3) => {
                    out.push(cast(SPELL_TORAVON_WHITEOUT_LIKE_CPP, SelfUnit));
                }
                _ => {}
            }
        }
        out
    }

    pub fn on_death_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.engaged = false;
        self.timers.clear();
        vec![self.boss_state(EncounterStateLikeCpp::Done)]
    }

    pub fn on_evade_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.engaged = false;
        self.counter = 0;
        self.timers.clear();
        vec![self.boss_state(EncounterStateLikeCpp::Fail)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_spell(actions: &[BossEncounterActionLikeCpp], id: u32) -> usize {
        actions
            .iter()
            .filter(|a| {
                matches!(a, BossEncounterActionLikeCpp::CastSpell { spell_id, .. } if *spell_id == id)
            })
            .count()
    }

    #[test]
    fn vault_of_archavon_all_four_bosses_match_cpp() {
        let mut arch = WotlkVoaBossLikeCpp::for_npc_entry_like_cpp(
            NPC_ARCHAVON_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal25,
        )
        .unwrap();
        assert_eq!(
            arch.map_id_like_cpp(),
            INSTANCE_MAP_VAULT_OF_ARCHAVON_LIKE_CPP
        );
        let _ = arch.on_engage_like_cpp();
        let stomp = arch.tick_like_cpp(45_000);
        assert_eq!(count_spell(&stomp, SPELL_ARCHAVON_STOMP_LIKE_CPP), 1);
        assert_eq!(count_spell(&stomp, SPELL_ARCHAVON_IMPALE_LIKE_CPP), 1);
        assert_eq!(
            count_spell(
                &arch.tick_like_cpp(255_000),
                SPELL_ARCHAVON_BERSERK_LIKE_CPP
            ),
            1
        );

        let mut emalon = WotlkVoaBossLikeCpp::for_npc_entry_like_cpp(
            NPC_EMALON_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = emalon.on_engage_like_cpp();
        assert_eq!(
            count_spell(
                &emalon.tick_like_cpp(45_000),
                SPELL_EMALON_OVERCHARGE_LIKE_CPP
            ),
            1
        );
        for _ in 0..9 {
            assert_eq!(
                count_spell(
                    &emalon.on_emalon_overcharged_tick_like_cpp(),
                    SPELL_EMALON_OVERCHARGED_LIKE_CPP
                ),
                1
            );
        }
        assert_eq!(
            count_spell(
                &emalon.on_emalon_overcharged_tick_like_cpp(),
                SPELL_EMALON_OVERCHARGED_BLAST_LIKE_CPP
            ),
            1
        );
        assert_eq!(emalon.counter, 0);
        assert!(
            emalon
                .on_emalon_minion_died_like_cpp()
                .iter()
                .any(|a| matches!(
                    a,
                    BossEncounterActionLikeCpp::SummonCreature { entry, count }
                        if *entry == NPC_TEMPEST_MINION_LIKE_CPP && *count == 1
                ))
        );

        let mut koralon = WotlkVoaBossLikeCpp::for_npc_entry_like_cpp(
            NPC_KORALON_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = koralon.on_engage_like_cpp();
        assert_eq!(
            count_spell(
                &koralon.tick_like_cpp(20_000),
                SPELL_KORALON_BURNING_FURY_LIKE_CPP
            ),
            1
        );
        assert_eq!(koralon.counter, 1);

        let mut toravon = WotlkVoaBossLikeCpp::for_npc_entry_like_cpp(
            NPC_TORAVON_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal25,
        )
        .unwrap();
        assert_eq!(
            count_spell(
                &toravon.on_engage_like_cpp(),
                SPELL_TORAVON_FROZEN_MALLET_LIKE_CPP
            ),
            1
        );
        assert_eq!(
            count_spell(
                &toravon.tick_like_cpp(11_000),
                SPELL_TORAVON_FROZEN_ORB_LIKE_CPP
            ),
            3
        );
        assert!(toravon.on_death_like_cpp().iter().any(|a| matches!(
            a,
            BossEncounterActionLikeCpp::SetInstanceBossState {
                boss_id: BOSS_ID_TORAVON_LIKE_CPP,
                state: EncounterStateLikeCpp::Done,
                ..
            }
        )));
    }
}
