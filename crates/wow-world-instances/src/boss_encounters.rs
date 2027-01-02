// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.42 concrete WotLK 3.4.3 raid boss encounter scripts wired to
//! canonical `InstanceScript` boss states, live `Map` doors, and encounter
//! achievements (L15 / #48).
//!
//! C++ 3.4.3 references (`/home/server/woltk-trinity-legacy/src/server/scripts/Northrend/`):
//! - Naxxramas: `boss_patchwerk.cpp`, `boss_kelthuzad.cpp`
//! - Icecrown Citadel: `boss_lord_marrowgar.cpp`, `boss_the_lich_king.cpp`
//! - Obsidian Sanctum: `boss_sartharion.cpp`

use wow_map::Map;

use crate::instance_blueprints::{
    INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, INSTANCE_MAP_NAXXRAMAS_LIKE_CPP,
};
use crate::instance_blueprints_more::INSTANCE_MAP_OBSIDIAN_SANCTUM_LIKE_CPP;
use crate::instance_script::{
    EncounterStateLikeCpp, SetBossStateOutcomeLikeCpp,
    instance_script_set_boss_state_on_map_like_cpp,
};

// ── Canonical WotLK 3.4.3 Boss Creature Entries ──────────────────────────────

pub const NPC_PATCHWERK_LIKE_CPP: u32 = 16_028;
pub const NPC_KEL_THUZAD_LIKE_CPP: u32 = 15_990;
pub const NPC_LORD_MARROWGAR_LIKE_CPP: u32 = 36_612;
pub const NPC_THE_LICH_KING_LIKE_CPP: u32 = 36_597;
pub const NPC_SARTHARION_LIKE_CPP: u32 = 28_860;

// ── Patchwerk (Naxxramas, BOSS_PATCHWERK = 6) ────────────────────────────────

pub const BOSS_ID_PATCHWERK_LIKE_CPP: u32 = 6;
pub const SPELL_PATCHWERK_HATEFUL_STRIKE_10_LIKE_CPP: u32 = 28_308;
pub const SPELL_PATCHWERK_HATEFUL_STRIKE_25_LIKE_CPP: u32 = 59_192;
pub const SPELL_PATCHWERK_FRENZY_LIKE_CPP: u32 = 28_131;
pub const SPELL_PATCHWERK_BERSERK_LIKE_CPP: u32 = 26_662;
pub const SPELL_PATCHWERK_SLIME_BOLT_LIKE_CPP: u32 = 32_309;
pub const EVENT_MAKE_QUICK_WERK_START_LIKE_CPP: u32 = 10_286;

// ── Kel'Thuzad (Naxxramas, BOSS_KELTHUZAD = 14) ──────────────────────────────

pub const BOSS_ID_KELTHUZAD_LIKE_CPP: u32 = 14;
pub const SPELL_KT_VISUAL_CHANNEL_LIKE_CPP: u32 = 29_423;
pub const SPELL_KT_FROSTBOLT_SINGLE_LIKE_CPP: u32 = 28_478;
pub const SPELL_KT_FROSTBOLT_VOLLEY_LIKE_CPP: u32 = 28_479;
pub const SPELL_KT_SHADOW_FISSURE_LIKE_CPP: u32 = 27_810;
pub const SPELL_KT_DETONATE_MANA_LIKE_CPP: u32 = 27_819;
pub const SPELL_KT_FROST_BLAST_LIKE_CPP: u32 = 27_808;
pub const SPELL_KT_CHAINS_LIKE_CPP: u32 = 28_410;
pub const NPC_KT_SKELETON_LIKE_CPP: u32 = 16_427;
pub const NPC_KT_ABOMINATION_LIKE_CPP: u32 = 16_428;
pub const NPC_KT_BANSHEE_LIKE_CPP: u32 = 16_429;
pub const NPC_KT_GUARDIAN_OF_ICECROWN_LIKE_CPP: u32 = 16_441;

// ── Lord Marrowgar (Icecrown Citadel, DATA_LORD_MARROWGAR = 0) ───────────────

pub const BOSS_ID_LORD_MARROWGAR_LIKE_CPP: u32 = 0;
pub const SPELL_MARROWGAR_BONE_SLICE_LIKE_CPP: u32 = 69_055;
pub const SPELL_MARROWGAR_BONE_STORM_LIKE_CPP: u32 = 69_076;
pub const SPELL_MARROWGAR_BONE_SPIKE_GRAVEYARD_LIKE_CPP: u32 = 69_057;
pub const SPELL_MARROWGAR_COLDFLAME_NORMAL_LIKE_CPP: u32 = 69_140;
pub const SPELL_MARROWGAR_COLDFLAME_BONESTORM_LIKE_CPP: u32 = 72_705;
pub const SPELL_ICC_BERSERK_LIKE_CPP: u32 = 26_662;

// ── The Lich King (Icecrown Citadel, DATA_THE_LICH_KING = 11) ────────────────

pub const BOSS_ID_THE_LICH_KING_LIKE_CPP: u32 = 11;
pub const SPELL_LK_SUMMON_SHAMBLING_HORROR_LIKE_CPP: u32 = 70_372;
pub const SPELL_LK_SUMMON_DRUDGE_GHOULS_LIKE_CPP: u32 = 70_358;
pub const SPELL_LK_INFEST_LIKE_CPP: u32 = 70_541;
pub const SPELL_LK_NECROTIC_PLAGUE_10N_LIKE_CPP: u32 = 70_337;
pub const SPELL_LK_NECROTIC_PLAGUE_25N_LIKE_CPP: u32 = 73_912;
pub const SPELL_LK_NECROTIC_PLAGUE_10H_LIKE_CPP: u32 = 73_913;
pub const SPELL_LK_NECROTIC_PLAGUE_25H_LIKE_CPP: u32 = 73_914;
pub const SPELL_LK_SHADOW_TRAP_LIKE_CPP: u32 = 73_539;
pub const SPELL_LK_REMORSELESS_WINTER_1_LIKE_CPP: u32 = 68_981;
pub const SPELL_LK_REMORSELESS_WINTER_2_LIKE_CPP: u32 = 72_259;
pub const SPELL_LK_PAIN_AND_SUFFERING_LIKE_CPP: u32 = 72_133;
pub const SPELL_LK_SUMMON_ICE_SPHERE_LIKE_CPP: u32 = 69_104;
pub const SPELL_LK_RAGING_SPIRIT_LIKE_CPP: u32 = 69_200;
pub const SPELL_LK_QUAKE_LIKE_CPP: u32 = 72_262;
pub const SPELL_LK_DEFILE_LIKE_CPP: u32 = 72_762;
pub const SPELL_LK_SUMMON_VALKYR_LIKE_CPP: u32 = 69_037;
pub const SPELL_LK_SOUL_REAPER_LIKE_CPP: u32 = 69_409;
pub const SPELL_LK_VILE_SPIRITS_LIKE_CPP: u32 = 70_498;
pub const SPELL_LK_HARVEST_SOUL_NORMAL_LIKE_CPP: u32 = 68_980;
pub const SPELL_LK_HARVEST_SOULS_HEROIC_LIKE_CPP: u32 = 73_654;
pub const SPELL_LK_FURY_OF_FROSTMOURNE_LIKE_CPP: u32 = 72_350;
pub const SPELL_LK_FURY_OF_FROSTMOURNE_NO_REZ_LIKE_CPP: u32 = 72_351;
pub const SPELL_LK_RAISE_DEAD_LIKE_CPP: u32 = 71_769;
pub const SPELL_LK_SUMMON_BROKEN_FROSTMOURNE_3_LIKE_CPP: u32 = 73_017;
pub const SPELL_LK_SOUL_BARRAGE_LIKE_CPP: u32 = 72_305;
pub const SPELL_LK_MASS_RESURRECTION_LIKE_CPP: u32 = 72_429;

// ── Sartharion (Obsidian Sanctum, DATA_SARTHARION = 0) ───────────────────────

pub const BOSS_ID_SARTHARION_LIKE_CPP: u32 = 0;
pub const SPELL_SARTHARION_BERSERK_LIKE_CPP: u32 = 61_632;
pub const SPELL_SARTHARION_CLEAVE_LIKE_CPP: u32 = 56_909;
pub const SPELL_SARTHARION_FLAME_BREATH_LIKE_CPP: u32 = 56_908;
pub const SPELL_SARTHARION_TAIL_LASH_LIKE_CPP: u32 = 56_910;
pub const SPELL_SARTHARION_LAVA_STRIKE_LIKE_CPP: u32 = 57_571;
pub const SPELL_SARTHARION_PYROBUFFET_LIKE_CPP: u32 = 56_916;
pub const SPELL_POWER_OF_TENEBRON_LIKE_CPP: u32 = 61_248;
pub const SPELL_POWER_OF_SHADRON_LIKE_CPP: u32 = 58_105;
pub const SPELL_POWER_OF_VESPERON_LIKE_CPP: u32 = 61_251;
pub const NPC_FLAME_TSUNAMI_LIKE_CPP: u32 = 30_616;

/// WotLK 3.4.3 raid difficulty selector for `RAID_MODE(...)` spell/timer parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RaidDifficultyLikeCpp {
    Normal10,
    Normal25,
    Heroic10,
    Heroic25,
}

impl RaidDifficultyLikeCpp {
    #[must_use]
    pub const fn is_25_man(self) -> bool {
        matches!(self, Self::Normal25 | Self::Heroic25)
    }

    #[must_use]
    pub const fn is_heroic(self) -> bool {
        matches!(self, Self::Heroic10 | Self::Heroic25)
    }
}

/// Target selector for a boss spell cast emitted during encounter ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BossSpellTargetLikeCpp {
    SelfUnit,
    CurrentVictim,
    RandomPlayer,
    OffTankHatefulStrike,
}

/// Typed encounter action emitted by a concrete WotLK boss script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BossEncounterActionLikeCpp {
    CastSpell {
        spell_id: u32,
        target: BossSpellTargetLikeCpp,
        triggered: bool,
    },
    SummonCreature {
        entry: u32,
        count: u8,
    },
    Talk {
        text_id: u8,
    },
    TriggerGameEvent {
        event_id: u32,
    },
    EnterPhase {
        phase: u8,
    },
    SetInstanceBossState {
        map_id: u16,
        boss_id: u32,
        state: EncounterStateLikeCpp,
    },
}

#[derive(Debug, Clone, Copy)]
struct BossTimer {
    event_id: u16,
    remaining_ms: u32,
    repeat_ms: Option<u32>,
    phase_mask: u8,
}

/// Concrete WotLK raid boss combat encounter state machine.
#[derive(Debug, Clone)]
pub struct WotlkBossEncounterLikeCpp {
    pub creature_entry: u32,
    pub map_id: u16,
    pub boss_id: u32,
    pub difficulty: RaidDifficultyLikeCpp,
    pub engaged: bool,
    pub phase: u8,
    pub flag_a: bool,
    pub flag_b: bool,
    pub drakes_alive_mask: u8,
    timers: Vec<BossTimer>,
}

impl WotlkBossEncounterLikeCpp {
    /// Construct a supported WotLK raid boss encounter script by creature entry.
    #[must_use]
    pub fn for_creature_entry_like_cpp(
        creature_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        let (map_id, boss_id) = match creature_entry {
            NPC_PATCHWERK_LIKE_CPP => (INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, BOSS_ID_PATCHWERK_LIKE_CPP),
            NPC_KEL_THUZAD_LIKE_CPP => {
                (INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, BOSS_ID_KELTHUZAD_LIKE_CPP)
            }
            NPC_LORD_MARROWGAR_LIKE_CPP => (
                INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
                BOSS_ID_LORD_MARROWGAR_LIKE_CPP,
            ),
            NPC_THE_LICH_KING_LIKE_CPP => (
                INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
                BOSS_ID_THE_LICH_KING_LIKE_CPP,
            ),
            NPC_SARTHARION_LIKE_CPP => (
                INSTANCE_MAP_OBSIDIAN_SANCTUM_LIKE_CPP,
                BOSS_ID_SARTHARION_LIKE_CPP,
            ),
            _ => return None,
        };
        Some(Self {
            creature_entry,
            map_id,
            boss_id,
            difficulty,
            engaged: false,
            phase: 0,
            flag_a: false,
            flag_b: false,
            drakes_alive_mask: 0b111, // Tenebron(1) | Shadron(2) | Vesperon(4)
            timers: Vec::new(),
        })
    }

    fn schedule(&mut self, event_id: u16, delay_ms: u32, repeat_ms: Option<u32>, phase_mask: u8) {
        self.timers.push(BossTimer {
            event_id,
            remaining_ms: delay_ms,
            repeat_ms,
            phase_mask,
        });
    }

    fn clear_timers(&mut self) {
        self.timers.clear();
    }

    /// Engage the boss (`BossAI::JustEngagedWith`), scheduling initial phase timers and
    /// transitioning `InstanceScript` boss state to `InProgress`.
    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.clear_timers();
        self.engaged = true;
        self.phase = 1;
        self.flag_a = false;
        self.flag_b = false;

        let mut out = vec![BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id,
            boss_id: self.boss_id,
            state: EncounterStateLikeCpp::InProgress,
        }];

        match self.creature_entry {
            NPC_PATCHWERK_LIKE_CPP => {
                out.push(BossEncounterActionLikeCpp::Talk { text_id: 0 });
                out.push(BossEncounterActionLikeCpp::TriggerGameEvent {
                    event_id: EVENT_MAKE_QUICK_WERK_START_LIKE_CPP,
                });
                self.schedule(1, 3_600, Some(1_200), 0xFF); // EVENT_HATEFUL
                self.schedule(2, 360_000, None, 0xFF); // EVENT_BERSERK (6 min)
            }
            NPC_KEL_THUZAD_LIKE_CPP => {
                out.push(BossEncounterActionLikeCpp::Talk { text_id: 14 });
                out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_KT_VISUAL_CHANNEL_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                });
                self.schedule(1, 5_000, Some(5_000), 1); // Skeleton
                self.schedule(2, 30_000, Some(30_000), 1); // Abomination
                self.schedule(3, 30_000, Some(30_000), 1); // Banshee
                self.schedule(4, 228_000, None, 1); // Phase 2 transition (3m48s)
            }
            NPC_LORD_MARROWGAR_LIKE_CPP => {
                out.push(BossEncounterActionLikeCpp::Talk { text_id: 1 });
                self.schedule(1, 10_000, Some(1_500), 1); // Bone Slice
                self.schedule(2, 5_000, Some(5_000), 1); // Coldflame
                self.schedule(3, 15_000, Some(15_000), 1); // Bone Spike Graveyard
                self.schedule(4, 45_000, None, 1); // Bone Storm begin
                self.schedule(6, 600_000, None, 0xFF); // Berserk (10 min)
            }
            NPC_THE_LICH_KING_LIKE_CPP => {
                out.push(BossEncounterActionLikeCpp::Talk { text_id: 0 });
                out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                self.schedule(1, 15_000, Some(60_000), 1); // Shambling Horror
                self.schedule(2, 10_000, Some(20_000), 1); // Drudge Ghouls
                self.schedule(3, 22_000, Some(22_000), 1); // Infest
                self.schedule(4, 30_000, Some(30_000), 1); // Necrotic Plague
                if self.difficulty.is_heroic() {
                    self.schedule(5, 15_500, Some(15_500), 1); // Heroic Shadow Trap
                }
                self.schedule(99, 900_000, None, 0xFF); // Berserk (15 min)
            }
            NPC_SARTHARION_LIKE_CPP => {
                out.push(BossEncounterActionLikeCpp::Talk { text_id: 0 });
                self.schedule(1, 12_000, Some(12_000), 0xFF); // Flame Breath
                self.schedule(2, 15_000, Some(15_000), 0xFF); // Tail Lash
                self.schedule(3, 7_000, Some(7_000), 0xFF); // Cleave
                self.schedule(4, 30_000, Some(30_000), 0xFF); // Flame Tsunami
                self.schedule(5, 20_000, Some(20_000), 0xFF); // Lava Strike
                if (self.drakes_alive_mask & 0b001) != 0 {
                    self.schedule(6, 30_000, None, 0xFF); // Call Tenebron
                }
                if (self.drakes_alive_mask & 0b010) != 0 {
                    self.schedule(7, 75_000, None, 0xFF); // Call Shadron
                }
                if (self.drakes_alive_mask & 0b100) != 0 {
                    self.schedule(8, 120_000, None, 0xFF); // Call Vesperon
                }
                self.schedule(9, 900_000, None, 0xFF); // Hard Enrage Pyrobuffet (15 min)
            }
            _ => {}
        }

        out
    }

    /// True while The Lich King's Phase 6 Frostmourne outro is actively playing
    /// (`boss_the_lich_king.cpp:587, 873`): prevents Fury of Frostmourne's scripted raid kill
    /// from prematurely evading and soft-locking the encounter before Terenas casts Mass Resurrection.
    #[must_use]
    pub const fn blocks_evade_like_cpp(&self) -> bool {
        self.creature_entry == NPC_THE_LICH_KING_LIKE_CPP
            && self.engaged
            && self.phase == 6
            && !self.flag_b
    }

    /// Evade/wipe reset (`BossAI::EnterEvadeMode`), marking `InstanceScript` boss state `Fail`.
    pub fn on_evade_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.clear_timers();
        self.engaged = false;
        self.phase = 0;
        self.flag_a = false;
        self.flag_b = false;
        vec![BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id,
            boss_id: self.boss_id,
            state: EncounterStateLikeCpp::Fail,
        }]
    }

    /// Boss death (`BossAI::JustDied`), marking `InstanceScript` boss state `Done`.
    pub fn on_death_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.clear_timers();
        self.engaged = false;
        let death_text = match self.creature_entry {
            NPC_PATCHWERK_LIKE_CPP => 2,
            NPC_KEL_THUZAD_LIKE_CPP => 9,
            NPC_LORD_MARROWGAR_LIKE_CPP => 5,
            NPC_THE_LICH_KING_LIKE_CPP => 14,
            NPC_SARTHARION_LIKE_CPP => 6,
            _ => 0,
        };
        vec![
            BossEncounterActionLikeCpp::Talk {
                text_id: death_text,
            },
            BossEncounterActionLikeCpp::SetInstanceBossState {
                map_id: self.map_id,
                boss_id: self.boss_id,
                state: EncounterStateLikeCpp::Done,
            },
        ]
    }

    /// Advance combat timers and HP-threshold phase transitions (`BossAI::UpdateAI` / `DamageTaken`).
    pub fn tick_like_cpp(
        &mut self,
        diff_ms: u32,
        health_pct: u8,
    ) -> Vec<BossEncounterActionLikeCpp> {
        if !self.engaged {
            return Vec::new();
        }
        let mut out = Vec::new();

        // 1. HP-based phase transitions & enrages (DamageTaken parity).
        self.check_hp_thresholds(health_pct, &mut out);

        // 2. Advance active timers belonging to the current phase mask.
        let active_phase_bit = if self.phase == 0 {
            0xFF
        } else {
            1u8.wrapping_shl(u32::from(self.phase.saturating_sub(1)))
        };
        let mut fired = Vec::new();
        let mut i = 0;
        while i < self.timers.len() {
            let phase_ok = self.timers[i].phase_mask == 0xFF
                || (self.timers[i].phase_mask & active_phase_bit) != 0;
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

        for event_id in fired {
            self.dispatch_event(event_id, &mut out);
        }

        out
    }

    fn check_hp_thresholds(&mut self, health_pct: u8, out: &mut Vec<BossEncounterActionLikeCpp>) {
        match self.creature_entry {
            NPC_PATCHWERK_LIKE_CPP => {
                if !self.flag_a && health_pct <= 5 {
                    self.flag_a = true;
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 4 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_PATCHWERK_FRENZY_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
            }
            NPC_KEL_THUZAD_LIKE_CPP => {
                // Phase 3 (<= 45% HP during Phase 2): summon Guardians of Icecrown.
                if self.phase == 2 && !self.flag_a && health_pct <= 45 {
                    self.flag_a = true;
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 12 });
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 3 });
                    let guardian_count = if self.difficulty.is_25_man() { 4 } else { 2 };
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_KT_GUARDIAN_OF_ICECROWN_LIKE_CPP,
                        count: guardian_count,
                    });
                }
            }
            NPC_THE_LICH_KING_LIKE_CPP => {
                if self.phase == 1 && health_pct <= 70 {
                    self.enter_lich_king_transition(2, SPELL_LK_REMORSELESS_WINTER_1_LIKE_CPP, out);
                } else if self.phase == 3 && health_pct <= 40 {
                    self.enter_lich_king_transition(4, SPELL_LK_REMORSELESS_WINTER_2_LIKE_CPP, out);
                } else if self.phase == 5 && !self.flag_a && health_pct <= 10 {
                    self.flag_a = true;
                    self.phase = 6;
                    self.clear_timers();
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 6 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LK_FURY_OF_FROSTMOURNE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                    // C++ `boss_the_lich_king.cpp:698-706, 1068-1120, 1761`: schedule Phase 6
                    // outro dialogue, Frostmourne shatter, Soul Barrage, and Terenas Mass Resurrection
                    // so the encounter finishes cleanly instead of soft-locking.
                    let outro_bit = 1u8 << 5;
                    self.schedule(50, 2_600, None, outro_bit); // Outro Talk 1 + No-Rez aura
                    self.schedule(51, 34_600, None, outro_bit); // Outro Talk 2
                    self.schedule(52, 43_600, None, outro_bit); // Outro Talk 3
                    self.schedule(53, 70_000, None, outro_bit); // Outro Talk 4 + Raise Dead
                    self.schedule(54, 99_000, None, outro_bit); // Outro Talk 5 -> Tirion frees self
                    self.schedule(55, 125_000, None, outro_bit); // Outro Talk 6 + Shatter + Soul Barrage
                    self.schedule(56, 135_000, None, outro_bit); // Terenas Mass Resurrection + Talk 7
                    self.schedule(57, 145_000, None, outro_bit); // Outro Talk 8 -> outro finished
                }
            }
            NPC_SARTHARION_LIKE_CPP => {
                if !self.flag_a && health_pct <= 10 {
                    self.flag_a = true;
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 1 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_SARTHARION_BERSERK_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
            }
            _ => {}
        }
    }

    fn enter_lich_king_transition(
        &mut self,
        transition_phase: u8,
        winter_spell: u32,
        out: &mut Vec<BossEncounterActionLikeCpp>,
    ) {
        self.phase = transition_phase;
        let phase_bit = 1u8 << (transition_phase - 1);
        out.push(BossEncounterActionLikeCpp::EnterPhase {
            phase: transition_phase,
        });
        out.push(BossEncounterActionLikeCpp::Talk { text_id: 4 });
        out.push(BossEncounterActionLikeCpp::CastSpell {
            spell_id: winter_spell,
            target: BossSpellTargetLikeCpp::SelfUnit,
            triggered: false,
        });
        self.schedule(20, 3_500, Some(3_500), phase_bit); // Pain and Suffering
        self.schedule(21, 6_000, Some(6_000), phase_bit); // Ice Sphere
        self.schedule(22, 15_000, Some(22_000), phase_bit); // Raging Spirit
        self.schedule(23, 62_000, None, phase_bit); // Quake -> next main phase
    }

    fn dispatch_event(&mut self, event_id: u16, out: &mut Vec<BossEncounterActionLikeCpp>) {
        match self.creature_entry {
            NPC_PATCHWERK_LIKE_CPP => match event_id {
                1 => {
                    let spell_id = if self.difficulty.is_25_man() {
                        SPELL_PATCHWERK_HATEFUL_STRIKE_25_LIKE_CPP
                    } else {
                        SPELL_PATCHWERK_HATEFUL_STRIKE_10_LIKE_CPP
                    };
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id,
                        target: BossSpellTargetLikeCpp::OffTankHatefulStrike,
                        triggered: true,
                    });
                }
                2 => {
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 3 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_PATCHWERK_BERSERK_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                    self.schedule(3, 2_000, Some(2_000), 0xFF); // Slime Bolt
                }
                3 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_PATCHWERK_SLIME_BOLT_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: true,
                }),
                _ => {}
            },
            NPC_KEL_THUZAD_LIKE_CPP => match event_id {
                1 => out.push(BossEncounterActionLikeCpp::SummonCreature {
                    entry: NPC_KT_SKELETON_LIKE_CPP,
                    count: 1,
                }),
                2 => out.push(BossEncounterActionLikeCpp::SummonCreature {
                    entry: NPC_KT_ABOMINATION_LIKE_CPP,
                    count: 1,
                }),
                3 => out.push(BossEncounterActionLikeCpp::SummonCreature {
                    entry: NPC_KT_BANSHEE_LIKE_CPP,
                    count: 1,
                }),
                4 => {
                    self.phase = 2;
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 13 });
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    self.schedule(10, 8_000, Some(8_000), 2); // Frostbolt single
                    self.schedule(11, 20_000, Some(15_000), 2); // Frostbolt Volley
                    self.schedule(12, 15_000, Some(15_000), 2); // Shadow Fissure
                    self.schedule(13, 25_000, Some(25_000), 2); // Detonate Mana
                    self.schedule(14, 35_000, Some(35_000), 2); // Frost Blast
                    if self.difficulty.is_25_man() {
                        self.schedule(15, 60_000, Some(60_000), 2); // Chains
                    }
                }
                10 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_KT_FROSTBOLT_SINGLE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                11 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_KT_FROSTBOLT_VOLLEY_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                12 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_KT_SHADOW_FISSURE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                13 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_KT_DETONATE_MANA_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                14 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_KT_FROST_BLAST_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                15 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_KT_CHAINS_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                _ => {}
            },
            NPC_LORD_MARROWGAR_LIKE_CPP => match event_id {
                1 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MARROWGAR_BONE_SLICE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                2 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MARROWGAR_COLDFLAME_NORMAL_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                3 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MARROWGAR_BONE_SPIKE_GRAVEYARD_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                4 => {
                    self.phase = 2;
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 2 });
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_MARROWGAR_BONE_STORM_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                    let duration_ms = if self.difficulty.is_25_man() {
                        30_000
                    } else {
                        20_000
                    };
                    self.schedule(5, 5_000, Some(5_000), 2); // Coldflame Bone Storm
                    self.schedule(7, duration_ms, None, 2); // Bone Storm end
                }
                5 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MARROWGAR_COLDFLAME_BONESTORM_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                6 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ICC_BERSERK_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                7 => {
                    self.phase = 1;
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                    self.schedule(4, 90_000, None, 1); // Next Bone Storm
                }
                _ => {}
            },
            NPC_THE_LICH_KING_LIKE_CPP => match event_id {
                1 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_LK_SUMMON_SHAMBLING_HORROR_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                2 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_LK_SUMMON_DRUDGE_GHOULS_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                3 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_LK_INFEST_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                4 => {
                    let spell_id = match self.difficulty {
                        RaidDifficultyLikeCpp::Normal10 => SPELL_LK_NECROTIC_PLAGUE_10N_LIKE_CPP,
                        RaidDifficultyLikeCpp::Normal25 => SPELL_LK_NECROTIC_PLAGUE_25N_LIKE_CPP,
                        RaidDifficultyLikeCpp::Heroic10 => SPELL_LK_NECROTIC_PLAGUE_10H_LIKE_CPP,
                        RaidDifficultyLikeCpp::Heroic25 => SPELL_LK_NECROTIC_PLAGUE_25H_LIKE_CPP,
                    };
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id,
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    });
                }
                5 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_LK_SHADOW_TRAP_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                20 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_LK_PAIN_AND_SUFFERING_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                21 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_LK_SUMMON_ICE_SPHERE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                22 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_LK_RAGING_SPIRIT_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                23 => {
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 5 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LK_QUAKE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                    if self.phase == 2 {
                        // Enter Phase 2 (Val'kyr + Defile + Soul Reaper + Infest)
                        self.phase = 3;
                        out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 3 });
                        let bit = 1u8 << 2;
                        self.schedule(30, 38_000, Some(32_500), bit); // Defile
                        self.schedule(31, 30_000, Some(30_000), bit); // Soul Reaper
                        self.schedule(32, 20_000, Some(45_000), bit); // Summon Val'kyr
                        self.schedule(3, 14_000, Some(22_000), bit); // Infest
                    } else if self.phase == 4 {
                        // Enter Phase 3 (Vile Spirits + Harvest Soul(s) + Defile + Soul Reaper)
                        self.phase = 5;
                        out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 5 });
                        let bit = 1u8 << 4;
                        self.schedule(30, 32_500, Some(32_500), bit); // Defile
                        self.schedule(31, 30_000, Some(30_000), bit); // Soul Reaper
                        self.schedule(40, 20_000, Some(30_500), bit); // Vile Spirits
                        self.schedule(41, 14_000, Some(75_000), bit); // Harvest Soul(s)
                    }
                }
                30 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_LK_DEFILE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                31 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_LK_SOUL_REAPER_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                32 => {
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 6 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LK_SUMMON_VALKYR_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                }
                40 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_LK_VILE_SPIRITS_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                41 => {
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 7 });
                    let spell_id = if self.difficulty.is_heroic() {
                        SPELL_LK_HARVEST_SOULS_HEROIC_LIKE_CPP
                    } else {
                        SPELL_LK_HARVEST_SOUL_NORMAL_LIKE_CPP
                    };
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id,
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    });
                }
                50 => {
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 8 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LK_FURY_OF_FROSTMOURNE_NO_REZ_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
                51 => out.push(BossEncounterActionLikeCpp::Talk { text_id: 9 }),
                52 => out.push(BossEncounterActionLikeCpp::Talk { text_id: 10 }),
                53 => {
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 11 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LK_RAISE_DEAD_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                }
                54 => out.push(BossEncounterActionLikeCpp::Talk { text_id: 12 }),
                55 => {
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 13 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LK_SUMMON_BROKEN_FROSTMOURNE_3_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LK_SOUL_BARRAGE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
                56 => {
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_LK_MASS_RESURRECTION_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 15 });
                }
                57 => {
                    self.flag_b = true;
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 16 });
                }
                99 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_ICC_BERSERK_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                _ => {}
            },
            NPC_SARTHARION_LIKE_CPP => match event_id {
                1 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_SARTHARION_FLAME_BREATH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                2 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_SARTHARION_TAIL_LASH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                3 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_SARTHARION_CLEAVE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                4 => out.push(BossEncounterActionLikeCpp::SummonCreature {
                    entry: NPC_FLAME_TSUNAMI_LIKE_CPP,
                    count: 3,
                }),
                5 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_SARTHARION_LAVA_STRIKE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                6 => {
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 4 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_POWER_OF_TENEBRON_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
                7 => {
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 3 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_POWER_OF_SHADRON_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
                8 => {
                    out.push(BossEncounterActionLikeCpp::Talk { text_id: 5 });
                    out.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_POWER_OF_VESPERON_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
                9 => out.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_SARTHARION_PYROBUFFET_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                }),
                _ => {}
            },
            _ => {}
        }
    }
}

/// Apply all `SetInstanceBossState` actions emitted by a [`WotlkBossEncounterLikeCpp`]
/// directly to the live canonical `Map`'s `InstanceScript` and registered door GameObjects.
pub fn apply_boss_encounter_actions_to_map_like_cpp(
    map: &mut Map,
    actions: &[BossEncounterActionLikeCpp],
) -> Vec<(SetBossStateOutcomeLikeCpp, usize)> {
    let mut results = Vec::new();
    for action in actions {
        if let BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id,
            boss_id,
            state,
        } = *action
            && let Some(outcome) = instance_script_set_boss_state_on_map_like_cpp(
                map,
                map_id,
                map.instance_id(),
                boss_id,
                state,
            )
        {
            results.push(outcome);
        }
    }
    results
}
