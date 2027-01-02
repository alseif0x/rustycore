// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.49 concrete WotLK 3.4.3 **Icecrown Citadel** & **Ulduar** wing
//! boss encounter scripts wired to canonical `InstanceScript` boss states and live
//! `Map` doors (`L15` / `#48`):
//! - Icecrown Citadel (`631`): Lady Deathwhisper, Deathbringer Saurfang, Professor
//!   Putricide, Sindragosa
//! - Ulduar (`603`): Flame Leviathan (+4-Tower Hard Mode), Mimiron (+Firefighter
//!   Hard Mode), Thorim (+Sif Hard Mode), Freya (+3-Elder Hard Mode)

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
};
use crate::instance_blueprints::{
    INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, INSTANCE_MAP_ULDUAR_LIKE_CPP,
};
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 NPC Entries & Instance Boss Indices ────────────────

pub const NPC_LADY_DEATHWHISPER_LIKE_CPP: u32 = 36_855;
pub const BOSS_ID_LADY_DEATHWHISPER_LIKE_CPP: u32 = 1;

pub const NPC_DEATHBRINGER_SAURFANG_LIKE_CPP: u32 = 37_813;
pub const BOSS_ID_DEATHBRINGER_SAURFANG_LIKE_CPP: u32 = 3;

pub const NPC_PROFESSOR_PUTRICIDE_LIKE_CPP: u32 = 36_678;
pub const BOSS_ID_PROFESSOR_PUTRICIDE_LIKE_CPP: u32 = 6;

pub const NPC_SINDRAGOSA_LIKE_CPP: u32 = 36_853;
pub const BOSS_ID_SINDRAGOSA_LIKE_CPP: u32 = 10;

pub const NPC_FLAME_LEVIATHAN_LIKE_CPP: u32 = 33_113;
pub const BOSS_ID_FLAME_LEVIATHAN_LIKE_CPP: u32 = 0;

pub const NPC_THORIM_LIKE_CPP: u32 = 32_865;
pub const BOSS_ID_THORIM_LIKE_CPP: u32 = 8;

pub const NPC_FREYA_LIKE_CPP: u32 = 32_906;
pub const BOSS_ID_FREYA_LIKE_CPP: u32 = 9;

pub const NPC_MIMIRON_LIKE_CPP: u32 = 33_350;
pub const BOSS_ID_MIMIRON_LIKE_CPP: u32 = 10;

// ── Exact C++ 3.4.3 Spell IDs ────────────────────────────────────────────────

// Lady Deathwhisper
pub const SPELL_LDW_MANA_BARRIER_LIKE_CPP: u32 = 70_842;
pub const SPELL_LDW_DEATH_AND_DECAY_LIKE_CPP: u32 = 71_001;
pub const SPELL_LDW_DOMINATE_MIND_LIKE_CPP: u32 = 71_289;
pub const SPELL_LDW_FROSTBOLT_LIKE_CPP: u32 = 71_420;
pub const SPELL_LDW_FROSTBOLT_VOLLEY_LIKE_CPP: u32 = 72_905;
pub const SPELL_LDW_TOUCH_OF_INSIGNIFICANCE_LIKE_CPP: u32 = 71_204;
pub const NPC_LDW_CULT_FANATIC_LIKE_CPP: u32 = 37_890;

// Deathbringer Saurfang
pub const SPELL_SAURFANG_MARK_LIKE_CPP: u32 = 72_293;
pub const SPELL_SAURFANG_RUNE_OF_BLOOD_LIKE_CPP: u32 = 72_410;
pub const SPELL_SAURFANG_BOILING_BLOOD_LIKE_CPP: u32 = 72_385;
pub const SPELL_SAURFANG_CALL_BLOOD_BEAST_LIKE_CPP: u32 = 72_172;
pub const SPELL_SAURFANG_FRENZY_LIKE_CPP: u32 = 72_737;

// Professor Putricide
pub const SPELL_PUTRICIDE_SLIME_PUDDLE_LIKE_CPP: u32 = 70_341;
pub const SPELL_PUTRICIDE_UNSTABLE_EXPERIMENT_LIKE_CPP: u32 = 70_351;
pub const SPELL_PUTRICIDE_TEAR_GAS_LIKE_CPP: u32 = 71_617;
pub const SPELL_PUTRICIDE_MALLEABLE_GOO_LIKE_CPP: u32 = 70_852;
pub const SPELL_PUTRICIDE_CHOKING_GAS_BOMB_LIKE_CPP: u32 = 71_255;
pub const SPELL_PUTRICIDE_MUTATED_PLAGUE_LIKE_CPP: u32 = 72_451;
pub const SPELL_PUTRICIDE_UNBOUND_PLAGUE_LIKE_CPP: u32 = 70_911;

// Sindragosa
pub const SPELL_SINDRAGOSA_FROST_AURA_LIKE_CPP: u32 = 70_084;
pub const SPELL_SINDRAGOSA_FROST_BREATH_LIKE_CPP: u32 = 71_386;
pub const SPELL_SINDRAGOSA_UNCHAINED_MAGIC_LIKE_CPP: u32 = 69_762;
pub const SPELL_SINDRAGOSA_ICY_GRIP_LIKE_CPP: u32 = 70_117;
pub const SPELL_SINDRAGOSA_BLISTERING_COLD_LIKE_CPP: u32 = 70_123;
pub const SPELL_SINDRAGOSA_FROST_BEACON_LIKE_CPP: u32 = 70_126;
pub const SPELL_SINDRAGOSA_MYSTIC_BUFFET_LIKE_CPP: u32 = 70_128;

// Flame Leviathan
pub const SPELL_FL_GATHERING_SPEED_LIKE_CPP: u32 = 62_375;
pub const SPELL_FL_BATTERING_RAM_LIKE_CPP: u32 = 62_376;
pub const SPELL_FL_FLAME_VENTS_LIKE_CPP: u32 = 62_396;
pub const SPELL_FL_SYSTEMS_SHUTDOWN_LIKE_CPP: u32 = 62_475;
pub const SPELL_FL_TOWER_OF_LIFE_LIKE_CPP: u32 = 64_482;

// Mimiron
pub const SPELL_MIMIRON_PLASMA_BLAST_LIKE_CPP: u32 = 62_997;
pub const SPELL_MIMIRON_SHOCK_BLAST_LIKE_CPP: u32 = 63_631;
pub const SPELL_MIMIRON_LASER_BARRAGE_LIKE_CPP: u32 = 63_274;
pub const SPELL_MIMIRON_ROCKET_STRIKE_LIKE_CPP: u32 = 64_064;
pub const SPELL_MIMIRON_PLASMA_BALL_LIKE_CPP: u32 = 63_689;
pub const SPELL_MIMIRON_EMERGENCY_MODE_LIKE_CPP: u32 = 64_582;

// Thorim
pub const SPELL_THORIM_STORMHAMMER_LIKE_CPP: u32 = 62_042;
pub const SPELL_THORIM_CHAIN_LIGHTNING_LIKE_CPP: u32 = 62_131;
pub const SPELL_THORIM_UNBALANCING_STRIKE_LIKE_CPP: u32 = 62_130;
pub const SPELL_THORIM_LIGHTNING_CHARGE_LIKE_CPP: u32 = 62_279;
pub const SPELL_THORIM_SIF_BLIZZARD_LIKE_CPP: u32 = 62_577;

// Freya
pub const SPELL_FREYA_ATTUNED_TO_NATURE_LIKE_CPP: u32 = 62_519;
pub const SPELL_FREYA_SUNBEAM_LIKE_CPP: u32 = 62_623;
pub const NPC_FREYA_DETONATING_LASHER_LIKE_CPP: u32 = 32_918;

#[derive(Debug, Clone, Copy)]
struct WingBossTimer {
    event_id: u16,
    remaining_ms: u32,
    repeat_ms: Option<u32>,
    phase_mask: u8,
}

/// Concrete WotLK 3.4.3 ICC & Ulduar wing boss encounter state machine.
#[derive(Debug, Clone)]
pub struct WotlkWingBossEncounterLikeCpp {
    pub creature_entry: u32,
    pub map_id: u16,
    pub boss_id: u32,
    pub difficulty: RaidDifficultyLikeCpp,
    pub phase: u8,
    pub in_combat: bool,
    pub defeated: bool,
    pub hard_mode: bool,
    /// Saurfang Blood Power (`0..=100`), Freya Attuned to Nature stacks (`0..=150`),
    /// Flame Leviathan active hard-mode towers (`0..=4`), or Freya active Elders (`0..=3`).
    pub resource_or_stacks: u16,
    pub stage_flags: u8,
    timers: Vec<WingBossTimer>,
}

impl WotlkWingBossEncounterLikeCpp {
    #[must_use]
    pub fn for_creature_like_cpp(
        creature_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        let (map_id, boss_id) = match creature_entry {
            NPC_LADY_DEATHWHISPER_LIKE_CPP => (
                INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
                BOSS_ID_LADY_DEATHWHISPER_LIKE_CPP,
            ),
            NPC_DEATHBRINGER_SAURFANG_LIKE_CPP => (
                INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
                BOSS_ID_DEATHBRINGER_SAURFANG_LIKE_CPP,
            ),
            NPC_PROFESSOR_PUTRICIDE_LIKE_CPP => (
                INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
                BOSS_ID_PROFESSOR_PUTRICIDE_LIKE_CPP,
            ),
            NPC_SINDRAGOSA_LIKE_CPP => (
                INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
                BOSS_ID_SINDRAGOSA_LIKE_CPP,
            ),
            NPC_FLAME_LEVIATHAN_LIKE_CPP => (
                INSTANCE_MAP_ULDUAR_LIKE_CPP,
                BOSS_ID_FLAME_LEVIATHAN_LIKE_CPP,
            ),
            NPC_THORIM_LIKE_CPP => (INSTANCE_MAP_ULDUAR_LIKE_CPP, BOSS_ID_THORIM_LIKE_CPP),
            NPC_FREYA_LIKE_CPP => (INSTANCE_MAP_ULDUAR_LIKE_CPP, BOSS_ID_FREYA_LIKE_CPP),
            NPC_MIMIRON_LIKE_CPP => (INSTANCE_MAP_ULDUAR_LIKE_CPP, BOSS_ID_MIMIRON_LIKE_CPP),
            _ => return None,
        };
        Some(Self {
            creature_entry,
            map_id,
            boss_id,
            difficulty,
            phase: 1,
            in_combat: false,
            defeated: false,
            hard_mode: false,
            resource_or_stacks: 0,
            stage_flags: 0,
            timers: Vec::new(),
        })
    }

    fn schedule(&mut self, event_id: u16, delay_ms: u32, repeat_ms: Option<u32>, phase_mask: u8) {
        self.timers.push(WingBossTimer {
            event_id,
            remaining_ms: delay_ms,
            repeat_ms,
            phase_mask,
        });
    }

    /// Configure Ulduar Hard Mode prior to engage (active towers `1..=4` on Flame Leviathan,
    /// Firefighter button on Mimiron, arena speed on Thorim, or alive Elders `1..=3` on Freya).
    pub fn set_hard_mode_level_like_cpp(&mut self, level: u8) {
        self.hard_mode = level > 0;
        if matches!(
            self.creature_entry,
            NPC_FLAME_LEVIATHAN_LIKE_CPP | NPC_FREYA_LIKE_CPP
        ) {
            self.resource_or_stacks = u16::from(level);
        }
    }

    /// Begin encounter (`JustEngagedWith`).
    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.in_combat = true;
        self.defeated = false;
        self.phase = 1;
        self.stage_flags = 0;
        self.timers.clear();

        let mut actions = vec![
            BossEncounterActionLikeCpp::Talk { text_id: 0 },
            BossEncounterActionLikeCpp::SetInstanceBossState {
                map_id: self.map_id,
                boss_id: self.boss_id,
                state: EncounterStateLikeCpp::InProgress,
            },
        ];

        match self.creature_entry {
            NPC_LADY_DEATHWHISPER_LIKE_CPP => {
                actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_LDW_MANA_BARRIER_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                });
                self.schedule(1, 20_000, Some(22_000), 0xFF); // Death and Decay
                self.schedule(2, 10_000, Some(60_000), 0x01); // Cult waves
                if self.difficulty.is_25_man() || self.difficulty.is_heroic() {
                    self.schedule(3, 27_000, Some(40_000), 0xFF); // Dominate Mind
                }
                self.schedule(4, 10_000, Some(10_000), 0x02); // P2 Frostbolt
                self.schedule(5, 19_000, Some(15_000), 0x02); // P2 Frostbolt Volley
                self.schedule(6, 6_000, Some(9_000), 0x02); // P2 Touch of Insignificance
            }
            NPC_DEATHBRINGER_SAURFANG_LIKE_CPP => {
                self.resource_or_stacks = 0; // Blood Power starts at 0
                self.schedule(1, 20_000, Some(20_000), 0xFF); // Rune of Blood
                self.schedule(2, 15_500, Some(15_500), 0xFF); // Boiling Blood
                self.schedule(3, 40_000, Some(40_000), 0xFF); // Call Blood Beast
            }
            NPC_PROFESSOR_PUTRICIDE_LIKE_CPP => {
                self.schedule(1, 10_000, Some(35_000), 0xFF); // Slime Puddle
                self.schedule(2, 25_000, Some(38_000), 0x03); // Unstable Experiment (P1/P2)
                self.schedule(3, 25_000, Some(25_000), 0x06); // Malleable Goo (P2/P3)
                self.schedule(4, 35_000, Some(35_000), 0x06); // Choking Gas Bomb (P2/P3)
                self.schedule(5, 10_000, Some(10_000), 0x04); // Mutated Plague (P3)
                if self.difficulty.is_heroic() {
                    self.schedule(6, 20_000, Some(90_000), 0xFF); // Unbound Plague (Heroic)
                }
            }
            NPC_SINDRAGOSA_LIKE_CPP => {
                actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_SINDRAGOSA_FROST_AURA_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                });
                self.schedule(1, 8_000, Some(22_000), 0x05); // Frost Breath (Ground P1/P3)
                self.schedule(2, 10_000, Some(30_000), 0x05); // Unchained Magic
                self.schedule(3, 33_500, Some(67_000), 0x05); // Icy Grip + Blistering Cold
                self.schedule(4, 50_000, Some(110_000), 0x01); // Air Phase trigger (when <= 85%)
                self.schedule(5, 7_000, Some(46_000), 0x02); // Air Phase Frost Beacon
                self.schedule(6, 46_000, None, 0x02); // Land from Air Phase
            }
            NPC_FLAME_LEVIATHAN_LIKE_CPP => {
                if self.hard_mode {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_FL_TOWER_OF_LIFE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
                self.schedule(1, 20_000, Some(20_000), 0xFF); // Flame Vents
                self.schedule(2, 15_000, Some(15_000), 0xFF); // Gathering Speed
                self.schedule(3, 10_000, Some(10_000), 0xFF); // Battering Ram
            }
            NPC_MIMIRON_LIKE_CPP => {
                if self.hard_mode {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_MIMIRON_EMERGENCY_MODE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
                self.schedule(1, 20_000, Some(30_000), 0x01); // P1 Plasma Blast
                self.schedule(2, 24_000, Some(35_000), 0x09); // P1/P4 Shock Blast
                self.schedule(3, 30_000, Some(45_000), 0x0A); // P2/P4 P3Wx2 Laser Barrage
                self.schedule(4, 20_000, Some(20_000), 0x0A); // P2/P4 Rocket Strike
                self.schedule(5, 6_000, Some(6_000), 0x0C); // P3/P4 Plasma Ball
            }
            NPC_THORIM_LIKE_CPP => {
                self.schedule(1, 8_000, Some(15_000), 0x01); // P1 Stormhammer
                self.schedule(2, 15_000, Some(25_000), 0x02); // P2 Unbalancing Strike
                self.schedule(3, 12_000, Some(15_000), 0x02); // P2 Chain Lightning
                self.schedule(4, 20_000, Some(16_000), 0x02); // P2 Lightning Charge
                if self.hard_mode {
                    self.schedule(5, 18_000, Some(22_000), 0x02); // Sif Blizzard
                }
            }
            NPC_FREYA_LIKE_CPP => {
                self.resource_or_stacks = 150; // Attuned to Nature 150 stacks (6 waves x 25)
                actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_FREYA_ATTUNED_TO_NATURE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                });
                self.schedule(1, 15_000, Some(15_000), 0xFF); // Sunbeam
                self.schedule(2, 10_000, Some(60_000), 0x01); // Nature Wave (6 waves -> P2)
            }
            _ => {}
        }
        actions
    }

    /// Lady Deathwhisper Mana Barrier depleted -> transitions into Phase 2 (`boss_lady_deathwhisper.cpp`).
    pub fn break_mana_barrier_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.creature_entry != NPC_LADY_DEATHWHISPER_LIKE_CPP || self.phase != 1 {
            return Vec::new();
        }
        self.phase = 2;
        vec![
            BossEncounterActionLikeCpp::Talk { text_id: 1 },
            BossEncounterActionLikeCpp::EnterPhase { phase: 2 },
        ]
    }

    /// Deathbringer Saurfang gains Blood Power (`0..=100`); reaching 100 triggers Mark of the Fallen Champion!
    pub fn add_blood_power_like_cpp(&mut self, delta: u16) -> Vec<BossEncounterActionLikeCpp> {
        if self.creature_entry != NPC_DEATHBRINGER_SAURFANG_LIKE_CPP || !self.in_combat {
            return Vec::new();
        }
        self.resource_or_stacks = self.resource_or_stacks.saturating_add(delta).min(100);
        if self.resource_or_stacks >= 100 {
            self.resource_or_stacks = 0;
            return vec![BossEncounterActionLikeCpp::CastSpell {
                spell_id: SPELL_SAURFANG_MARK_LIKE_CPP,
                target: BossSpellTargetLikeCpp::RandomPlayer,
                triggered: false,
            }];
        }
        Vec::new()
    }

    /// Flame Leviathan overload -> Systems Shutdown (`62475`).
    pub fn trigger_systems_shutdown_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.creature_entry != NPC_FLAME_LEVIATHAN_LIKE_CPP || !self.in_combat {
            return Vec::new();
        }
        vec![BossEncounterActionLikeCpp::CastSpell {
            spell_id: SPELL_FL_SYSTEMS_SHUTDOWN_LIKE_CPP,
            target: BossSpellTargetLikeCpp::SelfUnit,
            triggered: true,
        }]
    }

    /// Advance Mimiron phase (`1 -> 2 -> 3 -> 4`) or Thorim Arena drop (`1 -> 2`).
    pub fn advance_phase_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if !self.in_combat {
            return Vec::new();
        }
        let max_phase = match self.creature_entry {
            NPC_MIMIRON_LIKE_CPP => 4,
            NPC_THORIM_LIKE_CPP => 2,
            _ => return Vec::new(),
        };
        if self.phase >= max_phase {
            return Vec::new();
        }
        self.phase += 1;
        vec![BossEncounterActionLikeCpp::EnterPhase { phase: self.phase }]
    }

    /// Record health percentage transitions (`Saurfang 30% Frenzy`, `Putricide 80%/35%`, `Sindragosa 85%/35%`).
    pub fn on_health_pct_like_cpp(&mut self, hp_pct: u8) -> Vec<BossEncounterActionLikeCpp> {
        if !self.in_combat || self.defeated {
            return Vec::new();
        }
        let mut actions = Vec::new();
        match self.creature_entry {
            NPC_LADY_DEATHWHISPER_LIKE_CPP if self.phase == 1 && hp_pct <= 95 => {
                actions.extend(self.break_mana_barrier_like_cpp());
            }
            NPC_DEATHBRINGER_SAURFANG_LIKE_CPP
                if (self.stage_flags & 0x01) == 0 && hp_pct <= 30 =>
            {
                self.stage_flags |= 0x01;
                actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_SAURFANG_FRENZY_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                });
            }
            NPC_MIMIRON_LIKE_CPP => {
                let target_phase = if hp_pct <= 25 {
                    4
                } else if hp_pct <= 50 {
                    3
                } else if hp_pct <= 75 {
                    2
                } else {
                    1
                };
                while self.phase < target_phase {
                    actions.extend(self.advance_phase_like_cpp());
                }
            }
            NPC_THORIM_LIKE_CPP if self.phase == 1 && hp_pct <= 90 => {
                actions.extend(self.advance_phase_like_cpp());
            }
            NPC_PROFESSOR_PUTRICIDE_LIKE_CPP => {
                if self.phase == 1 && hp_pct <= 80 {
                    self.phase = 2;
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_PUTRICIDE_TEAR_GAS_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                    actions.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                } else if self.phase == 2 && hp_pct <= 35 {
                    self.phase = 3;
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_PUTRICIDE_TEAR_GAS_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                    actions.push(BossEncounterActionLikeCpp::EnterPhase { phase: 3 });
                }
            }
            NPC_SINDRAGOSA_LIKE_CPP => {
                if hp_pct <= 85 {
                    self.stage_flags |= 0x01; // Air phases unlocked
                }
                if self.phase != 3 && hp_pct <= 35 {
                    self.phase = 3;
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_SINDRAGOSA_MYSTIC_BUFFET_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                    actions.push(BossEncounterActionLikeCpp::EnterPhase { phase: 3 });
                }
            }
            _ => {}
        }
        actions
    }

    /// Advance combat encounter timers by `diff_ms`.
    pub fn tick_like_cpp(&mut self, diff_ms: u32) -> Vec<BossEncounterActionLikeCpp> {
        if !self.in_combat || self.defeated {
            return Vec::new();
        }
        let phase_bit = 1u8
            .checked_shl(u32::from(self.phase.saturating_sub(1)))
            .unwrap_or(0);
        let mut fired = Vec::new();
        let mut i = 0;
        while i < self.timers.len() {
            let t = &mut self.timers[i];
            if (t.phase_mask & phase_bit) == 0 {
                i += 1;
                continue;
            }
            if t.remaining_ms <= diff_ms {
                fired.push(t.event_id);
                if let Some(repeat) = t.repeat_ms {
                    t.remaining_ms = repeat;
                    i += 1;
                } else {
                    self.timers.swap_remove(i);
                }
            } else {
                t.remaining_ms -= diff_ms;
                i += 1;
            }
        }

        let mut actions = Vec::new();
        for ev in fired {
            match (self.creature_entry, ev) {
                // Lady Deathwhisper
                (NPC_LADY_DEATHWHISPER_LIKE_CPP, 1) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LDW_DEATH_AND_DECAY_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    })
                }
                (NPC_LADY_DEATHWHISPER_LIKE_CPP, 2) => {
                    actions.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_LDW_CULT_FANATIC_LIKE_CPP,
                        count: if self.difficulty.is_25_man() { 7 } else { 3 },
                    })
                }
                (NPC_LADY_DEATHWHISPER_LIKE_CPP, 3) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LDW_DOMINATE_MIND_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    })
                }
                (NPC_LADY_DEATHWHISPER_LIKE_CPP, 4) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LDW_FROSTBOLT_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::CurrentVictim,
                        triggered: false,
                    })
                }
                (NPC_LADY_DEATHWHISPER_LIKE_CPP, 5) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LDW_FROSTBOLT_VOLLEY_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    })
                }
                (NPC_LADY_DEATHWHISPER_LIKE_CPP, 6) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LDW_TOUCH_OF_INSIGNIFICANCE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::CurrentVictim,
                        triggered: true,
                    })
                }
                // Deathbringer Saurfang
                (NPC_DEATHBRINGER_SAURFANG_LIKE_CPP, 1) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_SAURFANG_RUNE_OF_BLOOD_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::CurrentVictim,
                        triggered: false,
                    });
                    actions.extend(self.add_blood_power_like_cpp(10));
                }
                (NPC_DEATHBRINGER_SAURFANG_LIKE_CPP, 2) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_SAURFANG_BOILING_BLOOD_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                    actions.extend(self.add_blood_power_like_cpp(5));
                }
                (NPC_DEATHBRINGER_SAURFANG_LIKE_CPP, 3) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_SAURFANG_CALL_BLOOD_BEAST_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    })
                }
                // Professor Putricide
                (NPC_PROFESSOR_PUTRICIDE_LIKE_CPP, 1) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_PUTRICIDE_SLIME_PUDDLE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    })
                }
                (NPC_PROFESSOR_PUTRICIDE_LIKE_CPP, 2) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_PUTRICIDE_UNSTABLE_EXPERIMENT_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    })
                }
                (NPC_PROFESSOR_PUTRICIDE_LIKE_CPP, 3) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_PUTRICIDE_MALLEABLE_GOO_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    })
                }
                (NPC_PROFESSOR_PUTRICIDE_LIKE_CPP, 4) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_PUTRICIDE_CHOKING_GAS_BOMB_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    })
                }
                (NPC_PROFESSOR_PUTRICIDE_LIKE_CPP, 5) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_PUTRICIDE_MUTATED_PLAGUE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::CurrentVictim,
                        triggered: false,
                    })
                }
                (NPC_PROFESSOR_PUTRICIDE_LIKE_CPP, 6) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_PUTRICIDE_UNBOUND_PLAGUE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    })
                }
                // Sindragosa
                (NPC_SINDRAGOSA_LIKE_CPP, 1) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_SINDRAGOSA_FROST_BREATH_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::CurrentVictim,
                        triggered: false,
                    })
                }
                (NPC_SINDRAGOSA_LIKE_CPP, 2) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_SINDRAGOSA_UNCHAINED_MAGIC_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    })
                }
                (NPC_SINDRAGOSA_LIKE_CPP, 3) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_SINDRAGOSA_ICY_GRIP_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_SINDRAGOSA_BLISTERING_COLD_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                }
                (NPC_SINDRAGOSA_LIKE_CPP, 4) if (self.stage_flags & 0x01) != 0 => {
                    self.phase = 2;
                    actions.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    self.schedule(6, 46_000, None, 0x02);
                }
                (NPC_SINDRAGOSA_LIKE_CPP, 5) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_SINDRAGOSA_FROST_BEACON_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    })
                }
                (NPC_SINDRAGOSA_LIKE_CPP, 6) => {
                    self.phase = 1;
                    actions.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                }
                // Flame Leviathan
                (NPC_FLAME_LEVIATHAN_LIKE_CPP, 1) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_FL_FLAME_VENTS_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    })
                }
                (NPC_FLAME_LEVIATHAN_LIKE_CPP, 2) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_FL_GATHERING_SPEED_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    })
                }
                (NPC_FLAME_LEVIATHAN_LIKE_CPP, 3) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_FL_BATTERING_RAM_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::CurrentVictim,
                        triggered: false,
                    })
                }
                // Mimiron
                (NPC_MIMIRON_LIKE_CPP, 1) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MIMIRON_PLASMA_BLAST_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                (NPC_MIMIRON_LIKE_CPP, 2) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MIMIRON_SHOCK_BLAST_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                (NPC_MIMIRON_LIKE_CPP, 3) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MIMIRON_LASER_BARRAGE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                (NPC_MIMIRON_LIKE_CPP, 4) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MIMIRON_ROCKET_STRIKE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                (NPC_MIMIRON_LIKE_CPP, 5) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MIMIRON_PLASMA_BALL_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                // Thorim
                (NPC_THORIM_LIKE_CPP, 1) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_THORIM_STORMHAMMER_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                (NPC_THORIM_LIKE_CPP, 2) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_THORIM_UNBALANCING_STRIKE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                (NPC_THORIM_LIKE_CPP, 3) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_THORIM_CHAIN_LIGHTNING_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                (NPC_THORIM_LIKE_CPP, 4) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_THORIM_LIGHTNING_CHARGE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                (NPC_THORIM_LIKE_CPP, 5) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_THORIM_SIF_BLIZZARD_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                // Freya
                (NPC_FREYA_LIKE_CPP, 1) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_FREYA_SUNBEAM_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                (NPC_FREYA_LIKE_CPP, 2) => {
                    self.resource_or_stacks = self.resource_or_stacks.saturating_sub(25);
                    actions.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_FREYA_DETONATING_LASHER_LIKE_CPP,
                        count: 10,
                    });
                    if self.resource_or_stacks == 0 {
                        self.phase = 2;
                        actions.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    }
                }
                _ => {}
            }
        }
        actions
    }

    pub fn on_evade_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.in_combat = false;
        self.phase = 1;
        self.stage_flags = 0;
        self.timers.clear();
        vec![BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id,
            boss_id: self.boss_id,
            state: EncounterStateLikeCpp::Fail,
        }]
    }

    pub fn on_death_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.in_combat = false;
        self.defeated = true;
        self.timers.clear();
        vec![
            BossEncounterActionLikeCpp::Talk { text_id: 2 },
            BossEncounterActionLikeCpp::SetInstanceBossState {
                map_id: self.map_id,
                boss_id: self.boss_id,
                state: EncounterStateLikeCpp::Done,
            },
        ]
    }
}
