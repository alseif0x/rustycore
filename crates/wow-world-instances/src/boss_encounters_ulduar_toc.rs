// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.43 concrete WotLK 3.4.3 Ulduar, Trial of the Crusader, and
//! Ruby Sanctum raid boss encounter scripts wired to canonical `InstanceScript`
//! boss states and live `Map` doors (L15 / #48).
//!
//! C++ 3.4.3 references (`/home/server/woltk-trinity-legacy/src/server/scripts/Northrend/`):
//! - Ulduar: `boss_xt002.cpp`, `boss_yogg_saron.cpp`, `boss_algalon_the_observer.cpp`
//! - Trial of the Crusader: `boss_lord_jaraxxus.cpp`, `boss_anubarak_trial.cpp`
//! - Ruby Sanctum: `boss_halion.cpp`

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
};
use crate::instance_blueprints::{
    INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP, INSTANCE_MAP_ULDUAR_LIKE_CPP,
};
use crate::instance_blueprints_more::INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP;
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 Creature Entries & Boss Slots ──────────────────────

pub const NPC_XT002_DECONSTRUCTOR_LIKE_CPP: u32 = 33_293;
pub const BOSS_ID_XT002_LIKE_CPP: u32 = 3;

pub const NPC_YOGG_SARON_LIKE_CPP: u32 = 33_288;
pub const BOSS_ID_YOGG_SARON_LIKE_CPP: u32 = 12;

pub const NPC_ALGALON_THE_OBSERVER_LIKE_CPP: u32 = 32_871;
pub const BOSS_ID_ALGALON_LIKE_CPP: u32 = 13;

pub const NPC_LORD_JARAXXUS_LIKE_CPP: u32 = 34_780;
pub const BOSS_ID_LORD_JARAXXUS_LIKE_CPP: u32 = 1;

pub const NPC_ANUBARAK_TRIAL_LIKE_CPP: u32 = 34_564;
pub const BOSS_ID_ANUBARAK_TRIAL_LIKE_CPP: u32 = 5;

pub const NPC_HALION_LIKE_CPP: u32 = 39_863;
pub const BOSS_ID_HALION_LIKE_CPP: u32 = 3;

// ── XT-002 Deconstructor (boss_xt002.cpp) ────────────────────────────────────

pub const SPELL_XT_TYMPANIC_TANTRUM_LIKE_CPP: u32 = 62_776;
pub const SPELL_XT_SEARING_LIGHT_LIKE_CPP: u32 = 63_018;
pub const SPELL_XT_GRAVITY_BOMB_LIKE_CPP: u32 = 63_024;
pub const SPELL_XT_EXPOSED_HEART_LIKE_CPP: u32 = 63_849;
pub const SPELL_XT_HEARTBREAK_LIKE_CPP: u32 = 65_737;
pub const SPELL_XT_SUMMON_LIFE_SPARK_LIKE_CPP: u32 = 64_210;
pub const SPELL_XT_SUMMON_VOID_ZONE_LIKE_CPP: u32 = 64_203;
pub const SPELL_XT_ENRAGE_LIKE_CPP: u32 = 26_662;

// ── Yogg-Saron (boss_yogg_saron.cpp) ─────────────────────────────────────────

pub const SPELL_YOGG_SUMMON_GUARDIAN_LIKE_CPP: u32 = 62_978;
pub const SPELL_YOGG_SARAS_FERVOR_LIKE_CPP: u32 = 63_138;
pub const SPELL_YOGG_PHASE_2_TRANSFORM_LIKE_CPP: u32 = 65_157;
pub const SPELL_YOGG_PSYCHOSIS_LIKE_CPP: u32 = 63_795;
pub const SPELL_YOGG_MALADY_OF_THE_MIND_LIKE_CPP: u32 = 63_830;
pub const SPELL_YOGG_BRAIN_LINK_LIKE_CPP: u32 = 63_802;
pub const SPELL_YOGG_CRUSHER_TENTACLE_LIKE_CPP: u32 = 64_139;
pub const SPELL_YOGG_CORRUPTOR_TENTACLE_LIKE_CPP: u32 = 64_143;
pub const SPELL_YOGG_INDUCE_MADNESS_LIKE_CPP: u32 = 64_059;
pub const SPELL_YOGG_PHASE_3_TRANSFORM_LIKE_CPP: u32 = 63_895;
pub const SPELL_YOGG_LUNATIC_GAZE_LIKE_CPP: u32 = 64_163;
pub const SPELL_YOGG_DEAFENING_ROAR_LIKE_CPP: u32 = 64_189;
pub const SPELL_YOGG_IMMORTAL_GUARDIAN_LIKE_CPP: u32 = 64_158;
pub const SPELL_YOGG_EXTINGUISH_ALL_LIFE_LIKE_CPP: u32 = 64_166;

// ── Algalon the Observer (boss_algalon_the_observer.cpp) ─────────────────────

pub const SPELL_ALGALON_QUANTUM_STRIKE_LIKE_CPP: u32 = 64_395;
pub const SPELL_ALGALON_PHASE_PUNCH_LIKE_CPP: u32 = 64_412;
pub const SPELL_ALGALON_COSMIC_SMASH_LIKE_CPP: u32 = 62_301;
pub const SPELL_ALGALON_BIG_BANG_LIKE_CPP: u32 = 64_443;
pub const SPELL_ALGALON_ASCEND_TO_HEAVENS_LIKE_CPP: u32 = 64_487;
pub const SPELL_ALGALON_DARK_MATTER_LIKE_CPP: u32 = 64_450;
pub const NPC_ALGALON_COLLAPSING_STAR_LIKE_CPP: u32 = 32_955;

// ── Lord Jaraxxus (boss_lord_jaraxxus.cpp) ───────────────────────────────────

pub const SPELL_JARAXXUS_FEL_FIREBALL_LIKE_CPP: u32 = 66_532;
pub const SPELL_JARAXXUS_FEL_LIGHTNING_LIKE_CPP: u32 = 66_528;
pub const SPELL_JARAXXUS_INCINERATE_FLESH_LIKE_CPP: u32 = 66_237;
pub const SPELL_JARAXXUS_NETHER_POWER_LIKE_CPP: u32 = 66_228;
pub const SPELL_JARAXXUS_LEGION_FLAME_LIKE_CPP: u32 = 66_197;
pub const SPELL_JARAXXUS_NETHER_PORTAL_LIKE_CPP: u32 = 66_269;
pub const SPELL_JARAXXUS_INFERNAL_ERUPTION_LIKE_CPP: u32 = 66_258;
pub const SPELL_JARAXXUS_BERSERK_LIKE_CPP: u32 = 64_238;

// ── Anub'arak (boss_anubarak_trial.cpp) ──────────────────────────────────────

pub const SPELL_ANUB_FREEZE_SLASH_LIKE_CPP: u32 = 66_012;
pub const SPELL_ANUB_PENETRATING_COLD_LIKE_CPP: u32 = 66_013;
pub const SPELL_ANUB_SUMMON_BURROWER_LIKE_CPP: u32 = 66_332;
pub const SPELL_ANUB_SUBMERGE_LIKE_CPP: u32 = 65_981;
pub const SPELL_ANUB_EMERGE_LIKE_CPP: u32 = 65_982;
pub const SPELL_ANUB_SPIKE_CALL_LIKE_CPP: u32 = 66_169;
pub const SPELL_ANUB_SUMMON_BEATLES_LIKE_CPP: u32 = 66_339;
pub const SPELL_ANUB_LEECHING_SWARM_LIKE_CPP: u32 = 66_118;
pub const SPELL_ANUB_BERSERK_LIKE_CPP: u32 = 26_662;

// ── Halion (boss_halion.cpp) ─────────────────────────────────────────────────

pub const SPELL_HALION_FLAME_BREATH_LIKE_CPP: u32 = 74_525;
pub const SPELL_HALION_CLEAVE_LIKE_CPP: u32 = 74_524;
pub const SPELL_HALION_TAIL_LASH_LIKE_CPP: u32 = 74_531;
pub const SPELL_HALION_FIERY_COMBUSTION_LIKE_CPP: u32 = 74_562;
pub const SPELL_HALION_METEOR_STRIKE_LIKE_CPP: u32 = 74_637;
pub const SPELL_HALION_TWILIGHT_PHASING_LIKE_CPP: u32 = 74_808;
pub const SPELL_HALION_SUMMON_TWILIGHT_PORTAL_LIKE_CPP: u32 = 74_809;
pub const SPELL_HALION_DARK_BREATH_LIKE_CPP: u32 = 74_806;
pub const SPELL_HALION_SOUL_CONSUMPTION_LIKE_CPP: u32 = 74_792;
pub const SPELL_HALION_TWILIGHT_CUTTER_LIKE_CPP: u32 = 74_768;
pub const SPELL_HALION_TWILIGHT_DIVISION_LIKE_CPP: u32 = 75_063;
pub const SPELL_HALION_BERSERK_LIKE_CPP: u32 = 26_662;

#[derive(Debug, Clone, Copy)]
struct Tier2BossTimer {
    event_id: u16,
    remaining_ms: u32,
    repeat_ms: Option<u32>,
    phase_mask: u8,
}

/// Concrete Ulduar / Trial of the Crusader / Ruby Sanctum raid boss state machine.
#[derive(Debug, Clone)]
pub struct WotlkTier2BossEncounterLikeCpp {
    pub creature_entry: u32,
    pub map_id: u16,
    pub boss_id: u32,
    pub difficulty: RaidDifficultyLikeCpp,
    pub engaged: bool,
    pub phase: u8,
    pub hard_mode: bool,
    pub heart_exposures_done: u8,
    timers: Vec<Tier2BossTimer>,
}

impl WotlkTier2BossEncounterLikeCpp {
    #[must_use]
    pub fn for_creature_entry_like_cpp(
        creature_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        let (map_id, boss_id) = match creature_entry {
            NPC_XT002_DECONSTRUCTOR_LIKE_CPP => {
                (INSTANCE_MAP_ULDUAR_LIKE_CPP, BOSS_ID_XT002_LIKE_CPP)
            }
            NPC_YOGG_SARON_LIKE_CPP => (INSTANCE_MAP_ULDUAR_LIKE_CPP, BOSS_ID_YOGG_SARON_LIKE_CPP),
            NPC_ALGALON_THE_OBSERVER_LIKE_CPP => {
                (INSTANCE_MAP_ULDUAR_LIKE_CPP, BOSS_ID_ALGALON_LIKE_CPP)
            }
            NPC_LORD_JARAXXUS_LIKE_CPP => (
                INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
                BOSS_ID_LORD_JARAXXUS_LIKE_CPP,
            ),
            NPC_ANUBARAK_TRIAL_LIKE_CPP => (
                INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
                BOSS_ID_ANUBARAK_TRIAL_LIKE_CPP,
            ),
            NPC_HALION_LIKE_CPP => (INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP, BOSS_ID_HALION_LIKE_CPP),
            _ => return None,
        };
        Some(Self {
            creature_entry,
            map_id,
            boss_id,
            difficulty,
            engaged: false,
            phase: 0,
            hard_mode: false,
            heart_exposures_done: 0,
            timers: Vec::new(),
        })
    }

    fn schedule(&mut self, event_id: u16, delay_ms: u32, repeat_ms: Option<u32>, phase_mask: u8) {
        self.timers.push(Tier2BossTimer {
            event_id,
            remaining_ms: delay_ms,
            repeat_ms,
            phase_mask,
        });
    }

    /// Engage the boss (`BossAI::JustEngagedWith`) and set `InstanceScript` boss state `InProgress`.
    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.timers.clear();
        self.engaged = true;
        self.phase = 1;
        self.hard_mode = false;
        self.heart_exposures_done = 0;

        let mut out = vec![BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id,
            boss_id: self.boss_id,
            state: EncounterStateLikeCpp::InProgress,
        }];

        match self.creature_entry {
            NPC_XT002_DECONSTRUCTOR_LIKE_CPP => {
                out.push(BossEncounterActionLikeCpp::Talk { text_id: 0 });
                self.schedule(1, 20_000, Some(20_000), 1); // Searing Light
                self.schedule(2, 20_000, Some(20_000), 1); // Gravity Bomb
                self.schedule(3, 60_000, Some(60_000), 1); // Tympanic Tantrum
                self.schedule(99, 600_000, None, 0xFF); // Berserk (10 min)
            }
            NPC_YOGG_SARON_LIKE_CPP => {
                out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                self.schedule(1, 10_000, Some(15_000), 1); // Guardian of Yogg-Saron
                self.schedule(2, 12_000, Some(12_000), 1); // Sara's Fervor
                self.schedule(99, 900_000, None, 0xFF); // Extinguish All Life (15 min)
            }
            NPC_ALGALON_THE_OBSERVER_LIKE_CPP => {
                out.push(BossEncounterActionLikeCpp::Talk { text_id: 4 });
                self.schedule(1, 3_200, Some(3_200), 0xFF); // Quantum Strike
                self.schedule(2, 15_500, Some(15_500), 0xFF); // Phase Punch
                self.schedule(3, 25_000, Some(25_000), 0xFF); // Cosmic Smash
                self.schedule(4, 90_000, Some(90_000), 0xFF); // Big Bang
                self.schedule(5, 15_000, Some(60_000), 1); // Collapsing Stars (Phase 1 only)
                self.schedule(99, 360_000, None, 0xFF); // Ascend to the Heavens (6 min)
            }
            NPC_LORD_JARAXXUS_LIKE_CPP => {
                out.push(BossEncounterActionLikeCpp::Talk { text_id: 1 });
                self.schedule(1, 5_000, Some(10_000), 0xFF); // Fel Fireball
                self.schedule(2, 10_000, Some(10_000), 0xFF); // Fel Lightning
                self.schedule(3, 20_000, Some(20_000), 0xFF); // Incinerate Flesh
                self.schedule(4, 25_000, Some(40_000), 0xFF); // Nether Power
                self.schedule(5, 30_000, Some(30_000), 0xFF); // Legion Flame
                self.schedule(6, 20_000, Some(120_000), 0xFF); // Nether Portal
                self.schedule(7, 80_000, Some(120_000), 0xFF); // Infernal Eruption
                self.schedule(99, 600_000, None, 0xFF); // Berserk (10 min)
            }
            NPC_ANUBARAK_TRIAL_LIKE_CPP => {
                out.push(BossEncounterActionLikeCpp::Talk { text_id: 1 });
                out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                self.schedule(1, 15_000, Some(20_000), 0b101); // Freeze Slash (P1 & P3)
                self.schedule(2, 20_000, Some(18_000), 0b101); // Penetrating Cold (P1 & P3)
                self.schedule(3, 10_000, Some(45_000), 1); // Nerubian Burrower (P1)
                self.schedule(4, 80_000, None, 1); // Submerge -> Phase 2
                self.schedule(99, 600_000, None, 0xFF); // Berserk (10 min)
            }
            NPC_HALION_LIKE_CPP => {
                out.push(BossEncounterActionLikeCpp::Talk { text_id: 2 });
                out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                self.schedule(1, 10_000, Some(18_000), 0b101); // Flame Breath (P1 & P3)
                self.schedule(2, 8_000, Some(10_000), 0b101); // Cleave (P1 & P3)
                self.schedule(3, 10_000, Some(10_000), 0xFF); // Tail Lash (all phases)
                self.schedule(4, 15_000, Some(25_000), 0b101); // Fiery Combustion (P1 & P3)
                self.schedule(5, 20_000, Some(40_000), 0b101); // Meteor Strike (P1 & P3)
                self.schedule(99, 480_000, None, 0xFF); // Berserk (8 min)
            }
            _ => {}
        }

        out
    }

    /// Trigger XT-002 Hard Mode (`ACTION_ENTER_HARD_MODE`) when Heart of the Deconstructor dies.
    pub fn trigger_xt002_hard_mode_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.creature_entry != NPC_XT002_DECONSTRUCTOR_LIKE_CPP || !self.engaged {
            return Vec::new();
        }
        self.hard_mode = true;
        self.phase = 1;
        vec![
            BossEncounterActionLikeCpp::CastSpell {
                spell_id: SPELL_XT_HEARTBREAK_LIKE_CPP,
                target: BossSpellTargetLikeCpp::SelfUnit,
                triggered: true,
            },
            BossEncounterActionLikeCpp::EnterPhase { phase: 1 },
        ]
    }

    /// Transition Yogg-Saron from Phase 1 (Sara) into Phase 2 (Brain Room & Tentacles)
    /// once 8 Guardians of Yogg-Saron have exploded on Sara.
    pub fn advance_yogg_phase_two_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.creature_entry != NPC_YOGG_SARON_LIKE_CPP || !self.engaged || self.phase != 1 {
            return Vec::new();
        }
        self.phase = 2;
        self.schedule(10, 5_000, Some(5_000), 2); // Psychosis
        self.schedule(11, 18_000, Some(18_000), 2); // Malady of the Mind
        self.schedule(12, 23_000, Some(23_000), 2); // Brain Link
        self.schedule(13, 15_000, Some(55_000), 2); // Crusher Tentacle
        self.schedule(14, 10_000, Some(20_000), 2); // Corruptor Tentacle
        self.schedule(15, 60_000, Some(90_000), 2); // Induce Madness (Brain Portal)
        vec![
            BossEncounterActionLikeCpp::EnterPhase { phase: 2 },
            BossEncounterActionLikeCpp::CastSpell {
                spell_id: SPELL_YOGG_PHASE_2_TRANSFORM_LIKE_CPP,
                target: BossSpellTargetLikeCpp::SelfUnit,
                triggered: true,
            },
        ]
    }

    pub fn on_evade_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.timers.clear();
        self.engaged = false;
        self.phase = 0;
        self.hard_mode = false;
        self.heart_exposures_done = 0;
        vec![BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id,
            boss_id: self.boss_id,
            state: EncounterStateLikeCpp::Fail,
        }]
    }

    pub fn on_death_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.timers.clear();
        self.engaged = false;
        vec![BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id,
            boss_id: self.boss_id,
            state: EncounterStateLikeCpp::Done,
        }]
    }

    /// Advance combat timers and HP-threshold phase transitions.
    pub fn tick_like_cpp(
        &mut self,
        diff_ms: u32,
        health_pct: u8,
    ) -> Vec<BossEncounterActionLikeCpp> {
        if !self.engaged {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.check_hp_thresholds(health_pct, &mut out);

        let active_bit = if self.phase == 0 {
            0xFF
        } else {
            1u8.wrapping_shl(u32::from(self.phase.saturating_sub(1)))
        };
        let mut fired = Vec::new();
        let mut i = 0;
        while i < self.timers.len() {
            let phase_ok = self.timers[i].phase_mask == 0xFF
                || (self.timers[i].phase_mask & active_bit) != 0;
            if !phase_ok {
                i += 1;
                continue;
            }
            if self.timers[i].remaining_ms > diff_ms {
                self.timers[i].remaining_ms -= diff_ms;
                i += 1;
                continue;
            }
            let ev = self.timers[i].event_id;
            fired.push(ev);
            if let Some(repeat) = self.timers[i].repeat_ms {
                self.timers[i].remaining_ms = repeat;
                i += 1;
            } else {
                self.timers.remove(i);
            }
        }

        for ev in fired {
            self.dispatch_event(ev, &mut out);
        }
        out
    }

    fn check_hp_thresholds(&mut self, health_pct: u8, out: &mut Vec<BossEncounterActionLikeCpp>) {
        match self.creature_entry {
            NPC_XT002_DECONSTRUCTOR_LIKE_CPP => {
                if !self.hard_mode && self.phase == 1 {
                    let threshold = match self.heart_exposures_done {
                        0 => 75,
                        1 => 50,
                        2 => 25,
                        _ => 0,
                    };
                    if threshold > 0 && health_pct <= threshold {
                        self.heart_exposures_done += 1;
                        self.phase = 2;
                        out.push(BossEncounterActionLikeCpp::Talk { text_id: 1 });
                        out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                        out.push(BossEncounterActionLikeCpp::CastSpell {
                            spell_id: SPELL_XT_EXPOSED_HEART_LIKE_CPP,
                            target: BossSpellTargetLikeCpp::SelfUnit,
                            triggered: true,
                        });
                        self.schedule(10, 30_000, None, 2); // Heart closes after 30s
                    }
                }
            }
            NPC_YOGG_SARON_LIKE_CPP => {
                // Phase 3 triggers once Yogg-Saron Brain drops to <= 30% HP.
                if self.phase == 2 && health_pct <= 30 {
                    self.phase = 3;
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 3 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_YOGG_PHASE_3_TRANSFORM_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                    self.schedule(20, 12_000, Some(12_000), 4); // Lunatic Gaze
                    self.schedule(21, 15_000, Some(15_000), 4); // Immortal Guardian
                    if self.difficulty.is_25_man() {
                        self.schedule(22, 30_000, Some(30_000), 4); // Deafening Roar (25-man)
                    }
                }
            }
            NPC_ALGALON_THE_OBSERVER_LIKE_CPP => {
                if self.phase == 1 && health_pct <= 20 {
                    self.phase = 2;
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 11 });
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_ALGALON_DARK_MATTER_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
            }
            NPC_ANUBARAK_TRIAL_LIKE_CPP => {
                if self.phase == 1 && health_pct <= 30 {
                    self.phase = 3;
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 5 });
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 3 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_ANUB_LEECHING_SWARM_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                }
            }
            NPC_HALION_LIKE_CPP => {
                if self.phase == 1 && health_pct <= 75 {
                    self.phase = 2;
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 4 });
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_HALION_TWILIGHT_PHASING_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_HALION_SUMMON_TWILIGHT_PORTAL_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                    self.schedule(10, 12_000, Some(18_000), 0b110); // Dark Breath (P2 & P3)
                    self.schedule(11, 15_000, Some(25_000), 0b110); // Soul Consumption (P2 & P3)
                    self.schedule(12, 30_000, Some(30_000), 0b110); // Twilight Cutter (P2 & P3)
                } else if self.phase == 2 && health_pct <= 50 {
                    self.phase = 3;
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 2 });
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 3 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_HALION_TWILIGHT_DIVISION_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
            }
            _ => {}
        }
    }

    fn dispatch_event(&mut self, event_id: u16, out: &mut Vec<BossEncounterActionLikeCpp>) {
        match self.creature_entry {
            NPC_XT002_DECONSTRUCTOR_LIKE_CPP => match event_id {
                1 => {
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_XT_SEARING_LIGHT_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    });
                    if self.hard_mode {
                        out.push(BossEncounterActionLikeCpp::CastSpell {
                            spell_id: SPELL_XT_SUMMON_LIFE_SPARK_LIKE_CPP,
                            target: BossSpellTargetLikeCpp::RandomPlayer,
                            triggered: true,
                        });
                    }
                }
                2 => {
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_XT_GRAVITY_BOMB_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    });
                    if self.hard_mode {
                        out.push(BossEncounterActionLikeCpp::CastSpell {
                            spell_id: SPELL_XT_SUMMON_VOID_ZONE_LIKE_CPP,
                            target: BossSpellTargetLikeCpp::RandomPlayer,
                            triggered: true,
                        });
                    }
                }
                3 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_XT_TYMPANIC_TANTRUM_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                10 => {
                    self.phase = 1;
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 2 });
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                }
                99 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_XT_ENRAGE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                _ => {}
            },
            NPC_YOGG_SARON_LIKE_CPP => match event_id {
                1 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_SUMMON_GUARDIAN_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                2 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_SARAS_FERVOR_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                10 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_PSYCHOSIS_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                11 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_MALADY_OF_THE_MIND_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                12 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_BRAIN_LINK_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                13 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_CRUSHER_TENTACLE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                14 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_CORRUPTOR_TENTACLE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                15 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_INDUCE_MADNESS_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                20 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_LUNATIC_GAZE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                21 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_IMMORTAL_GUARDIAN_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                22 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_DEAFENING_ROAR_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                99 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_YOGG_EXTINGUISH_ALL_LIFE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                _ => {}
            },
            NPC_ALGALON_THE_OBSERVER_LIKE_CPP => match event_id {
                1 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ALGALON_QUANTUM_STRIKE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                2 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ALGALON_PHASE_PUNCH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                3 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ALGALON_COSMIC_SMASH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                4 => {
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 7 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_ALGALON_BIG_BANG_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                }
                5 => out.push(BossEncounterActionLikeCpp::SummonCreature {
                    entry: NPC_ALGALON_COLLAPSING_STAR_LIKE_CPP,
                    count: 4,
                }),
                99 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ALGALON_ASCEND_TO_HEAVENS_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                _ => {}
            },
            NPC_LORD_JARAXXUS_LIKE_CPP => match event_id {
                1 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_JARAXXUS_FEL_FIREBALL_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                2 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_JARAXXUS_FEL_LIGHTNING_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                3 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_JARAXXUS_INCINERATE_FLESH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                4 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_JARAXXUS_NETHER_POWER_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                5 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_JARAXXUS_LEGION_FLAME_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                6 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_JARAXXUS_NETHER_PORTAL_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                7 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_JARAXXUS_INFERNAL_ERUPTION_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                99 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_JARAXXUS_BERSERK_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                _ => {}
            },
            NPC_ANUBARAK_TRIAL_LIKE_CPP => match event_id {
                1 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ANUB_FREEZE_SLASH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                2 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ANUB_PENETRATING_COLD_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                3 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ANUB_SUMMON_BURROWER_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                4 => {
                    self.phase = 2;
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_ANUB_SUBMERGE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                    self.schedule(10, 5_000, Some(15_000), 2); // Pursuing Spikes
                    self.schedule(11, 10_000, Some(12_000), 2); // Swarm Scarabs
                    self.schedule(12, 60_000, None, 2); // Emerge after 60s
                }
                10 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ANUB_SPIKE_CALL_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                11 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ANUB_SUMMON_BEATLES_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                12 => {
                    self.phase = 1;
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_ANUB_EMERGE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                    self.schedule(4, 80_000, None, 1); // Next Submerge
                }
                99 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ANUB_BERSERK_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                _ => {}
            },
            NPC_HALION_LIKE_CPP => match event_id {
                1 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_HALION_FLAME_BREATH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                2 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_HALION_CLEAVE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                3 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_HALION_TAIL_LASH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                4 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_HALION_FIERY_COMBUSTION_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                5 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_HALION_METEOR_STRIKE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                10 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_HALION_DARK_BREATH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                11 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_HALION_SOUL_CONSUMPTION_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                12 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_HALION_TWILIGHT_CUTTER_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                99 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_HALION_BERSERK_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                _ => {}
            },
            _ => {}
        }
    }
}
