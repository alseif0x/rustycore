// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.52 concrete WotLK 3.4.3 **Naxxramas** wing bosses & **Trial of the
//! Crusader** encounter scripts wired to canonical `InstanceScript` boss states and live
//! `Map` doors (`L15` / `#48`):
//! - Naxxramas (`533`): Heigan the Unclean, Loatheb, Thaddius, The Four Horsemen, Sapphiron
//! - Trial of the Crusader (`649`): Northrend Beasts, Faction Champions, Twin Val'kyr
//!   (completing 5/5 Trial of the Crusader raid encounters).

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
};
use crate::instance_blueprints::{
    INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
};
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 NPC Entries & Instance Boss Indices ────────────────

pub const NPC_HEIGAN_LIKE_CPP: u32 = 15_936;
pub const BOSS_ID_HEIGAN_LIKE_CPP: u32 = 4;

pub const NPC_LOATHEB_LIKE_CPP: u32 = 16_011;
pub const BOSS_ID_LOATHEB_LIKE_CPP: u32 = 5;

pub const NPC_THADDIUS_LIKE_CPP: u32 = 15_928;
pub const NPC_FEUGEN_LIKE_CPP: u32 = 15_930;
pub const NPC_STALAGG_LIKE_CPP: u32 = 15_929;
pub const BOSS_ID_THADDIUS_LIKE_CPP: u32 = 9;

pub const NPC_FOUR_HORSEMEN_BARON_LIKE_CPP: u32 = 30_549;
pub const NPC_FOUR_HORSEMEN_THANE_LIKE_CPP: u32 = 16_064;
pub const NPC_FOUR_HORSEMEN_LADY_LIKE_CPP: u32 = 16_065;
pub const NPC_FOUR_HORSEMEN_SIR_LIKE_CPP: u32 = 16_063;
pub const BOSS_ID_FOUR_HORSEMEN_LIKE_CPP: u32 = 12;

pub const NPC_SAPPHIRON_LIKE_CPP: u32 = 15_989;
pub const BOSS_ID_SAPPHIRON_LIKE_CPP: u32 = 13;

pub const NPC_NORTHREND_BEASTS_GORMOK_LIKE_CPP: u32 = 34_796;
pub const NPC_NORTHREND_BEASTS_ACIDMAW_LIKE_CPP: u32 = 35_144;
pub const NPC_NORTHREND_BEASTS_DREADSCALE_LIKE_CPP: u32 = 34_799;
pub const NPC_NORTHREND_BEASTS_ICEHOWL_LIKE_CPP: u32 = 34_797;
pub const BOSS_ID_NORTHREND_BEASTS_LIKE_CPP: u32 = 0;

pub const NPC_FACTION_CHAMPIONS_CONTROLLER_LIKE_CPP: u32 = 34_781;
pub const BOSS_ID_FACTION_CHAMPIONS_LIKE_CPP: u32 = 2;

pub const NPC_TWIN_VALKYR_FJOLA_LIKE_CPP: u32 = 34_497;
pub const NPC_TWIN_VALKYR_EYDIS_LIKE_CPP: u32 = 34_496;
pub const BOSS_ID_TWIN_VALKYR_LIKE_CPP: u32 = 3;

// ── Exact C++ 3.4.3 Spell IDs ────────────────────────────────────────────────

pub const SPELL_HEIGAN_DECREPIT_FEVER_10_LIKE_CPP: u32 = 29_998;
pub const SPELL_HEIGAN_DECREPIT_FEVER_25_LIKE_CPP: u32 = 55_011;
pub const SPELL_HEIGAN_SPELL_DISRUPTION_LIKE_CPP: u32 = 29_310;
pub const SPELL_HEIGAN_PLAGUE_CLOUD_LIKE_CPP: u32 = 29_350;
pub const SPELL_HEIGAN_TELEPORT_SELF_LIKE_CPP: u32 = 30_211;

pub const SPELL_LOATHEB_NECROTIC_AURA_LIKE_CPP: u32 = 55_593;
pub const SPELL_LOATHEB_SUMMON_SPORE_LIKE_CPP: u32 = 29_234;
pub const SPELL_LOATHEB_DEATHBLOOM_LIKE_CPP: u32 = 29_865;
pub const SPELL_LOATHEB_INEVITABLE_DOOM_LIKE_CPP: u32 = 29_204;

pub const SPELL_THADDIUS_MAGNETIC_PULL_LIKE_CPP: u32 = 54_517;
pub const SPELL_THADDIUS_POLARITY_SHIFT_LIKE_CPP: u32 = 28_089;
pub const SPELL_THADDIUS_CHAIN_LIGHTNING_LIKE_CPP: u32 = 28_167;
pub const SPELL_THADDIUS_BERSERK_LIKE_CPP: u32 = 27_680;

pub const SPELL_HORSEMEN_BARON_MARK_LIKE_CPP: u32 = 28_834;
pub const SPELL_HORSEMEN_THANE_MARK_LIKE_CPP: u32 = 28_832;
pub const SPELL_HORSEMEN_LADY_MARK_LIKE_CPP: u32 = 28_833;
pub const SPELL_HORSEMEN_SIR_MARK_LIKE_CPP: u32 = 28_835;
pub const SPELL_HORSEMEN_METEOR_LIKE_CPP: u32 = 28_884;
pub const SPELL_HORSEMEN_VOID_ZONE_LIKE_CPP: u32 = 28_863;
pub const SPELL_HORSEMEN_UNHOLY_SHADOW_LIKE_CPP: u32 = 28_882;
pub const SPELL_HORSEMEN_BERSERK_LIKE_CPP: u32 = 26_662;

pub const SPELL_SAPPHIRON_FROST_AURA_LIKE_CPP: u32 = 28_531;
pub const SPELL_SAPPHIRON_CLEAVE_LIKE_CPP: u32 = 19_983;
pub const SPELL_SAPPHIRON_LIFE_DRAIN_LIKE_CPP: u32 = 28_542;
pub const SPELL_SAPPHIRON_BLIZZARD_LIKE_CPP: u32 = 28_560;
pub const SPELL_SAPPHIRON_ICEBOLT_LIKE_CPP: u32 = 28_522;
pub const SPELL_SAPPHIRON_FROST_BREATH_LIKE_CPP: u32 = 28_524;
pub const SPELL_SAPPHIRON_BERSERK_LIKE_CPP: u32 = 26_662;

pub const SPELL_BEASTS_IMPALE_LIKE_CPP: u32 = 66_331;
pub const SPELL_BEASTS_STAGGERING_STOMP_LIKE_CPP: u32 = 66_330;
pub const SPELL_BEASTS_FIRE_BOMB_LIKE_CPP: u32 = 66_313;
pub const SPELL_BEASTS_SUBMERGE_LIKE_CPP: u32 = 66_948;
pub const SPELL_BEASTS_JORMUNGAR_ENRAGE_LIKE_CPP: u32 = 68_335;
pub const SPELL_BEASTS_ARCTIC_BREATH_LIKE_CPP: u32 = 66_688;
pub const SPELL_BEASTS_MASSIVE_CRASH_LIKE_CPP: u32 = 66_683;
pub const SPELL_BEASTS_FURIOUS_CHARGE_LIKE_CPP: u32 = 66_729;

pub const SPELL_CHAMPS_PVP_TRINKET_LIKE_CPP: u32 = 65_547;
pub const SPELL_CHAMPS_HEROISM_LIKE_CPP: u32 = 65_983;
pub const SPELL_CHAMPS_DIVINE_SHIELD_LIKE_CPP: u32 = 66_010;
pub const SPELL_CHAMPS_HEX_LIKE_CPP: u32 = 66_054;
pub const SPELL_CHAMPS_TRANQUILITY_LIKE_CPP: u32 = 66_086;

pub const SPELL_VALKYR_LIGHT_SPIKE_LIKE_CPP: u32 = 66_075;
pub const SPELL_VALKYR_DARK_SPIKE_LIKE_CPP: u32 = 66_069;
pub const SPELL_VALKYR_LIGHT_VORTEX_LIKE_CPP: u32 = 66_046;
pub const SPELL_VALKYR_DARK_VORTEX_LIKE_CPP: u32 = 66_058;
pub const SPELL_VALKYR_LIGHT_SHIELD_LIKE_CPP: u32 = 65_858;
pub const SPELL_VALKYR_LIGHT_PACT_LIKE_CPP: u32 = 65_876;
pub const SPELL_VALKYR_DARK_SHIELD_LIKE_CPP: u32 = 65_874;
pub const SPELL_VALKYR_DARK_PACT_LIKE_CPP: u32 = 65_875;

#[derive(Debug, Clone, Copy)]
pub struct NaxxTocTimer {
    event_id: u16,
    remaining_ms: u32,
    repeat_ms: Option<u32>,
    phase_mask: u8,
}

const fn tm(
    event_id: u16,
    remaining_ms: u32,
    repeat_ms: Option<u32>,
    phase_mask: u8,
) -> NaxxTocTimer {
    NaxxTocTimer {
        event_id,
        remaining_ms,
        repeat_ms,
        phase_mask,
    }
}

const fn cast(spell_id: u32, target: BossSpellTargetLikeCpp) -> BossEncounterActionLikeCpp {
    BossEncounterActionLikeCpp::CastSpell {
        spell_id,
        target,
        triggered: false,
    }
}

const fn cast_trig(spell_id: u32, target: BossSpellTargetLikeCpp) -> BossEncounterActionLikeCpp {
    BossEncounterActionLikeCpp::CastSpell {
        spell_id,
        target,
        triggered: true,
    }
}

const fn summon(entry: u32) -> BossEncounterActionLikeCpp {
    BossEncounterActionLikeCpp::SummonCreature { entry, count: 1 }
}

/// Concrete WotLK 3.4.3 Naxxramas wing & Trial of the Crusader raid boss state machine.
#[derive(Debug, Clone)]
pub enum WotlkNaxxTocBossEncounterLikeCpp {
    Heigan {
        difficulty: RaidDifficultyLikeCpp,
        in_combat: bool,
        phase: u8,
        erupt_section: u8,
        erupt_direction_right: bool,
        timers: Vec<NaxxTocTimer>,
    },
    Loatheb {
        difficulty: RaidDifficultyLikeCpp,
        in_combat: bool,
        elapsed_ms: u32,
        doom_accelerated: bool,
        timers: Vec<NaxxTocTimer>,
    },
    Thaddius {
        difficulty: RaidDifficultyLikeCpp,
        in_combat: bool,
        phase: u8,
        feugen_dead: bool,
        stalagg_dead: bool,
        revive_window_ms: u32,
        timers: Vec<NaxxTocTimer>,
    },
    FourHorsemen {
        difficulty: RaidDifficultyLikeCpp,
        in_combat: bool,
        horsemen_defeated: u8,
        total_marks: u32,
        berserked: bool,
        timers: Vec<NaxxTocTimer>,
    },
    Sapphiron {
        difficulty: RaidDifficultyLikeCpp,
        in_combat: bool,
        phase: u8,
        icebolts_remaining: u8,
        timers: Vec<NaxxTocTimer>,
    },
    NorthrendBeasts {
        difficulty: RaidDifficultyLikeCpp,
        in_combat: bool,
        stage: u8,
        jormungars_killed: u8,
        jormungar_enraged: bool,
        timers: Vec<NaxxTocTimer>,
    },
    FactionChampions {
        difficulty: RaidDifficultyLikeCpp,
        in_combat: bool,
        champions_total: u8,
        champions_defeated: u8,
        heroism_used: bool,
        timers: Vec<NaxxTocTimer>,
    },
    TwinValkyr {
        difficulty: RaidDifficultyLikeCpp,
        in_combat: bool,
        next_special_is_dark: bool,
        next_special_is_pact: bool,
        timers: Vec<NaxxTocTimer>,
    },
}

impl WotlkNaxxTocBossEncounterLikeCpp {
    #[must_use]
    pub fn for_npc_entry_like_cpp(
        npc_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        match npc_entry {
            NPC_HEIGAN_LIKE_CPP => Some(Self::Heigan {
                difficulty,
                in_combat: false,
                phase: 1,
                erupt_section: 0,
                erupt_direction_right: true,
                timers: Vec::new(),
            }),
            NPC_LOATHEB_LIKE_CPP => Some(Self::Loatheb {
                difficulty,
                in_combat: false,
                elapsed_ms: 0,
                doom_accelerated: false,
                timers: Vec::new(),
            }),
            NPC_THADDIUS_LIKE_CPP => Some(Self::Thaddius {
                difficulty,
                in_combat: false,
                phase: 1,
                feugen_dead: false,
                stalagg_dead: false,
                revive_window_ms: 0,
                timers: Vec::new(),
            }),
            NPC_FOUR_HORSEMEN_BARON_LIKE_CPP => Some(Self::FourHorsemen {
                difficulty,
                in_combat: false,
                horsemen_defeated: 0,
                total_marks: 0,
                berserked: false,
                timers: Vec::new(),
            }),
            NPC_SAPPHIRON_LIKE_CPP => Some(Self::Sapphiron {
                difficulty,
                in_combat: false,
                phase: 1,
                icebolts_remaining: 0,
                timers: Vec::new(),
            }),
            NPC_NORTHREND_BEASTS_GORMOK_LIKE_CPP => Some(Self::NorthrendBeasts {
                difficulty,
                in_combat: false,
                stage: 1,
                jormungars_killed: 0,
                jormungar_enraged: false,
                timers: Vec::new(),
            }),
            NPC_FACTION_CHAMPIONS_CONTROLLER_LIKE_CPP => Some(Self::FactionChampions {
                difficulty,
                in_combat: false,
                champions_total: if difficulty.is_25_man() { 10 } else { 6 },
                champions_defeated: 0,
                heroism_used: false,
                timers: Vec::new(),
            }),
            NPC_TWIN_VALKYR_FJOLA_LIKE_CPP | NPC_TWIN_VALKYR_EYDIS_LIKE_CPP => {
                Some(Self::TwinValkyr {
                    difficulty,
                    in_combat: false,
                    next_special_is_dark: false,
                    next_special_is_pact: false,
                    timers: Vec::new(),
                })
            }
            _ => None,
        }
    }

    #[must_use]
    pub const fn map_id_like_cpp(&self) -> u16 {
        match self {
            Self::Heigan { .. }
            | Self::Loatheb { .. }
            | Self::Thaddius { .. }
            | Self::FourHorsemen { .. }
            | Self::Sapphiron { .. } => INSTANCE_MAP_NAXXRAMAS_LIKE_CPP,
            Self::NorthrendBeasts { .. }
            | Self::FactionChampions { .. }
            | Self::TwinValkyr { .. } => INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
        }
    }

    #[must_use]
    pub const fn boss_id_like_cpp(&self) -> u32 {
        match self {
            Self::Heigan { .. } => BOSS_ID_HEIGAN_LIKE_CPP,
            Self::Loatheb { .. } => BOSS_ID_LOATHEB_LIKE_CPP,
            Self::Thaddius { .. } => BOSS_ID_THADDIUS_LIKE_CPP,
            Self::FourHorsemen { .. } => BOSS_ID_FOUR_HORSEMEN_LIKE_CPP,
            Self::Sapphiron { .. } => BOSS_ID_SAPPHIRON_LIKE_CPP,
            Self::NorthrendBeasts { .. } => BOSS_ID_NORTHREND_BEASTS_LIKE_CPP,
            Self::FactionChampions { .. } => BOSS_ID_FACTION_CHAMPIONS_LIKE_CPP,
            Self::TwinValkyr { .. } => BOSS_ID_TWIN_VALKYR_LIKE_CPP,
        }
    }

    /// Engage encounter (`JustEngagedWith`) and schedule initial timers.
    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        let mut out = vec![BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id_like_cpp(),
            boss_id: self.boss_id_like_cpp(),
            state: EncounterStateLikeCpp::InProgress,
        }];
        match self {
            Self::Heigan {
                in_combat,
                phase,
                erupt_section,
                erupt_direction_right,
                timers,
                ..
            } => {
                *in_combat = true;
                *phase = 1;
                *erupt_section = 0;
                *erupt_direction_right = true;
                *timers = vec![
                    tm(1, 15_000, Some(10_000), 0x01),
                    tm(2, 15_000, Some(21_000), 0x01),
                    tm(3, 10_000, Some(10_000), 0x01),
                    tm(4, 90_000, None, 0x01),
                ];
            }
            Self::Loatheb {
                difficulty,
                in_combat,
                elapsed_ms,
                doom_accelerated,
                timers,
            } => {
                *in_combat = true;
                *elapsed_ms = 0;
                *doom_accelerated = false;
                let spore_cd = if difficulty.is_25_man() {
                    18_000
                } else {
                    36_000
                };
                *timers = vec![
                    tm(1, 17_000, Some(20_000), 0xFF),
                    tm(2, 5_000, Some(30_000), 0xFF),
                    tm(3, 120_000, Some(30_000), 0xFF),
                    tm(4, spore_cd, Some(spore_cd), 0xFF),
                ];
            }
            Self::Thaddius {
                in_combat,
                phase,
                feugen_dead,
                stalagg_dead,
                revive_window_ms,
                timers,
                ..
            } => {
                *in_combat = true;
                *phase = 1;
                *feugen_dead = false;
                *stalagg_dead = false;
                *revive_window_ms = 0;
                *timers = vec![tm(1, 20_000, Some(20_000), 0x01)];
                out.push(summon(NPC_FEUGEN_LIKE_CPP));
                out.push(summon(NPC_STALAGG_LIKE_CPP));
            }
            Self::FourHorsemen {
                in_combat,
                horsemen_defeated,
                total_marks,
                berserked,
                timers,
                ..
            } => {
                *in_combat = true;
                *horsemen_defeated = 0;
                *total_marks = 0;
                *berserked = false;
                *timers = vec![
                    tm(1, 24_000, Some(12_000), 0xFF),
                    tm(2, 15_000, Some(15_000), 0xFF),
                ];
            }
            Self::Sapphiron {
                in_combat,
                phase,
                icebolts_remaining,
                timers,
                ..
            } => {
                *in_combat = true;
                *phase = 1;
                *icebolts_remaining = 0;
                out.push(cast_trig(
                    SPELL_SAPPHIRON_FROST_AURA_LIKE_CPP,
                    BossSpellTargetLikeCpp::SelfUnit,
                ));
                *timers = vec![
                    tm(1, 10_000, Some(10_000), 0x01),
                    tm(2, 24_000, Some(24_000), 0x01),
                    tm(3, 15_000, Some(20_000), 0x01),
                    tm(4, 45_000, None, 0x01),
                    tm(5, 900_000, None, 0xFF),
                ];
            }
            Self::NorthrendBeasts {
                in_combat,
                stage,
                jormungars_killed,
                jormungar_enraged,
                timers,
                ..
            } => {
                *in_combat = true;
                *stage = 1;
                *jormungars_killed = 0;
                *jormungar_enraged = false;
                *timers = vec![
                    tm(1, 10_000, Some(10_000), 0x01),
                    tm(2, 15_000, Some(20_000), 0x01),
                    tm(3, 18_000, Some(18_000), 0x01),
                ];
            }
            Self::FactionChampions {
                in_combat,
                champions_defeated,
                heroism_used,
                timers,
                ..
            } => {
                *in_combat = true;
                *champions_defeated = 0;
                *heroism_used = false;
                *timers = vec![
                    tm(1, 15_000, Some(30_000), 0xFF),
                    tm(2, 25_000, Some(45_000), 0xFF),
                    tm(3, 35_000, None, 0xFF),
                ];
            }
            Self::TwinValkyr {
                difficulty,
                in_combat,
                next_special_is_dark,
                next_special_is_pact,
                timers,
            } => {
                *in_combat = true;
                *next_special_is_dark = false;
                *next_special_is_pact = false;
                let berserk_ms = if difficulty.is_heroic() {
                    360_000
                } else {
                    480_000
                };
                *timers = vec![
                    tm(1, 20_000, Some(20_000), 0xFF),
                    tm(2, 45_000, Some(45_000), 0xFF),
                    tm(3, berserk_ms, None, 0xFF),
                ];
            }
        }
        out
    }

    /// Notify Thaddius that Feugen (`15930`) or Stalagg (`15929`) died (`boss_thaddius.cpp`).
    pub fn on_thaddius_add_died_like_cpp(
        &mut self,
        add_entry: u32,
    ) -> Vec<BossEncounterActionLikeCpp> {
        let mut out = Vec::new();
        if let Self::Thaddius {
            phase,
            feugen_dead,
            stalagg_dead,
            revive_window_ms,
            timers,
            ..
        } = self
            && *phase == 1
        {
            match add_entry {
                NPC_FEUGEN_LIKE_CPP => *feugen_dead = true,
                NPC_STALAGG_LIKE_CPP => *stalagg_dead = true,
                _ => return out,
            }
            if *feugen_dead && *stalagg_dead {
                *phase = 2;
                *revive_window_ms = 0;
                out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                out.push(BossEncounterActionLikeCpp::Talk { text_id: 1 });
                *timers = vec![
                    tm(2, 15_000, Some(30_000), 0x02),
                    tm(3, 12_000, Some(15_000), 0x02),
                    tm(4, 360_000, None, 0x02),
                ];
            } else {
                *revive_window_ms = 5_000;
            }
        }
        out
    }

    /// Notify Four Horsemen that one Horseman died; completes encounter at 4/4.
    pub fn on_horseman_died_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if let Self::FourHorsemen {
            in_combat,
            horsemen_defeated,
            ..
        } = self
            && *in_combat
        {
            *horsemen_defeated = horsemen_defeated.saturating_add(1);
            if *horsemen_defeated >= 4 {
                return self.on_death_like_cpp();
            }
        }
        Vec::new()
    }

    /// Notify Northrend Beasts of a sub-boss death (Gormok -> Acidmaw/Dreadscale -> Icehowl).
    pub fn on_northrend_beast_died_like_cpp(
        &mut self,
        npc_entry: u32,
    ) -> Vec<BossEncounterActionLikeCpp> {
        let mut out = Vec::new();
        if let Self::NorthrendBeasts {
            in_combat,
            stage,
            jormungars_killed,
            jormungar_enraged,
            timers,
            ..
        } = self
            && *in_combat
        {
            match (*stage, npc_entry) {
                (1, NPC_NORTHREND_BEASTS_GORMOK_LIKE_CPP) => {
                    *stage = 2;
                    out.push(summon(NPC_NORTHREND_BEASTS_ACIDMAW_LIKE_CPP));
                    out.push(summon(NPC_NORTHREND_BEASTS_DREADSCALE_LIKE_CPP));
                    *timers = vec![tm(4, 45_000, Some(45_000), 0x02)];
                }
                (
                    2,
                    NPC_NORTHREND_BEASTS_ACIDMAW_LIKE_CPP
                    | NPC_NORTHREND_BEASTS_DREADSCALE_LIKE_CPP,
                ) => {
                    *jormungars_killed = jormungars_killed.saturating_add(1);
                    if *jormungars_killed == 1 {
                        *jormungar_enraged = true;
                        out.push(cast_trig(
                            SPELL_BEASTS_JORMUNGAR_ENRAGE_LIKE_CPP,
                            BossSpellTargetLikeCpp::SelfUnit,
                        ));
                    } else if *jormungars_killed >= 2 {
                        *stage = 3;
                        out.push(summon(NPC_NORTHREND_BEASTS_ICEHOWL_LIKE_CPP));
                        *timers = vec![
                            tm(5, 20_000, Some(25_000), 0x04),
                            tm(6, 35_000, Some(45_000), 0x04),
                        ];
                    }
                }
                (3, NPC_NORTHREND_BEASTS_ICEHOWL_LIKE_CPP) => return self.on_death_like_cpp(),
                _ => {}
            }
        }
        out
    }

    /// Notify Faction Champions that one enemy champion died.
    pub fn on_faction_champion_died_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if let Self::FactionChampions {
            in_combat,
            champions_total,
            champions_defeated,
            ..
        } = self
            && *in_combat
        {
            *champions_defeated = champions_defeated.saturating_add(1);
            if *champions_defeated >= *champions_total {
                return self.on_death_like_cpp();
            }
        }
        Vec::new()
    }

    /// Notify Faction Champions of crowd control to trigger `SPELL_CHAMPS_PVP_TRINKET` (`65547`).
    #[must_use]
    pub fn on_faction_champion_cc_like_cpp(&self) -> Vec<BossEncounterActionLikeCpp> {
        if matches!(
            self,
            Self::FactionChampions {
                in_combat: true,
                ..
            }
        ) {
            return vec![cast(
                SPELL_CHAMPS_PVP_TRINKET_LIKE_CPP,
                BossSpellTargetLikeCpp::SelfUnit,
            )];
        }
        Vec::new()
    }

    /// Tick active combat timers (`UpdateAI`).
    pub fn tick_like_cpp(&mut self, diff_ms: u32, hp_pct: u8) -> Vec<BossEncounterActionLikeCpp> {
        use BossSpellTargetLikeCpp::{CurrentVictim, RandomPlayer, SelfUnit};
        let mut out = Vec::new();
        match self {
            Self::Heigan {
                difficulty,
                in_combat,
                phase,
                erupt_section,
                erupt_direction_right,
                timers,
            } => {
                if !*in_combat {
                    return out;
                }
                let mask = 1u8 << (*phase - 1);
                for ev in tick_naxx_toc_timers(timers, diff_ms, mask) {
                    match ev {
                        1 => out.push(cast(SPELL_HEIGAN_SPELL_DISRUPTION_LIKE_CPP, SelfUnit)),
                        2 => out.push(cast(
                            if difficulty.is_25_man() {
                                SPELL_HEIGAN_DECREPIT_FEVER_25_LIKE_CPP
                            } else {
                                SPELL_HEIGAN_DECREPIT_FEVER_10_LIKE_CPP
                            },
                            SelfUnit,
                        )),
                        3 => {
                            if *erupt_direction_right {
                                if *erupt_section >= 3 {
                                    *erupt_direction_right = false;
                                    *erupt_section = 2;
                                } else {
                                    *erupt_section += 1;
                                }
                            } else if *erupt_section == 0 {
                                *erupt_direction_right = true;
                                *erupt_section = 1;
                            } else {
                                *erupt_section -= 1;
                            }
                        }
                        4 => {
                            *phase = 2;
                            out.push(cast_trig(SPELL_HEIGAN_TELEPORT_SELF_LIKE_CPP, SelfUnit));
                            out.push(cast(SPELL_HEIGAN_PLAGUE_CLOUD_LIKE_CPP, SelfUnit));
                            *timers =
                                vec![tm(3, 3_000, Some(3_000), 0x02), tm(5, 45_000, None, 0x02)];
                        }
                        5 => {
                            *phase = 1;
                            *timers = vec![
                                tm(1, 10_000, Some(10_000), 0x01),
                                tm(2, 15_000, Some(21_000), 0x01),
                                tm(3, 10_000, Some(10_000), 0x01),
                                tm(4, 90_000, None, 0x01),
                            ];
                        }
                        _ => {}
                    }
                }
            }
            Self::Loatheb {
                in_combat,
                elapsed_ms,
                doom_accelerated,
                timers,
                ..
            } => {
                if !*in_combat {
                    return out;
                }
                *elapsed_ms = elapsed_ms.saturating_add(diff_ms);
                if !*doom_accelerated && *elapsed_ms >= 300_000 {
                    *doom_accelerated = true;
                    for t in timers.iter_mut().filter(|t| t.event_id == 3) {
                        t.repeat_ms = Some(15_000);
                        t.remaining_ms = t.remaining_ms.min(15_000);
                    }
                }
                for ev in tick_naxx_toc_timers(timers, diff_ms, 0xFF) {
                    match ev {
                        1 => out.push(cast(SPELL_LOATHEB_NECROTIC_AURA_LIKE_CPP, SelfUnit)),
                        2 => out.push(cast(SPELL_LOATHEB_DEATHBLOOM_LIKE_CPP, SelfUnit)),
                        3 => out.push(cast(SPELL_LOATHEB_INEVITABLE_DOOM_LIKE_CPP, SelfUnit)),
                        4 => out.push(cast(SPELL_LOATHEB_SUMMON_SPORE_LIKE_CPP, SelfUnit)),
                        _ => {}
                    }
                }
            }
            Self::Thaddius {
                in_combat,
                phase,
                feugen_dead,
                stalagg_dead,
                revive_window_ms,
                timers,
                ..
            } => {
                if !*in_combat {
                    return out;
                }
                if *phase == 1 && *revive_window_ms > 0 {
                    if diff_ms >= *revive_window_ms {
                        *revive_window_ms = 0;
                        if *feugen_dead {
                            *feugen_dead = false;
                            out.push(summon(NPC_FEUGEN_LIKE_CPP));
                        }
                        if *stalagg_dead {
                            *stalagg_dead = false;
                            out.push(summon(NPC_STALAGG_LIKE_CPP));
                        }
                    } else {
                        *revive_window_ms -= diff_ms;
                    }
                }
                let mask = 1u8 << (*phase - 1);
                for ev in tick_naxx_toc_timers(timers, diff_ms, mask) {
                    match ev {
                        1 => out.push(cast(SPELL_THADDIUS_MAGNETIC_PULL_LIKE_CPP, CurrentVictim)),
                        2 => out.push(cast(SPELL_THADDIUS_POLARITY_SHIFT_LIKE_CPP, SelfUnit)),
                        3 => out.push(cast(SPELL_THADDIUS_CHAIN_LIGHTNING_LIKE_CPP, RandomPlayer)),
                        4 => out.push(cast(SPELL_THADDIUS_BERSERK_LIKE_CPP, SelfUnit)),
                        _ => {}
                    }
                }
            }
            Self::FourHorsemen {
                in_combat,
                total_marks,
                berserked,
                timers,
                ..
            } => {
                if !*in_combat {
                    return out;
                }
                for ev in tick_naxx_toc_timers(timers, diff_ms, 0xFF) {
                    match ev {
                        1 => {
                            *total_marks = total_marks.saturating_add(1);
                            out.push(cast(SPELL_HORSEMEN_BARON_MARK_LIKE_CPP, SelfUnit));
                            out.push(cast(SPELL_HORSEMEN_THANE_MARK_LIKE_CPP, SelfUnit));
                            out.push(cast(SPELL_HORSEMEN_LADY_MARK_LIKE_CPP, SelfUnit));
                            out.push(cast(SPELL_HORSEMEN_SIR_MARK_LIKE_CPP, SelfUnit));
                            if *total_marks >= 100 && !*berserked {
                                *berserked = true;
                                out.push(cast(SPELL_HORSEMEN_BERSERK_LIKE_CPP, SelfUnit));
                            }
                        }
                        2 => {
                            out.push(cast(SPELL_HORSEMEN_METEOR_LIKE_CPP, CurrentVictim));
                            out.push(cast(SPELL_HORSEMEN_VOID_ZONE_LIKE_CPP, RandomPlayer));
                            out.push(cast(SPELL_HORSEMEN_UNHOLY_SHADOW_LIKE_CPP, CurrentVictim));
                        }
                        _ => {}
                    }
                }
            }
            Self::Sapphiron {
                difficulty,
                in_combat,
                phase,
                icebolts_remaining,
                timers,
            } => {
                if !*in_combat {
                    return out;
                }
                let mask = 1u8 << (*phase - 1);
                for ev in tick_naxx_toc_timers(timers, diff_ms, mask) {
                    match ev {
                        1 => out.push(cast(SPELL_SAPPHIRON_CLEAVE_LIKE_CPP, CurrentVictim)),
                        2 => out.push(cast(SPELL_SAPPHIRON_LIFE_DRAIN_LIKE_CPP, RandomPlayer)),
                        3 => out.push(cast(SPELL_SAPPHIRON_BLIZZARD_LIKE_CPP, RandomPlayer)),
                        4 if hp_pct > 10 => {
                            *phase = 2;
                            *icebolts_remaining = if difficulty.is_25_man() { 3 } else { 2 };
                            timers.push(tm(6, 4_000, Some(4_000), 0x02));
                        }
                        5 => out.push(cast(SPELL_SAPPHIRON_BERSERK_LIKE_CPP, SelfUnit)),
                        6 => {
                            if *icebolts_remaining > 0 {
                                *icebolts_remaining -= 1;
                                out.push(cast(SPELL_SAPPHIRON_ICEBOLT_LIKE_CPP, RandomPlayer));
                            } else {
                                out.push(cast(SPELL_SAPPHIRON_FROST_BREATH_LIKE_CPP, SelfUnit));
                                *phase = 1;
                                timers.retain(|t| t.event_id != 6);
                                timers.push(tm(4, 45_000, None, 0x01));
                            }
                        }
                        _ => {}
                    }
                }
            }
            Self::NorthrendBeasts {
                in_combat,
                stage,
                timers,
                ..
            } => {
                if !*in_combat {
                    return out;
                }
                let mask = 1u8 << (*stage - 1);
                for ev in tick_naxx_toc_timers(timers, diff_ms, mask) {
                    match ev {
                        1 => out.push(cast(SPELL_BEASTS_IMPALE_LIKE_CPP, CurrentVictim)),
                        2 => out.push(cast(SPELL_BEASTS_STAGGERING_STOMP_LIKE_CPP, SelfUnit)),
                        3 => out.push(cast(SPELL_BEASTS_FIRE_BOMB_LIKE_CPP, RandomPlayer)),
                        4 => out.push(cast(SPELL_BEASTS_SUBMERGE_LIKE_CPP, SelfUnit)),
                        5 => out.push(cast(SPELL_BEASTS_ARCTIC_BREATH_LIKE_CPP, RandomPlayer)),
                        6 => {
                            out.push(cast(SPELL_BEASTS_MASSIVE_CRASH_LIKE_CPP, SelfUnit));
                            out.push(cast(SPELL_BEASTS_FURIOUS_CHARGE_LIKE_CPP, RandomPlayer));
                        }
                        _ => {}
                    }
                }
            }
            Self::FactionChampions {
                in_combat,
                heroism_used,
                timers,
                ..
            } => {
                if !*in_combat {
                    return out;
                }
                for ev in tick_naxx_toc_timers(timers, diff_ms, 0xFF) {
                    match ev {
                        1 => out.push(cast(SPELL_CHAMPS_HEX_LIKE_CPP, RandomPlayer)),
                        2 => {
                            out.push(cast(SPELL_CHAMPS_DIVINE_SHIELD_LIKE_CPP, SelfUnit));
                            out.push(cast(SPELL_CHAMPS_TRANQUILITY_LIKE_CPP, SelfUnit));
                        }
                        3 if !*heroism_used => {
                            *heroism_used = true;
                            out.push(cast(SPELL_CHAMPS_HEROISM_LIKE_CPP, SelfUnit));
                        }
                        _ => {}
                    }
                }
            }
            Self::TwinValkyr {
                in_combat,
                next_special_is_dark,
                next_special_is_pact,
                timers,
                ..
            } => {
                if !*in_combat {
                    return out;
                }
                for ev in tick_naxx_toc_timers(timers, diff_ms, 0xFF) {
                    match ev {
                        1 => {
                            out.push(cast(SPELL_VALKYR_LIGHT_SPIKE_LIKE_CPP, CurrentVictim));
                            out.push(cast(SPELL_VALKYR_DARK_SPIKE_LIKE_CPP, CurrentVictim));
                        }
                        2 => {
                            if *next_special_is_pact {
                                let (shield, pact) = if *next_special_is_dark {
                                    (
                                        SPELL_VALKYR_DARK_SHIELD_LIKE_CPP,
                                        SPELL_VALKYR_DARK_PACT_LIKE_CPP,
                                    )
                                } else {
                                    (
                                        SPELL_VALKYR_LIGHT_SHIELD_LIKE_CPP,
                                        SPELL_VALKYR_LIGHT_PACT_LIKE_CPP,
                                    )
                                };
                                out.push(cast(shield, SelfUnit));
                                out.push(cast(pact, SelfUnit));
                            } else {
                                out.push(cast(
                                    if *next_special_is_dark {
                                        SPELL_VALKYR_DARK_VORTEX_LIKE_CPP
                                    } else {
                                        SPELL_VALKYR_LIGHT_VORTEX_LIKE_CPP
                                    },
                                    SelfUnit,
                                ));
                            }
                            *next_special_is_dark = !*next_special_is_dark;
                            *next_special_is_pact = !*next_special_is_pact;
                        }
                        3 => out.push(cast(SPELL_HORSEMEN_BERSERK_LIKE_CPP, SelfUnit)),
                        _ => {}
                    }
                }
            }
        }
        out
    }

    /// Complete the encounter (`JustDied`) and emit `EncounterStateLikeCpp::Done`.
    pub fn on_death_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        match self {
            Self::Heigan {
                in_combat, timers, ..
            }
            | Self::Loatheb {
                in_combat, timers, ..
            }
            | Self::Thaddius {
                in_combat, timers, ..
            }
            | Self::FourHorsemen {
                in_combat, timers, ..
            }
            | Self::Sapphiron {
                in_combat, timers, ..
            }
            | Self::NorthrendBeasts {
                in_combat, timers, ..
            }
            | Self::FactionChampions {
                in_combat, timers, ..
            }
            | Self::TwinValkyr {
                in_combat, timers, ..
            } => {
                *in_combat = false;
                timers.clear();
            }
        }
        vec![BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id_like_cpp(),
            boss_id: self.boss_id_like_cpp(),
            state: EncounterStateLikeCpp::Done,
        }]
    }

    /// Reset on wipe/evade (`EnterEvadeMode`) and emit `EncounterStateLikeCpp::Fail`.
    pub fn on_evade_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        match self {
            Self::Heigan {
                in_combat,
                phase,
                timers,
                ..
            }
            | Self::Sapphiron {
                in_combat,
                phase,
                timers,
                ..
            } => {
                *in_combat = false;
                *phase = 1;
                timers.clear();
            }
            Self::Loatheb {
                in_combat,
                elapsed_ms,
                doom_accelerated,
                timers,
                ..
            } => {
                *in_combat = false;
                *elapsed_ms = 0;
                *doom_accelerated = false;
                timers.clear();
            }
            Self::Thaddius {
                in_combat,
                phase,
                feugen_dead,
                stalagg_dead,
                revive_window_ms,
                timers,
                ..
            } => {
                *in_combat = false;
                *phase = 1;
                *feugen_dead = false;
                *stalagg_dead = false;
                *revive_window_ms = 0;
                timers.clear();
            }
            Self::FourHorsemen {
                in_combat,
                horsemen_defeated,
                total_marks,
                berserked,
                timers,
                ..
            } => {
                *in_combat = false;
                *horsemen_defeated = 0;
                *total_marks = 0;
                *berserked = false;
                timers.clear();
            }
            Self::NorthrendBeasts {
                in_combat,
                stage,
                jormungars_killed,
                jormungar_enraged,
                timers,
                ..
            } => {
                *in_combat = false;
                *stage = 1;
                *jormungars_killed = 0;
                *jormungar_enraged = false;
                timers.clear();
            }
            Self::FactionChampions {
                in_combat,
                champions_defeated,
                heroism_used,
                timers,
                ..
            } => {
                *in_combat = false;
                *champions_defeated = 0;
                *heroism_used = false;
                timers.clear();
            }
            Self::TwinValkyr {
                in_combat,
                next_special_is_dark,
                next_special_is_pact,
                timers,
                ..
            } => {
                *in_combat = false;
                *next_special_is_dark = false;
                *next_special_is_pact = false;
                timers.clear();
            }
        }
        vec![BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id_like_cpp(),
            boss_id: self.boss_id_like_cpp(),
            state: EncounterStateLikeCpp::Fail,
        }]
    }
}

fn tick_naxx_toc_timers(timers: &mut Vec<NaxxTocTimer>, diff_ms: u32, active_mask: u8) -> Vec<u16> {
    let mut fired = Vec::new();
    let mut i = 0;
    while i < timers.len() {
        if (timers[i].phase_mask & active_mask) == 0 {
            i += 1;
            continue;
        }
        if diff_ms >= timers[i].remaining_ms {
            fired.push(timers[i].event_id);
            if let Some(repeat) = timers[i].repeat_ms {
                timers[i].remaining_ms = repeat;
                i += 1;
            } else {
                timers.remove(i);
            }
        } else {
            timers[i].remaining_ms -= diff_ms;
            i += 1;
        }
    }
    fired
}
