// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.46 concrete WotLK 3.4.3 5-man dungeon boss encounter scripts wired to
//! canonical `InstanceScript` boss states and live `Map` doors (L15 / #48):
//! - Utgarde Keep (`574`): Ingvar the Plunderer (`boss_ingvar_the_plunderer.cpp`)
//! - Utgarde Pinnacle (`575`): King Ymiron (`boss_ymiron.cpp`)
//! - The Nexus (`576`): Keristrasza (`boss_keristrasza.cpp`)
//! - Azjol-Nerub (`601`): Anub'arak (`boss_anubarak.cpp`)
//! - Culling of Stratholme (`595`): Mal'Ganis (`boss_mal_ganis.cpp`)
//! - Halls of Reflection (`668`): Falric & Marwyn (`boss_falric.cpp`, `boss_marwyn.cpp`)

use crate::boss_encounters::{BossEncounterActionLikeCpp, BossSpellTargetLikeCpp};
use crate::instance_blueprints::{
    INSTANCE_MAP_THE_NEXUS_LIKE_CPP, INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP,
};
use crate::instance_blueprints_more::{
    INSTANCE_MAP_AZJOL_NERUB_LIKE_CPP, INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP,
    INSTANCE_MAP_HALLS_OF_REFLECTION_LIKE_CPP, INSTANCE_MAP_UTGARDE_PINNACLE_LIKE_CPP,
};
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 5-Man Boss Entries & Boss Indices ──────────────────

pub const NPC_INGVAR_LIKE_CPP: u32 = 23_954;
pub const NPC_INGVAR_UNDEAD_LIKE_CPP: u32 = 23_980;
pub const BOSS_ID_INGVAR_LIKE_CPP: u32 = 2;

pub const NPC_KING_YMIRON_LIKE_CPP: u32 = 26_861;
pub const BOSS_ID_KING_YMIRON_LIKE_CPP: u32 = 3;

pub const NPC_KERISTRASZA_LIKE_CPP: u32 = 26_723;
pub const BOSS_ID_KERISTRASZA_LIKE_CPP: u32 = 4;

pub const NPC_ANUBARAK_AZJOL_LIKE_CPP: u32 = 29_120;
pub const BOSS_ID_ANUBARAK_AZJOL_LIKE_CPP: u32 = 2;

pub const NPC_MALGANIS_LIKE_CPP: u32 = 26_533;
pub const BOSS_ID_MALGANIS_LIKE_CPP: u32 = 3;

pub const NPC_FALRIC_LIKE_CPP: u32 = 38_112;
pub const BOSS_ID_FALRIC_LIKE_CPP: u32 = 0;

pub const NPC_MARWYN_LIKE_CPP: u32 = 38_113;
pub const BOSS_ID_MARWYN_LIKE_CPP: u32 = 1;

// ── Spell Constants (exact 3.4.3 C++ IDs) ────────────────────────────────────

// Ingvar (Utgarde Keep)
pub const SPELL_INGVAR_CLEAVE_LIKE_CPP: u32 = 42_724;
pub const SPELL_INGVAR_SMASH_LIKE_CPP: u32 = 42_669;
pub const SPELL_INGVAR_STAGGERING_ROAR_LIKE_CPP: u32 = 42_708;
pub const SPELL_INGVAR_ENRAGE_LIKE_CPP: u32 = 42_705;
pub const SPELL_INGVAR_FEIGN_DEATH_LIKE_CPP: u32 = 42_795;
pub const SPELL_INGVAR_SUMMON_BANSHEE_LIKE_CPP: u32 = 42_912;
pub const SPELL_INGVAR_TRANSFORM_LIKE_CPP: u32 = 42_796;
pub const SPELL_INGVAR_DARK_SMASH_LIKE_CPP: u32 = 42_723;
pub const SPELL_INGVAR_DREADFUL_ROAR_LIKE_CPP: u32 = 42_729;
pub const SPELL_INGVAR_WOE_STRIKE_LIKE_CPP: u32 = 42_730;
pub const SPELL_INGVAR_SHADOW_AXE_LIKE_CPP: u32 = 42_748;

// King Ymiron (Utgarde Pinnacle)
pub const SPELL_YMIRON_BANE_LIKE_CPP: u32 = 48_294;
pub const SPELL_YMIRON_DARK_SLASH_LIKE_CPP: u32 = 48_292;
pub const SPELL_YMIRON_FETID_ROT_LIKE_CPP: u32 = 48_291;
pub const SPELL_YMIRON_SCREAMS_OF_THE_DEAD_LIKE_CPP: u32 = 51_750;
pub const SPELL_YMIRON_BJORN_SPIRIT_FOUNT_LIKE_CPP: u32 = 48_386;
pub const SPELL_YMIRON_HALDOR_SPIRIT_STRIKE_LIKE_CPP: u32 = 48_423;
pub const SPELL_YMIRON_RANULF_SPIRIT_BURST_LIKE_CPP: u32 = 48_529;
pub const SPELL_YMIRON_TORGYN_AVENGING_SPIRITS_LIKE_CPP: u32 = 48_592;

// Keristrasza (The Nexus)
pub const SPELL_KERI_FROZEN_PRISON_LIKE_CPP: u32 = 47_854;
pub const SPELL_KERI_INTENSE_COLD_LIKE_CPP: u32 = 48_094;
pub const SPELL_KERI_CRYSTALFIRE_BREATH_LIKE_CPP: u32 = 48_096;
pub const SPELL_KERI_TAIL_SWEEP_LIKE_CPP: u32 = 50_155;
pub const SPELL_KERI_CRYSTAL_CHAINS_LIKE_CPP: u32 = 50_997;
pub const SPELL_KERI_CRYSTALLIZE_LIKE_CPP: u32 = 48_179;
pub const SPELL_KERI_ENRAGE_LIKE_CPP: u32 = 8_599;

// Anub'arak (Azjol-Nerub)
pub const SPELL_AN_ANUB_POUND_LIKE_CPP: u32 = 59_433;
pub const SPELL_AN_ANUB_LEECHING_SWARM_LIKE_CPP: u32 = 53_467;
pub const SPELL_AN_ANUB_CARRION_BEETLES_LIKE_CPP: u32 = 53_520;
pub const SPELL_AN_ANUB_SUBMERGE_LIKE_CPP: u32 = 53_421;
pub const SPELL_AN_ANUB_EMERGE_LIKE_CPP: u32 = 53_500;
pub const SPELL_AN_ANUB_IMPALE_AURA_LIKE_CPP: u32 = 53_456;
pub const SPELL_AN_ANUB_SUMMON_GUARDIAN_LIKE_CPP: u32 = 53_614;

// Mal'Ganis (Culling of Stratholme)
pub const SPELL_MALGANIS_CARRION_SWARM_N_LIKE_CPP: u32 = 52_720;
pub const SPELL_MALGANIS_CARRION_SWARM_H_LIKE_CPP: u32 = 58_852;
pub const SPELL_MALGANIS_MIND_BLAST_N_LIKE_CPP: u32 = 52_722;
pub const SPELL_MALGANIS_MIND_BLAST_H_LIKE_CPP: u32 = 58_850;
pub const SPELL_MALGANIS_SLEEP_N_LIKE_CPP: u32 = 52_721;
pub const SPELL_MALGANIS_SLEEP_H_LIKE_CPP: u32 = 58_849;
pub const SPELL_MALGANIS_VAMPIRIC_TOUCH_LIKE_CPP: u32 = 52_723;

// Falric & Marwyn (Halls of Reflection)
pub const SPELL_FALRIC_QUIVERING_STRIKE_LIKE_CPP: u32 = 72_422;
pub const SPELL_FALRIC_IMPENDING_DESPAIR_LIKE_CPP: u32 = 72_426;
pub const SPELL_FALRIC_DEFILING_HORROR_LIKE_CPP: u32 = 72_435;
pub const SPELL_FALRIC_HOPELESSNESS_1_LIKE_CPP: u32 = 72_395;
pub const SPELL_FALRIC_HOPELESSNESS_2_LIKE_CPP: u32 = 72_396;
pub const SPELL_FALRIC_HOPELESSNESS_3_LIKE_CPP: u32 = 72_397;

pub const SPELL_MARWYN_OBLITERATE_LIKE_CPP: u32 = 72_360;
pub const SPELL_MARWYN_WELL_OF_CORRUPTION_LIKE_CPP: u32 = 72_362;
pub const SPELL_MARWYN_CORRUPTED_FLESH_LIKE_CPP: u32 = 72_363;
pub const SPELL_MARWYN_SHARED_SUFFERING_LIKE_CPP: u32 = 72_368;

#[derive(Debug, Clone, Copy)]
struct DungeonTimer {
    event_id: u16,
    remaining_ms: u32,
    repeat_ms: Option<u32>,
    phase_mask: u8,
}

/// Concrete WotLK 3.4.3 5-man dungeon boss combat state machine.
#[derive(Debug, Clone)]
pub struct WotlkDungeonBossEncounterLikeCpp {
    pub creature_entry: u32,
    pub map_id: u16,
    pub boss_id: u32,
    pub is_heroic: bool,
    pub phase: u8,
    pub in_combat: bool,
    pub defeated: bool,
    pub hp_pct: u8,
    /// Keristrasza containment spheres (`0..=3`) / Ymiron boat stage (`0..=4`) /
    /// Anub'arak submerge count (`0..=3`) / Falric hopelessness count (`0..=3`).
    pub stage_counter: u8,
    pub enraged: bool,
    timers: Vec<DungeonTimer>,
}

impl WotlkDungeonBossEncounterLikeCpp {
    #[must_use]
    pub fn for_creature_like_cpp(creature_entry: u32, is_heroic: bool) -> Option<Self> {
        let (map_id, boss_id) = match creature_entry {
            NPC_INGVAR_LIKE_CPP => (INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP, BOSS_ID_INGVAR_LIKE_CPP),
            NPC_KING_YMIRON_LIKE_CPP => (
                INSTANCE_MAP_UTGARDE_PINNACLE_LIKE_CPP,
                BOSS_ID_KING_YMIRON_LIKE_CPP,
            ),
            NPC_KERISTRASZA_LIKE_CPP => (
                INSTANCE_MAP_THE_NEXUS_LIKE_CPP,
                BOSS_ID_KERISTRASZA_LIKE_CPP,
            ),
            NPC_ANUBARAK_AZJOL_LIKE_CPP => (
                INSTANCE_MAP_AZJOL_NERUB_LIKE_CPP,
                BOSS_ID_ANUBARAK_AZJOL_LIKE_CPP,
            ),
            NPC_MALGANIS_LIKE_CPP => (
                INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP,
                BOSS_ID_MALGANIS_LIKE_CPP,
            ),
            NPC_FALRIC_LIKE_CPP => (
                INSTANCE_MAP_HALLS_OF_REFLECTION_LIKE_CPP,
                BOSS_ID_FALRIC_LIKE_CPP,
            ),
            NPC_MARWYN_LIKE_CPP => (
                INSTANCE_MAP_HALLS_OF_REFLECTION_LIKE_CPP,
                BOSS_ID_MARWYN_LIKE_CPP,
            ),
            _ => return None,
        };
        Some(Self {
            creature_entry,
            map_id,
            boss_id,
            is_heroic,
            phase: 1,
            in_combat: false,
            defeated: false,
            hp_pct: 100,
            stage_counter: 0,
            enraged: false,
            timers: Vec::new(),
        })
    }

    fn schedule(&mut self, event_id: u16, delay_ms: u32, repeat_ms: Option<u32>, phase_mask: u8) {
        self.timers.push(DungeonTimer {
            event_id,
            remaining_ms: delay_ms,
            repeat_ms,
            phase_mask,
        });
    }

    /// Keristrasza Containment Sphere unlock (`boss_keristrasza.cpp`): returns `true` when 3rd sphere frees her.
    pub fn activate_containment_sphere_like_cpp(&mut self) -> bool {
        if self.creature_entry != NPC_KERISTRASZA_LIKE_CPP || self.stage_counter >= 3 {
            return false;
        }
        self.stage_counter += 1;
        self.stage_counter == 3
    }

    /// Begin encounter (`JustEngagedWith`).
    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.creature_entry == NPC_KERISTRASZA_LIKE_CPP && self.stage_counter < 3 {
            return Vec::new();
        }
        self.in_combat = true;
        self.defeated = false;
        self.phase = 1;
        self.hp_pct = 100;
        self.enraged = false;
        if self.creature_entry != NPC_KERISTRASZA_LIKE_CPP {
            self.stage_counter = 0;
        }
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
            NPC_INGVAR_LIKE_CPP => {
                // Phase 1 = Human (`0x01`), Phase 2 = Resurrection (`0x02`), Phase 3 = Undead (`0x04`).
                self.schedule(1, 2_000, Some(6_000), 0x01); // Cleave
                self.schedule(2, 12_000, Some(15_000), 0x01); // Smash
                self.schedule(3, 18_000, Some(22_000), 0x01); // Staggering Roar
                self.schedule(4, 7_000, Some(14_000), 0x01); // Enrage
                self.schedule(10, 5_000, Some(12_000), 0x04); // Dark Smash
                self.schedule(11, 14_000, Some(20_000), 0x04); // Dreadful Roar
                self.schedule(12, 8_000, Some(14_000), 0x04); // Woe Strike
                self.schedule(13, 16_000, Some(20_000), 0x04); // Shadow Axe
            }
            NPC_KING_YMIRON_LIKE_CPP => {
                self.schedule(1, 18_000, Some(22_000), 0xFF); // Bane
                self.schedule(2, 8_000, Some(12_000), 0xFF); // Fetid Rot
                self.schedule(3, 4_000, Some(9_000), 0xFF); // Dark Slash
                self.schedule(4, 10_000, Some(15_000), 0xFF); // Active boat ancestor spell
            }
            NPC_KERISTRASZA_LIKE_CPP => {
                actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_KERI_INTENSE_COLD_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                });
                self.schedule(1, 14_000, Some(14_000), 0xFF); // Crystalfire Breath
                self.schedule(2, 20_000, Some(20_000), 0xFF); // Crystal Chains / Crystallize
                self.schedule(3, 5_000, Some(5_000), 0xFF); // Tail Sweep
            }
            NPC_ANUBARAK_AZJOL_LIKE_CPP => {
                self.schedule(1, 15_000, Some(15_000), 0x01); // Pound
                self.schedule(2, 20_000, Some(20_000), 0x01); // Leeching Swarm
                self.schedule(3, 8_000, Some(16_000), 0x01); // Carrion Beetles
            }
            NPC_MALGANIS_LIKE_CPP => {
                self.schedule(1, 6_000, Some(12_000), 0xFF); // Carrion Swarm
                self.schedule(2, 11_000, Some(12_000), 0xFF); // Mind Blast
                self.schedule(3, 15_000, Some(25_000), 0xFF); // Vampiric Touch
                self.schedule(4, 21_000, Some(18_000), 0xFF); // Sleep
            }
            NPC_FALRIC_LIKE_CPP => {
                self.schedule(1, 23_000, Some(10_000), 0xFF); // Quivering Strike
                self.schedule(2, 9_000, Some(13_000), 0xFF); // Impending Despair
                self.schedule(3, 21_000, Some(21_000), 0xFF); // Defiling Horror
            }
            NPC_MARWYN_LIKE_CPP => {
                self.schedule(1, 30_000, Some(15_000), 0xFF); // Obliterate
                self.schedule(2, 13_000, Some(13_000), 0xFF); // Well of Corruption
                self.schedule(3, 20_000, Some(20_000), 0xFF); // Corrupted Flesh
                self.schedule(4, 15_000, Some(15_000), 0xFF); // Shared Suffering
            }
            _ => {}
        }

        actions
    }

    /// Health percentage transitions (`DamageTaken`).
    pub fn on_health_pct_like_cpp(&mut self, hp_pct: u8) -> Vec<BossEncounterActionLikeCpp> {
        if !self.in_combat || self.defeated {
            return Vec::new();
        }
        self.hp_pct = hp_pct;
        let mut actions = Vec::new();

        match self.creature_entry {
            NPC_INGVAR_LIKE_CPP if self.phase == 1 && hp_pct <= 1 => {
                // Human phase fake death -> Annhylde resurrection -> Undead phase after 10s.
                self.phase = 2;
                actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_INGVAR_FEIGN_DEATH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                });
                actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_INGVAR_SUMMON_BANSHEE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                });
                actions.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                self.schedule(99, 10_000, None, 0x02);
            }
            NPC_KING_YMIRON_LIKE_CPP => {
                let thresholds: &[u8] = if self.is_heroic {
                    &[80, 60, 40, 20]
                } else {
                    &[66, 33]
                };
                while (self.stage_counter as usize) < thresholds.len()
                    && hp_pct <= thresholds[self.stage_counter as usize]
                {
                    self.stage_counter += 1;
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_YMIRON_SCREAMS_OF_THE_DEAD_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                    actions.push(BossEncounterActionLikeCpp::Talk {
                        text_id: 2 + self.stage_counter,
                    });
                    actions.push(BossEncounterActionLikeCpp::EnterPhase {
                        phase: 1 + self.stage_counter,
                    });
                }
            }
            NPC_KERISTRASZA_LIKE_CPP if !self.enraged && hp_pct <= 25 => {
                self.enraged = true;
                actions.push(BossEncounterActionLikeCpp::Talk { text_id: 2 });
                actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_KERI_ENRAGE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: true,
                });
            }
            NPC_ANUBARAK_AZJOL_LIKE_CPP if self.phase == 1 => {
                let next_threshold = match self.stage_counter {
                    0 => 75,
                    1 => 50,
                    2 => 25,
                    _ => 0,
                };
                if next_threshold > 0 && hp_pct <= next_threshold {
                    self.stage_counter += 1;
                    self.phase = 2;
                    actions.push(BossEncounterActionLikeCpp::Talk { text_id: 4 });
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_AN_ANUB_SUBMERGE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                    actions.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    self.schedule(20, 4_000, Some(4_000), 0x02); // Impale during submerge
                    self.schedule(21, 10_000, None, 0x02); // Summon Guardian
                    self.schedule(22, 40_000, None, 0x02); // Emerge
                }
            }
            NPC_MALGANIS_LIKE_CPP if hp_pct <= 1 => {
                // C++ `boss_mal_ganis.cpp`: Mal'Ganis never dies; surrenders at 1% HP and completes encounter.
                self.in_combat = false;
                self.defeated = true;
                actions.push(BossEncounterActionLikeCpp::Talk { text_id: 7 });
                actions.push(BossEncounterActionLikeCpp::SetInstanceBossState {
                    map_id: self.map_id,
                    boss_id: self.boss_id,
                    state: EncounterStateLikeCpp::Done,
                });
            }
            NPC_FALRIC_LIKE_CPP => {
                let thresholds = [
                    (66u8, SPELL_FALRIC_HOPELESSNESS_1_LIKE_CPP),
                    (33u8, SPELL_FALRIC_HOPELESSNESS_2_LIKE_CPP),
                    (10u8, SPELL_FALRIC_HOPELESSNESS_3_LIKE_CPP),
                ];
                while (self.stage_counter as usize) < thresholds.len()
                    && hp_pct <= thresholds[self.stage_counter as usize].0
                {
                    let spell_id = thresholds[self.stage_counter as usize].1;
                    self.stage_counter += 1;
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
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
                // Ingvar
                (NPC_INGVAR_LIKE_CPP, 1) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_INGVAR_CLEAVE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                (NPC_INGVAR_LIKE_CPP, 2) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_INGVAR_SMASH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                (NPC_INGVAR_LIKE_CPP, 3) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_INGVAR_STAGGERING_ROAR_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                (NPC_INGVAR_LIKE_CPP, 4) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_INGVAR_ENRAGE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                (NPC_INGVAR_LIKE_CPP, 99) => {
                    self.phase = 3;
                    self.hp_pct = 100;
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_INGVAR_TRANSFORM_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                    actions.push(BossEncounterActionLikeCpp::EnterPhase { phase: 3 });
                }
                (NPC_INGVAR_LIKE_CPP, 10) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_INGVAR_DARK_SMASH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                (NPC_INGVAR_LIKE_CPP, 11) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_INGVAR_DREADFUL_ROAR_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                (NPC_INGVAR_LIKE_CPP, 12) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_INGVAR_WOE_STRIKE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                (NPC_INGVAR_LIKE_CPP, 13) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_INGVAR_SHADOW_AXE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                // King Ymiron
                (NPC_KING_YMIRON_LIKE_CPP, 1) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_YMIRON_BANE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                }
                (NPC_KING_YMIRON_LIKE_CPP, 2) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_YMIRON_FETID_ROT_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::CurrentVictim,
                        triggered: false,
                    });
                }
                (NPC_KING_YMIRON_LIKE_CPP, 3) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_YMIRON_DARK_SLASH_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::CurrentVictim,
                        triggered: false,
                    });
                }
                (NPC_KING_YMIRON_LIKE_CPP, 4) => {
                    let boat_spell = match self.stage_counter {
                        1 => Some(SPELL_YMIRON_BJORN_SPIRIT_FOUNT_LIKE_CPP),
                        2 => Some(SPELL_YMIRON_HALDOR_SPIRIT_STRIKE_LIKE_CPP),
                        3 => Some(SPELL_YMIRON_RANULF_SPIRIT_BURST_LIKE_CPP),
                        4 => Some(SPELL_YMIRON_TORGYN_AVENGING_SPIRITS_LIKE_CPP),
                        _ => None,
                    };
                    if let Some(spell_id) = boat_spell {
                        actions.push(BossEncounterActionLikeCpp::CastSpell {
                            spell_id,
                            target: BossSpellTargetLikeCpp::RandomPlayer,
                            triggered: false,
                        });
                    }
                }
                // Keristrasza
                (NPC_KERISTRASZA_LIKE_CPP, 1) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_KERI_CRYSTALFIRE_BREATH_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::CurrentVictim,
                        triggered: false,
                    });
                }
                (NPC_KERISTRASZA_LIKE_CPP, 2) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: if self.is_heroic {
                            SPELL_KERI_CRYSTALLIZE_LIKE_CPP
                        } else {
                            SPELL_KERI_CRYSTAL_CHAINS_LIKE_CPP
                        },
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    });
                }
                (NPC_KERISTRASZA_LIKE_CPP, 3) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_KERI_TAIL_SWEEP_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                }
                // Anub'arak (Azjol-Nerub)
                (NPC_ANUBARAK_AZJOL_LIKE_CPP, 1) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_AN_ANUB_POUND_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::CurrentVictim,
                        triggered: false,
                    });
                }
                (NPC_ANUBARAK_AZJOL_LIKE_CPP, 2) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_AN_ANUB_LEECHING_SWARM_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                }
                (NPC_ANUBARAK_AZJOL_LIKE_CPP, 3) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_AN_ANUB_CARRION_BEETLES_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                }
                (NPC_ANUBARAK_AZJOL_LIKE_CPP, 20) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_AN_ANUB_IMPALE_AURA_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::RandomPlayer,
                        triggered: false,
                    });
                }
                (NPC_ANUBARAK_AZJOL_LIKE_CPP, 21) => {
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_AN_ANUB_SUMMON_GUARDIAN_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: true,
                    });
                }
                (NPC_ANUBARAK_AZJOL_LIKE_CPP, 22) => {
                    self.phase = 1;
                    self.timers.retain(|t| t.phase_mask != 0x02);
                    actions.push(BossEncounterActionLikeCpp::CastSpell {
                        spell_id: SPELL_AN_ANUB_EMERGE_LIKE_CPP,
                        target: BossSpellTargetLikeCpp::SelfUnit,
                        triggered: false,
                    });
                    actions.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                }
                // Mal'Ganis
                (NPC_MALGANIS_LIKE_CPP, 1) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: if self.is_heroic {
                        SPELL_MALGANIS_CARRION_SWARM_H_LIKE_CPP
                    } else {
                        SPELL_MALGANIS_CARRION_SWARM_N_LIKE_CPP
                    },
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                (NPC_MALGANIS_LIKE_CPP, 2) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: if self.is_heroic {
                        SPELL_MALGANIS_MIND_BLAST_H_LIKE_CPP
                    } else {
                        SPELL_MALGANIS_MIND_BLAST_N_LIKE_CPP
                    },
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                (NPC_MALGANIS_LIKE_CPP, 3) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MALGANIS_VAMPIRIC_TOUCH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                (NPC_MALGANIS_LIKE_CPP, 4) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: if self.is_heroic {
                        SPELL_MALGANIS_SLEEP_H_LIKE_CPP
                    } else {
                        SPELL_MALGANIS_SLEEP_N_LIKE_CPP
                    },
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                // Falric
                (NPC_FALRIC_LIKE_CPP, 1) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_FALRIC_QUIVERING_STRIKE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                (NPC_FALRIC_LIKE_CPP, 2) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_FALRIC_IMPENDING_DESPAIR_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                (NPC_FALRIC_LIKE_CPP, 3) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_FALRIC_DEFILING_HORROR_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                // Marwyn
                (NPC_MARWYN_LIKE_CPP, 1) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MARWYN_OBLITERATE_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                }),
                (NPC_MARWYN_LIKE_CPP, 2) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MARWYN_WELL_OF_CORRUPTION_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                (NPC_MARWYN_LIKE_CPP, 3) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MARWYN_CORRUPTED_FLESH_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::SelfUnit,
                    triggered: false,
                }),
                (NPC_MARWYN_LIKE_CPP, 4) => actions.push(BossEncounterActionLikeCpp::CastSpell {
                    spell_id: SPELL_MARWYN_SHARED_SUFFERING_LIKE_CPP,
                    target: BossSpellTargetLikeCpp::RandomPlayer,
                    triggered: false,
                }),
                _ => {}
            }
        }
        actions
    }

    /// Boss wipe/reset (`EnterEvadeMode`).
    pub fn on_evade_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.in_combat = false;
        self.phase = 1;
        self.hp_pct = 100;
        self.enraged = false;
        if self.creature_entry != NPC_KERISTRASZA_LIKE_CPP {
            self.stage_counter = 0;
        }
        self.timers.clear();
        vec![BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id,
            boss_id: self.boss_id,
            state: EncounterStateLikeCpp::Fail,
        }]
    }

    /// Final boss defeat (`JustDied`).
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
