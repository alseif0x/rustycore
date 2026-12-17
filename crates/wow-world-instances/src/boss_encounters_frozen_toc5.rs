// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.64 concrete WotLK 3.4.3 5-man dungeon boss encounter scripts completing
//! **Forge of Souls (2/2)**, **Pit of Saron (3/3)**, **Halls of Reflection (3/3)**, and
//! **Trial of the Champion (4/4 boss slots)** (`L15` / `#48`):
//! - Forge of Souls (`632`): Bronjahm, Devourer of Souls
//! - Pit of Saron (`658`): Forgemaster Garfrost, Krick & Ick, Scourgelord Tyrannus
//! - Halls of Reflection (`668`): The Lich King Escape (joins Falric & Marwyn in P2.38)
//! - Trial of the Champion (`650`): Grand Champions, Eadric the Pure, Confessor Paletress, The Black Knight

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
};
use crate::instance_blueprints_more::{
    INSTANCE_MAP_FORGE_OF_SOULS_LIKE_CPP, INSTANCE_MAP_HALLS_OF_REFLECTION_LIKE_CPP,
    INSTANCE_MAP_PIT_OF_SARON_LIKE_CPP, INSTANCE_MAP_TRIAL_OF_THE_CHAMPION_LIKE_CPP,
};
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 NPC Entries & Instance Boss Indices ────────────────

pub const NPC_BRONJAHM_LIKE_CPP: u32 = 36_497;
pub const BOSS_ID_BRONJAHM_LIKE_CPP: u32 = 0;

pub const NPC_DEVOURER_OF_SOULS_LIKE_CPP: u32 = 36_502;
pub const BOSS_ID_DEVOURER_OF_SOULS_LIKE_CPP: u32 = 1;

pub const NPC_GARFROST_LIKE_CPP: u32 = 36_494;
pub const BOSS_ID_GARFROST_LIKE_CPP: u32 = 0;

pub const NPC_ICK_LIKE_CPP: u32 = 36_476;
pub const NPC_KRICK_LIKE_CPP: u32 = 36_477;
pub const BOSS_ID_KRICK_AND_ICK_LIKE_CPP: u32 = 1;

pub const NPC_TYRANNUS_LIKE_CPP: u32 = 36_658;
pub const BOSS_ID_TYRANNUS_LIKE_CPP: u32 = 2;

pub const NPC_HOR_LICH_KING_ESCAPE_LIKE_CPP: u32 = 36_954;
pub const BOSS_ID_HOR_LICH_KING_ESCAPE_LIKE_CPP: u32 = 2;

pub const NPC_TOC5_JACOB_LIKE_CPP: u32 = 34_705;
pub const NPC_TOC5_MOKRA_LIKE_CPP: u32 = 35_572;
pub const BOSS_ID_GRAND_CHAMPIONS_LIKE_CPP: u32 = 0;

pub const NPC_EADRIC_THE_PURE_LIKE_CPP: u32 = 35_119;
pub const BOSS_ID_EADRIC_THE_PURE_LIKE_CPP: u32 = 1;

pub const NPC_CONFESSOR_PALETRESS_LIKE_CPP: u32 = 34_928;
pub const BOSS_ID_CONFESSOR_PALETRESS_LIKE_CPP: u32 = 2;

pub const NPC_THE_BLACK_KNIGHT_LIKE_CPP: u32 = 35_451;
pub const BOSS_ID_THE_BLACK_KNIGHT_LIKE_CPP: u32 = 3;

// ── Exact C++ 3.4.3 Spell IDs ────────────────────────────────────────────────

pub const SPELL_BRONJAHM_MAGICS_BANE_LIKE_CPP: u32 = 68_793;
pub const SPELL_BRONJAHM_SHADOW_BOLT_LIKE_CPP: u32 = 70_043;
pub const SPELL_BRONJAHM_CORRUPT_SOUL_LIKE_CPP: u32 = 68_839;
pub const SPELL_BRONJAHM_CONSUME_SOUL_LIKE_CPP: u32 = 68_861;
pub const SPELL_BRONJAHM_TELEPORT_LIKE_CPP: u32 = 68_988;
pub const SPELL_BRONJAHM_FEAR_LIKE_CPP: u32 = 68_950;
pub const SPELL_BRONJAHM_SOULSTORM_LIKE_CPP: u32 = 68_872;

pub const SPELL_DEVOURER_PHANTOM_BLAST_LIKE_CPP: u32 = 68_982;
pub const SPELL_DEVOURER_MIRRORED_SOUL_LIKE_CPP: u32 = 69_051;
pub const SPELL_DEVOURER_WELL_OF_SOULS_LIKE_CPP: u32 = 68_820;
pub const SPELL_DEVOURER_UNLEASHED_SOULS_LIKE_CPP: u32 = 68_939;
pub const SPELL_DEVOURER_WAILING_START_LIKE_CPP: u32 = 68_912;
pub const SPELL_DEVOURER_WAILING_SOULS_LIKE_CPP: u32 = 68_873;

pub const SPELL_GARFROST_PERMAFROST_LIKE_CPP: u32 = 70_326;
pub const SPELL_GARFROST_THROW_SARONITE_LIKE_CPP: u32 = 68_788;
pub const SPELL_GARFROST_THUNDERING_STOMP_LIKE_CPP: u32 = 68_771;
pub const SPELL_GARFROST_CHILLING_WAVE_LIKE_CPP: u32 = 68_778;
pub const SPELL_GARFROST_DEEP_FREEZE_LIKE_CPP: u32 = 70_381;
pub const SPELL_GARFROST_FORGE_BLADE_LIKE_CPP: u32 = 68_774;
pub const SPELL_GARFROST_FORGE_MACE_LIKE_CPP: u32 = 68_785;

pub const SPELL_ICK_MIGHTY_KICK_LIKE_CPP: u32 = 69_021;
pub const SPELL_KRICK_SHADOW_BOLT_LIKE_CPP: u32 = 69_028;
pub const SPELL_KRICK_TOXIC_WASTE_LIKE_CPP: u32 = 69_024;
pub const SPELL_ICK_POISON_NOVA_LIKE_CPP: u32 = 68_989;
pub const SPELL_ICK_PURSUIT_LIKE_CPP: u32 = 68_987;
pub const SPELL_KRICK_EXPLOSIVE_BARRAGE_LIKE_CPP: u32 = 69_012;

pub const SPELL_TYRANNUS_OVERLORD_BRAND_LIKE_CPP: u32 = 69_172;
pub const SPELL_TYRANNUS_FORCEFUL_SMASH_LIKE_CPP: u32 = 69_155;
pub const SPELL_TYRANNUS_UNHOLY_POWER_LIKE_CPP: u32 = 69_167;
pub const SPELL_TYRANNUS_MARK_OF_RIMEFANG_LIKE_CPP: u32 = 69_275;
pub const SPELL_TYRANNUS_HOARFROST_LIKE_CPP: u32 = 69_246;
pub const SPELL_TYRANNUS_ICY_BLAST_LIKE_CPP: u32 = 69_232;

pub const SPELL_HOR_LK_REMORSELESS_WINTER_LIKE_CPP: u32 = 69_780;
pub const SPELL_HOR_LK_PAIN_AND_SUFFERING_LIKE_CPP: u32 = 74_115;
pub const SPELL_HOR_LK_SUMMON_ICE_WALL_LIKE_CPP: u32 = 69_768;

pub const SPELL_GC_CHARGE_LIKE_CPP: u32 = 63_010;
pub const SPELL_GC_SHIELD_BREAKER_LIKE_CPP: u32 = 68_504;
pub const SPELL_GC_MORTAL_STRIKE_N_LIKE_CPP: u32 = 68_783;
pub const SPELL_GC_MORTAL_STRIKE_H_LIKE_CPP: u32 = 68_784;
pub const SPELL_GC_BLADESTORM_LIKE_CPP: u32 = 63_784;

pub const SPELL_EADRIC_HAMMER_JUSTICE_LIKE_CPP: u32 = 66_863;
pub const SPELL_EADRIC_HAMMER_RIGHTEOUS_LIKE_CPP: u32 = 66_867;
pub const SPELL_EADRIC_RADIANCE_LIKE_CPP: u32 = 66_935;
pub const SPELL_EADRIC_VENGEANCE_LIKE_CPP: u32 = 66_865;

pub const SPELL_PALETRESS_SMITE_N_LIKE_CPP: u32 = 66_536;
pub const SPELL_PALETRESS_SMITE_H_LIKE_CPP: u32 = 67_674;
pub const SPELL_PALETRESS_HOLY_FIRE_N_LIKE_CPP: u32 = 66_538;
pub const SPELL_PALETRESS_HOLY_FIRE_H_LIKE_CPP: u32 = 67_676;
pub const SPELL_PALETRESS_RENEW_N_LIKE_CPP: u32 = 66_537;
pub const SPELL_PALETRESS_RENEW_H_LIKE_CPP: u32 = 67_675;
pub const SPELL_PALETRESS_HOLY_NOVA_LIKE_CPP: u32 = 66_546;
pub const SPELL_PALETRESS_SHIELD_LIKE_CPP: u32 = 66_515;
pub const SPELL_PALETRESS_CONFESS_LIKE_CPP: u32 = 66_680;
pub const SPELL_PALETRESS_SUMMON_MEMORY_LIKE_CPP: u32 = 66_545;

pub const SPELL_BK_PLAGUE_STRIKE_LIKE_CPP: u32 = 67_724;
pub const SPELL_BK_ICY_TOUCH_N_LIKE_CPP: u32 = 67_718;
pub const SPELL_BK_ICY_TOUCH_H_LIKE_CPP: u32 = 67_881;
pub const SPELL_BK_OBLITERATE_N_LIKE_CPP: u32 = 67_725;
pub const SPELL_BK_OBLITERATE_H_LIKE_CPP: u32 = 67_883;
pub const SPELL_BK_DEATH_RESPITE_LIKE_CPP: u32 = 67_745;
pub const SPELL_BK_ARMY_OF_DEAD_LIKE_CPP: u32 = 67_761;
pub const SPELL_BK_DESECRATION_LIKE_CPP: u32 = 67_778;
pub const SPELL_BK_GHOUL_EXPLODE_LIKE_CPP: u32 = 67_751;
pub const SPELL_BK_DEATH_BITE_N_LIKE_CPP: u32 = 67_808;
pub const SPELL_BK_DEATH_BITE_H_LIKE_CPP: u32 = 67_875;
pub const SPELL_BK_MARKED_FOR_DEATH_LIKE_CPP: u32 = 67_882;
pub const SPELL_BK_RES_LIKE_CPP: u32 = 67_693;

/// Selector for the 10 Frozen Halls & Trial of the Champion 5-man encounters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrozenToc5BossKindLikeCpp {
    Bronjahm,
    DevourerOfSouls,
    Garfrost,
    KrickAndIck,
    Tyrannus,
    LichKingEscapeHor,
    GrandChampions,
    EadricThePure,
    ConfessorPaletress,
    TheBlackKnight,
}

#[derive(Debug, Clone, Copy)]
struct EncTimer {
    id: u16,
    rem_ms: u32,
    rep_ms: Option<u32>,
    mask: u8,
}

const fn tm(id: u16, rem_ms: u32, rep_ms: Option<u32>, mask: u8) -> EncTimer {
    EncTimer {
        id,
        rem_ms,
        rep_ms,
        mask,
    }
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

/// Compact state machine for FoS (2/2), PoS (3/3), HoR Escape (3/3), and ToC5 (4/4).
#[derive(Debug, Clone)]
pub struct WotlkFrozenToc5BossLikeCpp {
    pub kind: FrozenToc5BossKindLikeCpp,
    pub difficulty: RaidDifficultyLikeCpp,
    pub engaged: bool,
    pub phase: u8,
    /// Multi-purpose counter (Ick special index, HoR broken ice walls, ToC5 champions defeated).
    pub counter: u8,
    /// Bitmask (Paletress `0x01` memory summoned / `0x02` shield active).
    pub flags: u8,
    timers: Vec<EncTimer>,
}

impl WotlkFrozenToc5BossLikeCpp {
    #[must_use]
    pub fn for_npc_entry_like_cpp(
        npc_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        let kind = match npc_entry {
            NPC_BRONJAHM_LIKE_CPP => FrozenToc5BossKindLikeCpp::Bronjahm,
            NPC_DEVOURER_OF_SOULS_LIKE_CPP => FrozenToc5BossKindLikeCpp::DevourerOfSouls,
            NPC_GARFROST_LIKE_CPP => FrozenToc5BossKindLikeCpp::Garfrost,
            NPC_ICK_LIKE_CPP | NPC_KRICK_LIKE_CPP => FrozenToc5BossKindLikeCpp::KrickAndIck,
            NPC_TYRANNUS_LIKE_CPP => FrozenToc5BossKindLikeCpp::Tyrannus,
            NPC_HOR_LICH_KING_ESCAPE_LIKE_CPP => FrozenToc5BossKindLikeCpp::LichKingEscapeHor,
            NPC_TOC5_JACOB_LIKE_CPP | NPC_TOC5_MOKRA_LIKE_CPP => {
                FrozenToc5BossKindLikeCpp::GrandChampions
            }
            NPC_EADRIC_THE_PURE_LIKE_CPP => FrozenToc5BossKindLikeCpp::EadricThePure,
            NPC_CONFESSOR_PALETRESS_LIKE_CPP => FrozenToc5BossKindLikeCpp::ConfessorPaletress,
            NPC_THE_BLACK_KNIGHT_LIKE_CPP => FrozenToc5BossKindLikeCpp::TheBlackKnight,
            _ => return None,
        };
        Some(Self {
            kind,
            difficulty,
            engaged: false,
            phase: 1,
            counter: 0,
            flags: 0,
            timers: Vec::new(),
        })
    }

    #[must_use]
    pub const fn map_id_like_cpp(&self) -> u16 {
        match self.kind {
            FrozenToc5BossKindLikeCpp::Bronjahm | FrozenToc5BossKindLikeCpp::DevourerOfSouls => {
                INSTANCE_MAP_FORGE_OF_SOULS_LIKE_CPP
            }
            FrozenToc5BossKindLikeCpp::Garfrost
            | FrozenToc5BossKindLikeCpp::KrickAndIck
            | FrozenToc5BossKindLikeCpp::Tyrannus => INSTANCE_MAP_PIT_OF_SARON_LIKE_CPP,
            FrozenToc5BossKindLikeCpp::LichKingEscapeHor => {
                INSTANCE_MAP_HALLS_OF_REFLECTION_LIKE_CPP
            }
            FrozenToc5BossKindLikeCpp::GrandChampions
            | FrozenToc5BossKindLikeCpp::EadricThePure
            | FrozenToc5BossKindLikeCpp::ConfessorPaletress
            | FrozenToc5BossKindLikeCpp::TheBlackKnight => {
                INSTANCE_MAP_TRIAL_OF_THE_CHAMPION_LIKE_CPP
            }
        }
    }

    #[must_use]
    pub const fn boss_id_like_cpp(&self) -> u32 {
        match self.kind {
            FrozenToc5BossKindLikeCpp::Bronjahm => BOSS_ID_BRONJAHM_LIKE_CPP,
            FrozenToc5BossKindLikeCpp::DevourerOfSouls => BOSS_ID_DEVOURER_OF_SOULS_LIKE_CPP,
            FrozenToc5BossKindLikeCpp::Garfrost => BOSS_ID_GARFROST_LIKE_CPP,
            FrozenToc5BossKindLikeCpp::KrickAndIck => BOSS_ID_KRICK_AND_ICK_LIKE_CPP,
            FrozenToc5BossKindLikeCpp::Tyrannus => BOSS_ID_TYRANNUS_LIKE_CPP,
            FrozenToc5BossKindLikeCpp::LichKingEscapeHor => BOSS_ID_HOR_LICH_KING_ESCAPE_LIKE_CPP,
            FrozenToc5BossKindLikeCpp::GrandChampions => BOSS_ID_GRAND_CHAMPIONS_LIKE_CPP,
            FrozenToc5BossKindLikeCpp::EadricThePure => BOSS_ID_EADRIC_THE_PURE_LIKE_CPP,
            FrozenToc5BossKindLikeCpp::ConfessorPaletress => BOSS_ID_CONFESSOR_PALETRESS_LIKE_CPP,
            FrozenToc5BossKindLikeCpp::TheBlackKnight => BOSS_ID_THE_BLACK_KNIGHT_LIKE_CPP,
        }
    }

    fn boss_state(&self, state: EncounterStateLikeCpp) -> BossEncounterActionLikeCpp {
        BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id_like_cpp(),
            boss_id: self.boss_id_like_cpp(),
            state,
        }
    }

    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        use BossSpellTargetLikeCpp::SelfUnit;
        self.engaged = true;
        self.phase = 1;
        self.counter = 0;
        self.flags = 0;
        let mut out = vec![self.boss_state(EncounterStateLikeCpp::InProgress)];
        self.timers = match self.kind {
            FrozenToc5BossKindLikeCpp::Bronjahm => vec![
                tm(1, 8_000, Some(10_000), 0x01),
                tm(2, 2_000, Some(2_500), 0xFF),
                tm(3, 25_000, Some(25_000), 0x01),
                tm(4, 12_000, Some(12_000), 0x02),
            ],
            FrozenToc5BossKindLikeCpp::DevourerOfSouls => vec![
                tm(1, 5_000, Some(5_000), 0xFF),
                tm(2, 8_000, Some(20_000), 0xFF),
                tm(3, 12_000, Some(20_000), 0xFF),
                tm(4, 20_000, Some(30_000), 0xFF),
                tm(5, 60_000, Some(60_000), 0xFF),
            ],
            FrozenToc5BossKindLikeCpp::Garfrost => {
                out.push(trig(SPELL_GARFROST_PERMAFROST_LIKE_CPP, SelfUnit));
                vec![
                    tm(1, 7_000, Some(10_000), 0xFF),
                    tm(2, 10_000, Some(14_000), 0x06), // P2 & P3
                    tm(3, 15_000, Some(20_000), 0x04), // P3
                ]
            }
            FrozenToc5BossKindLikeCpp::KrickAndIck => vec![
                tm(1, 20_000, Some(25_000), 0xFF),
                tm(2, 3_000, Some(4_000), 0xFF),
                tm(3, 5_000, Some(10_000), 0xFF),
                tm(4, 30_000, Some(30_000), 0xFF),
            ],
            FrozenToc5BossKindLikeCpp::Tyrannus => vec![
                tm(1, 12_000, Some(15_000), 0xFF),
                tm(2, 10_000, Some(40_000), 0xFF),
                tm(3, 25_000, Some(25_000), 0xFF),
                tm(4, 8_000, Some(10_000), 0xFF),
            ],
            FrozenToc5BossKindLikeCpp::LichKingEscapeHor => {
                out.push(trig(SPELL_HOR_LK_REMORSELESS_WINTER_LIKE_CPP, SelfUnit));
                vec![
                    tm(1, 5_000, Some(5_000), 0xFF),
                    tm(2, 10_000, None, 0xFF),
                ]
            }
            FrozenToc5BossKindLikeCpp::GrandChampions => vec![
                tm(1, 4_000, Some(10_000), 0xFF),
                tm(2, 6_000, Some(12_000), 0xFF),
                tm(3, 8_000, Some(10_000), 0xFF),
                tm(4, 15_000, Some(20_000), 0xFF),
            ],
            FrozenToc5BossKindLikeCpp::EadricThePure => vec![
                tm(1, 15_000, Some(25_000), 0xFF),
                tm(2, 10_000, Some(16_000), 0xFF),
                tm(3, 20_000, Some(20_000), 0xFF),
            ],
            FrozenToc5BossKindLikeCpp::ConfessorPaletress => vec![
                tm(1, 2_000, Some(3_000), 0xFF),
                tm(2, 9_000, Some(12_000), 0xFF),
                tm(3, 18_000, Some(20_000), 0xFF),
                tm(4, 25_000, Some(30_000), 0xFF),
            ],
            FrozenToc5BossKindLikeCpp::TheBlackKnight => vec![
                tm(1, 5_000, Some(8_000), 0x03),
                tm(2, 7_000, Some(9_000), 0x03),
                tm(3, 12_000, Some(15_000), 0x03),
                tm(4, 10_000, Some(14_000), 0x01),
                tm(5, 6_000, Some(15_000), 0x02),
                tm(6, 10_000, Some(10_000), 0x02),
                tm(7, 4_000, Some(6_000), 0x04),
                tm(8, 10_000, Some(12_000), 0x04),
            ],
        };
        out
    }

    pub fn on_bronjahm_soul_fragment_reached_like_cpp(&self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != FrozenToc5BossKindLikeCpp::Bronjahm || !self.engaged {
            return Vec::new();
        }
        vec![trig(
            SPELL_BRONJAHM_CONSUME_SOUL_LIKE_CPP,
            BossSpellTargetLikeCpp::SelfUnit,
        )]
    }

    pub fn on_hor_ice_wall_broken_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != FrozenToc5BossKindLikeCpp::LichKingEscapeHor || !self.engaged {
            return Vec::new();
        }
        self.counter = self.counter.saturating_add(1);
        if self.counter >= 4 {
            return self.on_death_like_cpp();
        }
        vec![trig(
            SPELL_HOR_LK_SUMMON_ICE_WALL_LIKE_CPP,
            BossSpellTargetLikeCpp::SelfUnit,
        )]
    }

    pub fn on_toc5_champion_defeated_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != FrozenToc5BossKindLikeCpp::GrandChampions || !self.engaged {
            return Vec::new();
        }
        self.counter = self.counter.saturating_add(1);
        if self.counter >= 3 {
            return self.on_death_like_cpp();
        }
        Vec::new()
    }

    pub fn on_paletress_memory_died_like_cpp(&mut self) {
        if self.kind == FrozenToc5BossKindLikeCpp::ConfessorPaletress {
            self.flags &= !0x02;
        }
    }

    #[must_use]
    pub const fn is_paletress_shielded_like_cpp(&self) -> bool {
        matches!(self.kind, FrozenToc5BossKindLikeCpp::ConfessorPaletress)
            && (self.flags & 0x02) != 0
    }

    /// Advance The Black Knight through his 3 phases (Undead -> Skeleton -> Ghost -> Done).
    pub fn on_black_knight_phase_died_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != FrozenToc5BossKindLikeCpp::TheBlackKnight || !self.engaged {
            return Vec::new();
        }
        if self.phase < 3 {
            self.phase += 1;
            let mut out = vec![trig(
                SPELL_BK_RES_LIKE_CPP,
                BossSpellTargetLikeCpp::SelfUnit,
            )];
            if self.phase == 2 {
                out.push(trig(
                    SPELL_BK_ARMY_OF_DEAD_LIKE_CPP,
                    BossSpellTargetLikeCpp::SelfUnit,
                ));
            }
            out
        } else {
            self.on_death_like_cpp()
        }
    }

    pub fn tick_like_cpp(&mut self, diff_ms: u32, hp_pct: u8) -> Vec<BossEncounterActionLikeCpp> {
        use BossSpellTargetLikeCpp::{CurrentVictim, RandomPlayer, SelfUnit};
        if !self.engaged {
            return Vec::new();
        }
        let mut out = Vec::new();
        let heroic = self.difficulty.is_heroic();

        match self.kind {
            FrozenToc5BossKindLikeCpp::Bronjahm if self.phase == 1 && hp_pct <= 30 => {
                self.phase = 2;
                out.push(trig(SPELL_BRONJAHM_TELEPORT_LIKE_CPP, SelfUnit));
                out.push(trig(SPELL_BRONJAHM_SOULSTORM_LIKE_CPP, SelfUnit));
            }
            FrozenToc5BossKindLikeCpp::Garfrost if self.phase == 1 && hp_pct <= 66 => {
                self.phase = 2;
                out.push(cast(SPELL_GARFROST_THUNDERING_STOMP_LIKE_CPP, SelfUnit));
                out.push(trig(SPELL_GARFROST_FORGE_BLADE_LIKE_CPP, SelfUnit));
            }
            FrozenToc5BossKindLikeCpp::Garfrost if self.phase == 2 && hp_pct <= 33 => {
                self.phase = 3;
                out.push(cast(SPELL_GARFROST_THUNDERING_STOMP_LIKE_CPP, SelfUnit));
                out.push(trig(SPELL_GARFROST_FORGE_MACE_LIKE_CPP, SelfUnit));
            }
            FrozenToc5BossKindLikeCpp::ConfessorPaletress
                if (self.flags & 0x01) == 0 && hp_pct <= 25 =>
            {
                self.flags |= 0x03;
                out.push(trig(SPELL_PALETRESS_CONFESS_LIKE_CPP, SelfUnit));
                out.push(trig(SPELL_PALETRESS_SHIELD_LIKE_CPP, SelfUnit));
                out.push(trig(SPELL_PALETRESS_SUMMON_MEMORY_LIKE_CPP, SelfUnit));
            }
            _ => {}
        }

        let active_mask = 1u8 << (self.phase.saturating_sub(1).min(7));
        let mut fired = Vec::new();
        let mut i = 0;
        while i < self.timers.len() {
            if (self.timers[i].mask & active_mask) == 0 {
                i += 1;
                continue;
            }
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

        for id in fired {
            match (self.kind, id) {
                (FrozenToc5BossKindLikeCpp::Bronjahm, 1) => {
                    out.push(cast(SPELL_BRONJAHM_MAGICS_BANE_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::Bronjahm, 2) => {
                    out.push(cast(SPELL_BRONJAHM_SHADOW_BOLT_LIKE_CPP, CurrentVictim));
                }
                (FrozenToc5BossKindLikeCpp::Bronjahm, 3) => {
                    out.push(cast(SPELL_BRONJAHM_CORRUPT_SOUL_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::Bronjahm, 4) => {
                    out.push(cast(SPELL_BRONJAHM_FEAR_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::DevourerOfSouls, 1) => {
                    out.push(cast(SPELL_DEVOURER_PHANTOM_BLAST_LIKE_CPP, CurrentVictim));
                }
                (FrozenToc5BossKindLikeCpp::DevourerOfSouls, 2) => {
                    out.push(cast(SPELL_DEVOURER_MIRRORED_SOUL_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::DevourerOfSouls, 3) => {
                    out.push(cast(SPELL_DEVOURER_WELL_OF_SOULS_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::DevourerOfSouls, 4) => {
                    out.push(cast(SPELL_DEVOURER_UNLEASHED_SOULS_LIKE_CPP, SelfUnit));
                }
                (FrozenToc5BossKindLikeCpp::DevourerOfSouls, 5) => {
                    out.push(cast(SPELL_DEVOURER_WAILING_START_LIKE_CPP, RandomPlayer));
                    out.push(trig(SPELL_DEVOURER_WAILING_SOULS_LIKE_CPP, SelfUnit));
                }
                (FrozenToc5BossKindLikeCpp::Garfrost, 1) => {
                    out.push(cast(SPELL_GARFROST_THROW_SARONITE_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::Garfrost, 2) => {
                    out.push(cast(SPELL_GARFROST_CHILLING_WAVE_LIKE_CPP, CurrentVictim));
                }
                (FrozenToc5BossKindLikeCpp::Garfrost, 3) => {
                    out.push(cast(SPELL_GARFROST_DEEP_FREEZE_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::KrickAndIck, 1) => {
                    out.push(cast(SPELL_ICK_MIGHTY_KICK_LIKE_CPP, CurrentVictim));
                }
                (FrozenToc5BossKindLikeCpp::KrickAndIck, 2) => {
                    out.push(cast(SPELL_KRICK_SHADOW_BOLT_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::KrickAndIck, 3) => {
                    out.push(cast(SPELL_KRICK_TOXIC_WASTE_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::KrickAndIck, 4) => {
                    let spell = match self.counter % 3 {
                        0 => SPELL_ICK_POISON_NOVA_LIKE_CPP,
                        1 => SPELL_ICK_PURSUIT_LIKE_CPP,
                        _ => SPELL_KRICK_EXPLOSIVE_BARRAGE_LIKE_CPP,
                    };
                    self.counter = self.counter.wrapping_add(1);
                    out.push(cast(spell, SelfUnit));
                }
                (FrozenToc5BossKindLikeCpp::Tyrannus, 1) => {
                    out.push(cast(SPELL_TYRANNUS_OVERLORD_BRAND_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::Tyrannus, 2) => {
                    out.push(cast(SPELL_TYRANNUS_FORCEFUL_SMASH_LIKE_CPP, CurrentVictim));
                    out.push(trig(SPELL_TYRANNUS_UNHOLY_POWER_LIKE_CPP, SelfUnit));
                }
                (FrozenToc5BossKindLikeCpp::Tyrannus, 3) => {
                    out.push(cast(SPELL_TYRANNUS_MARK_OF_RIMEFANG_LIKE_CPP, RandomPlayer));
                    out.push(trig(SPELL_TYRANNUS_HOARFROST_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::Tyrannus, 4) => {
                    out.push(cast(SPELL_TYRANNUS_ICY_BLAST_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::LichKingEscapeHor, 1) => {
                    out.push(trig(SPELL_HOR_LK_PAIN_AND_SUFFERING_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::LichKingEscapeHor, 2) => {
                    out.push(trig(SPELL_HOR_LK_SUMMON_ICE_WALL_LIKE_CPP, SelfUnit));
                }
                (FrozenToc5BossKindLikeCpp::GrandChampions, 1) => {
                    out.push(cast(SPELL_GC_CHARGE_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::GrandChampions, 2) => {
                    out.push(cast(SPELL_GC_SHIELD_BREAKER_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::GrandChampions, 3) => {
                    out.push(cast(
                        if heroic {
                            SPELL_GC_MORTAL_STRIKE_H_LIKE_CPP
                        } else {
                            SPELL_GC_MORTAL_STRIKE_N_LIKE_CPP
                        },
                        CurrentVictim,
                    ));
                }
                (FrozenToc5BossKindLikeCpp::GrandChampions, 4) => {
                    out.push(cast(SPELL_GC_BLADESTORM_LIKE_CPP, SelfUnit));
                }
                (FrozenToc5BossKindLikeCpp::EadricThePure, 1) => {
                    out.push(cast(SPELL_EADRIC_HAMMER_JUSTICE_LIKE_CPP, RandomPlayer));
                    out.push(cast(SPELL_EADRIC_HAMMER_RIGHTEOUS_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::EadricThePure, 2) => {
                    out.push(cast(SPELL_EADRIC_RADIANCE_LIKE_CPP, SelfUnit));
                }
                (FrozenToc5BossKindLikeCpp::EadricThePure, 3) => {
                    out.push(trig(SPELL_EADRIC_VENGEANCE_LIKE_CPP, SelfUnit));
                }
                (FrozenToc5BossKindLikeCpp::ConfessorPaletress, 1) => {
                    out.push(cast(
                        if heroic {
                            SPELL_PALETRESS_SMITE_H_LIKE_CPP
                        } else {
                            SPELL_PALETRESS_SMITE_N_LIKE_CPP
                        },
                        CurrentVictim,
                    ));
                }
                (FrozenToc5BossKindLikeCpp::ConfessorPaletress, 2) => {
                    out.push(cast(
                        if heroic {
                            SPELL_PALETRESS_HOLY_FIRE_H_LIKE_CPP
                        } else {
                            SPELL_PALETRESS_HOLY_FIRE_N_LIKE_CPP
                        },
                        RandomPlayer,
                    ));
                }
                (FrozenToc5BossKindLikeCpp::ConfessorPaletress, 3) => {
                    out.push(cast(
                        if heroic {
                            SPELL_PALETRESS_RENEW_H_LIKE_CPP
                        } else {
                            SPELL_PALETRESS_RENEW_N_LIKE_CPP
                        },
                        SelfUnit,
                    ));
                }
                (FrozenToc5BossKindLikeCpp::ConfessorPaletress, 4) => {
                    out.push(cast(SPELL_PALETRESS_HOLY_NOVA_LIKE_CPP, SelfUnit));
                }
                (FrozenToc5BossKindLikeCpp::TheBlackKnight, 1) => {
                    out.push(cast(SPELL_BK_PLAGUE_STRIKE_LIKE_CPP, CurrentVictim));
                }
                (FrozenToc5BossKindLikeCpp::TheBlackKnight, 2) => {
                    out.push(cast(
                        if heroic {
                            SPELL_BK_ICY_TOUCH_H_LIKE_CPP
                        } else {
                            SPELL_BK_ICY_TOUCH_N_LIKE_CPP
                        },
                        CurrentVictim,
                    ));
                }
                (FrozenToc5BossKindLikeCpp::TheBlackKnight, 3) => {
                    out.push(cast(
                        if heroic {
                            SPELL_BK_OBLITERATE_H_LIKE_CPP
                        } else {
                            SPELL_BK_OBLITERATE_N_LIKE_CPP
                        },
                        CurrentVictim,
                    ));
                }
                (FrozenToc5BossKindLikeCpp::TheBlackKnight, 4) => {
                    out.push(cast(SPELL_BK_DEATH_RESPITE_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::TheBlackKnight, 5) => {
                    out.push(cast(SPELL_BK_DESECRATION_LIKE_CPP, RandomPlayer));
                }
                (FrozenToc5BossKindLikeCpp::TheBlackKnight, 6) => {
                    out.push(cast(SPELL_BK_GHOUL_EXPLODE_LIKE_CPP, SelfUnit));
                }
                (FrozenToc5BossKindLikeCpp::TheBlackKnight, 7) => {
                    out.push(cast(
                        if heroic {
                            SPELL_BK_DEATH_BITE_H_LIKE_CPP
                        } else {
                            SPELL_BK_DEATH_BITE_N_LIKE_CPP
                        },
                        SelfUnit,
                    ));
                }
                (FrozenToc5BossKindLikeCpp::TheBlackKnight, 8) => {
                    out.push(cast(SPELL_BK_MARKED_FOR_DEATH_LIKE_CPP, RandomPlayer));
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
        self.phase = 1;
        self.counter = 0;
        self.flags = 0;
        self.timers.clear();
        vec![self.boss_state(EncounterStateLikeCpp::Fail)]
    }
}
