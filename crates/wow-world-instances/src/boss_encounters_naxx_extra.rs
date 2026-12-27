// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.61 concrete WotLK 3.4.3 raid boss encounter scripts completing
//! **Naxxramas (15/15)** (`map 533`, `L15` / `#48`):
//! - Anub'Rekhan (`BOSS_ID = 0`, exit door `181195`)
//! - Grand Widow Faerlina (`BOSS_ID = 1`, exit doors `194022`/`181209`, Widow's Embrace silence)
//! - Maexxna (`BOSS_ID = 2`, 30% Frenzy)
//! - Noth the Plaguebringer (`BOSS_ID = 3`, exit doors `181201`/`181202`, room/balcony loop)
//! - Grobbulus (`BOSS_ID = 7`, Slime Spray -> Fallout Slime)
//! - Gluth (`BOSS_ID = 8`, exit doors `181120`/`181121`, Decimate + Zombie Chow waves)
//! - Instructor Razuvious (`BOSS_ID = 10`, exit door `181124`, Hopeless on death)
//! - Gothik the Harvester (`BOSS_ID = 11`, exit doors `181125`/`181119`, balcony -> floor teleports)

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
};
use crate::instance_blueprints::INSTANCE_MAP_NAXXRAMAS_LIKE_CPP;
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 NPC Entries & Naxxramas Boss Indices ───────────────

pub const NPC_ANUBREKHAN_LIKE_CPP: u32 = 15_956;
pub const NPC_CRYPT_GUARD_LIKE_CPP: u32 = 16_573;
pub const BOSS_ID_ANUBREKHAN_LIKE_CPP: u32 = 0;

pub const NPC_FAERLINA_LIKE_CPP: u32 = 15_953;
pub const BOSS_ID_FAERLINA_LIKE_CPP: u32 = 1;

pub const NPC_MAEXXNA_LIKE_CPP: u32 = 15_952;
pub const NPC_MAEXXNA_SPIDERLING_LIKE_CPP: u32 = 17_055;
pub const BOSS_ID_MAEXXNA_LIKE_CPP: u32 = 2;

pub const NPC_NOTH_LIKE_CPP: u32 = 15_954;
pub const NPC_PLAGUED_WARRIOR_LIKE_CPP: u32 = 16_984;
pub const BOSS_ID_NOTH_LIKE_CPP: u32 = 3;

pub const NPC_GROBBULUS_LIKE_CPP: u32 = 15_931;
pub const BOSS_ID_GROBBULUS_LIKE_CPP: u32 = 7;

pub const NPC_GLUTH_LIKE_CPP: u32 = 15_932;
pub const NPC_ZOMBIE_CHOW_10_LIKE_CPP: u32 = 16_360;
pub const NPC_ZOMBIE_CHOW_25_LIKE_CPP: u32 = 30_303;
pub const BOSS_ID_GLUTH_LIKE_CPP: u32 = 8;

pub const NPC_RAZUVIOUS_LIKE_CPP: u32 = 16_061;
pub const BOSS_ID_RAZUVIOUS_LIKE_CPP: u32 = 10;

pub const NPC_GOTHIK_LIKE_CPP: u32 = 16_060;
pub const NPC_GOTHIK_LIVE_TRAINEE_LIKE_CPP: u32 = 16_124;
pub const BOSS_ID_GOTHIK_LIKE_CPP: u32 = 11;

pub const GO_NAXX_ANUB_DOOR_LIKE_CPP: u32 = 181_195;
pub const GO_NAXX_FAERLINA_WEB_LIKE_CPP: u32 = 194_022;
pub const GO_NAXX_NOTH_EXIT_DOOR_LIKE_CPP: u32 = 181_201;
pub const GO_NAXX_GLUTH_EXIT_DOOR_LIKE_CPP: u32 = 181_120;
pub const GO_NAXX_RAZUVIOUS_DOOR_LIKE_CPP: u32 = 181_124;
pub const GO_NAXX_GOTHIK_EXIT_DOOR_LIKE_CPP: u32 = 181_125;

// ── Exact C++ 3.4.3 Spell IDs ────────────────────────────────────────────────

pub const SPELL_ANUB_IMPALE_10_LIKE_CPP: u32 = 28_783;
pub const SPELL_ANUB_IMPALE_25_LIKE_CPP: u32 = 56_090;
pub const SPELL_ANUB_LOCUST_SWARM_10_LIKE_CPP: u32 = 28_785;
pub const SPELL_ANUB_LOCUST_SWARM_25_LIKE_CPP: u32 = 54_021;
pub const SPELL_ANUB_SCARABS_PLAYER_LIKE_CPP: u32 = 29_105;
pub const SPELL_ANUB_SCARABS_MOB_LIKE_CPP: u32 = 28_864;
pub const SPELL_ANUB_BERSERK_LIKE_CPP: u32 = 27_680;

pub const SPELL_FAERLINA_POISON_BOLT_VOLLEY_LIKE_CPP: u32 = 28_796;
pub const SPELL_FAERLINA_RAIN_OF_FIRE_LIKE_CPP: u32 = 28_794;
pub const SPELL_FAERLINA_FRENZY_LIKE_CPP: u32 = 28_798;
pub const SPELL_FAERLINA_WIDOWS_EMBRACE_10_LIKE_CPP: u32 = 28_732;
pub const SPELL_FAERLINA_WIDOWS_EMBRACE_25_LIKE_CPP: u32 = 54_097;

pub const SPELL_MAEXXNA_WEB_WRAP_LIKE_CPP: u32 = 28_622;
pub const SPELL_MAEXXNA_WEB_SPRAY_10_LIKE_CPP: u32 = 29_484;
pub const SPELL_MAEXXNA_WEB_SPRAY_25_LIKE_CPP: u32 = 54_125;
pub const SPELL_MAEXXNA_POISON_SHOCK_LIKE_CPP: u32 = 28_741;
pub const SPELL_MAEXXNA_NECROTIC_POISON_LIKE_CPP: u32 = 28_776;
pub const SPELL_MAEXXNA_FRENZY_10_LIKE_CPP: u32 = 54_123;
pub const SPELL_MAEXXNA_FRENZY_25_LIKE_CPP: u32 = 54_124;

pub const SPELL_NOTH_CURSE_10_LIKE_CPP: u32 = 29_213;
pub const SPELL_NOTH_CURSE_25_LIKE_CPP: u32 = 54_835;
pub const SPELL_NOTH_CRIPPLE_10_LIKE_CPP: u32 = 29_212;
pub const SPELL_NOTH_CRIPPLE_25_LIKE_CPP: u32 = 54_814;
pub const SPELL_NOTH_BLINK_LIKE_CPP: u32 = 29_208;
pub const SPELL_NOTH_TELEPORT_LIKE_CPP: u32 = 29_216;
pub const SPELL_NOTH_TELEPORT_BACK_LIKE_CPP: u32 = 29_231;

pub const SPELL_RAZUVIOUS_UNBALANCING_STRIKE_LIKE_CPP: u32 = 26_613;
pub const SPELL_RAZUVIOUS_DISRUPTING_SHOUT_LIKE_CPP: u32 = 29_107;
pub const SPELL_RAZUVIOUS_JAGGED_KNIFE_LIKE_CPP: u32 = 55_550;
pub const SPELL_RAZUVIOUS_HOPELESS_LIKE_CPP: u32 = 29_125;

pub const SPELL_GOTHIK_SHADOW_BOLT_LIKE_CPP: u32 = 29_317;
pub const SPELL_GOTHIK_HARVEST_SOUL_LIKE_CPP: u32 = 28_679;
pub const SPELL_GOTHIK_TELEPORT_DEAD_LIKE_CPP: u32 = 28_025;
pub const SPELL_GOTHIK_TELEPORT_LIVE_LIKE_CPP: u32 = 28_026;

pub const SPELL_GROBBULUS_POISON_CLOUD_LIKE_CPP: u32 = 28_240;
pub const SPELL_GROBBULUS_MUTATING_INJECTION_LIKE_CPP: u32 = 28_169;
pub const SPELL_GROBBULUS_SLIME_SPRAY_10_LIKE_CPP: u32 = 28_157;
pub const SPELL_GROBBULUS_SLIME_SPRAY_25_LIKE_CPP: u32 = 54_364;
pub const SPELL_GROBBULUS_FALLOUT_SLIME_LIKE_CPP: u32 = 28_218;

pub const SPELL_GLUTH_MORTAL_WOUND_LIKE_CPP: u32 = 54_378;
pub const SPELL_GLUTH_ENRAGE_10_LIKE_CPP: u32 = 28_371;
pub const SPELL_GLUTH_ENRAGE_25_LIKE_CPP: u32 = 54_427;
pub const SPELL_GLUTH_DECIMATE_10_LIKE_CPP: u32 = 28_374;
pub const SPELL_GLUTH_DECIMATE_25_LIKE_CPP: u32 = 54_426;
pub const SPELL_GLUTH_ZOMBIE_SEARCH_LIKE_CPP: u32 = 28_239;

pub const SPELL_NAXX_BERSERK_LIKE_CPP: u32 = 26_662;

/// Selector identifying which Wave P2.61 Naxxramas encounter this instance drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NaxxExtraBossKindLikeCpp {
    AnubRekhan,
    Faerlina,
    Maexxna,
    Noth,
    Grobbulus,
    Gluth,
    Razuvious,
    Gothik,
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

/// Compact state machine for the remaining 8 Naxxramas bosses (completing 15/15).
#[derive(Debug, Clone)]
pub struct WotlkNaxxExtraBossLikeCpp {
    pub kind: NaxxExtraBossKindLikeCpp,
    pub difficulty: RaidDifficultyLikeCpp,
    pub engaged: bool,
    pub phase: u8,
    /// Multi-purpose counter (Noth balcony cycle count, Gothik teleport parity).
    pub counter: u8,
    /// Encounter-specific bitmask (Faerlina `0x01` frenzied / `0x02` embrace used,
    /// Maexxna `0x01` frenzied, Gothik `0x01` gate opened at `<= 30%`).
    pub flags: u8,
    timers: Vec<EncTimer>,
}

impl WotlkNaxxExtraBossLikeCpp {
    #[must_use]
    pub fn for_npc_entry_like_cpp(
        npc_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        let kind = match npc_entry {
            NPC_ANUBREKHAN_LIKE_CPP => NaxxExtraBossKindLikeCpp::AnubRekhan,
            NPC_FAERLINA_LIKE_CPP => NaxxExtraBossKindLikeCpp::Faerlina,
            NPC_MAEXXNA_LIKE_CPP => NaxxExtraBossKindLikeCpp::Maexxna,
            NPC_NOTH_LIKE_CPP => NaxxExtraBossKindLikeCpp::Noth,
            NPC_GROBBULUS_LIKE_CPP => NaxxExtraBossKindLikeCpp::Grobbulus,
            NPC_GLUTH_LIKE_CPP => NaxxExtraBossKindLikeCpp::Gluth,
            NPC_RAZUVIOUS_LIKE_CPP => NaxxExtraBossKindLikeCpp::Razuvious,
            NPC_GOTHIK_LIKE_CPP => NaxxExtraBossKindLikeCpp::Gothik,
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
        INSTANCE_MAP_NAXXRAMAS_LIKE_CPP
    }

    #[must_use]
    pub const fn boss_id_like_cpp(&self) -> u32 {
        match self.kind {
            NaxxExtraBossKindLikeCpp::AnubRekhan => BOSS_ID_ANUBREKHAN_LIKE_CPP,
            NaxxExtraBossKindLikeCpp::Faerlina => BOSS_ID_FAERLINA_LIKE_CPP,
            NaxxExtraBossKindLikeCpp::Maexxna => BOSS_ID_MAEXXNA_LIKE_CPP,
            NaxxExtraBossKindLikeCpp::Noth => BOSS_ID_NOTH_LIKE_CPP,
            NaxxExtraBossKindLikeCpp::Grobbulus => BOSS_ID_GROBBULUS_LIKE_CPP,
            NaxxExtraBossKindLikeCpp::Gluth => BOSS_ID_GLUTH_LIKE_CPP,
            NaxxExtraBossKindLikeCpp::Razuvious => BOSS_ID_RAZUVIOUS_LIKE_CPP,
            NaxxExtraBossKindLikeCpp::Gothik => BOSS_ID_GOTHIK_LIKE_CPP,
        }
    }

    fn boss_state(&self, state: EncounterStateLikeCpp) -> BossEncounterActionLikeCpp {
        BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: INSTANCE_MAP_NAXXRAMAS_LIKE_CPP,
            boss_id: self.boss_id_like_cpp(),
            state,
        }
    }

    /// Engage encounter (`JustEngagedWith`).
    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.engaged = true;
        self.phase = 1;
        self.counter = 0;
        self.flags = 0;
        self.timers = match self.kind {
            NaxxExtraBossKindLikeCpp::AnubRekhan => vec![
                tm(1, 10_000, Some(15_000), 0xFF),
                tm(2, 80_000, Some(90_000), 0xFF),
                tm(3, 600_000, None, 0xFF),
            ],
            NaxxExtraBossKindLikeCpp::Faerlina => vec![
                tm(1, 8_000, Some(10_000), 0xFF),
                tm(2, 12_000, Some(14_000), 0xFF),
                tm(3, 60_000, Some(60_000), 0xFF),
            ],
            NaxxExtraBossKindLikeCpp::Maexxna => vec![
                tm(1, 20_000, Some(40_000), 0xFF),
                tm(2, 40_000, Some(40_000), 0xFF),
                tm(3, 10_000, Some(15_000), 0xFF),
                tm(4, 12_000, Some(20_000), 0xFF),
                tm(5, 30_000, Some(40_000), 0xFF),
            ],
            NaxxExtraBossKindLikeCpp::Noth => vec![
                tm(1, 10_000, Some(50_000), 0x01),
                tm(2, 15_000, Some(30_000), 0x01),
                tm(3, 25_000, Some(25_000), 0x01),
                tm(4, 110_000, Some(110_000), 0x01), // Teleport to balcony
                tm(5, 10_000, Some(30_000), 0x02),   // Balcony wave
                tm(6, 70_000, Some(70_000), 0x02),   // Return to room
            ],
            NaxxExtraBossKindLikeCpp::Razuvious => vec![
                tm(1, 30_000, Some(30_000), 0xFF),
                tm(2, 15_000, Some(15_000), 0xFF),
                tm(3, 10_000, Some(10_000), 0xFF),
            ],
            NaxxExtraBossKindLikeCpp::Gothik => vec![
                tm(1, 20_000, Some(20_000), 0x01), // Live Trainee wave
                tm(2, 270_000, None, 0x01),        // Descend to live side
                tm(3, 2_000, Some(2_000), 0x02),   // Shadow Bolt
                tm(4, 15_000, Some(15_000), 0x02), // Harvest Soul
                tm(5, 20_000, Some(20_000), 0x02), // Side teleport
            ],
            NaxxExtraBossKindLikeCpp::Grobbulus => {
                let berserk = if self.difficulty.is_25_man() {
                    540_000
                } else {
                    720_000
                };
                vec![
                    tm(1, 15_000, Some(15_000), 0xFF),
                    tm(2, 20_000, Some(20_000), 0xFF),
                    tm(3, 15_000, Some(25_000), 0xFF),
                    tm(4, berserk, None, 0xFF),
                ]
            }
            NaxxExtraBossKindLikeCpp::Gluth => vec![
                tm(1, 10_000, Some(10_000), 0xFF),
                tm(2, 16_000, Some(20_000), 0xFF),
                tm(3, 10_000, Some(10_000), 0xFF),
                tm(4, 5_000, Some(5_000), 0xFF),
                tm(5, 105_000, Some(105_000), 0xFF),
                tm(6, 480_000, None, 0xFF),
            ],
        };
        vec![self.boss_state(EncounterStateLikeCpp::InProgress)]
    }

    /// Spawn Corpse Scarabs on Anub'Rekhan when a player (`29105`) or Crypt Guard (`28864`) dies.
    pub fn on_anubrekhan_corpse_scarabs_like_cpp(
        &self,
        is_player: bool,
    ) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != NaxxExtraBossKindLikeCpp::AnubRekhan || !self.engaged {
            return Vec::new();
        }
        let spell = if is_player {
            SPELL_ANUB_SCARABS_PLAYER_LIKE_CPP
        } else {
            SPELL_ANUB_SCARABS_MOB_LIKE_CPP
        };
        vec![trig(spell, BossSpellTargetLikeCpp::SelfUnit)]
    }

    /// Apply Widow's Embrace from a sacrificed Naxxramas Worshipper to Faerlina.
    /// Dispels active Frenzy (rescheduling 60s) or delays next Frenzy by 30s; delays Poison Bolt Volley by 30s.
    pub fn on_faerlina_widows_embrace_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != NaxxExtraBossKindLikeCpp::Faerlina || !self.engaged {
            return Vec::new();
        }
        let was_frenzied = (self.flags & 0x01) != 0;
        self.flags = (self.flags & !0x01) | 0x02;
        for t in &mut self.timers {
            if t.id == 1 {
                t.rem_ms = t.rem_ms.max(30_000);
            } else if t.id == 3 {
                t.rem_ms = if was_frenzied {
                    60_000
                } else {
                    t.rem_ms.max(30_000)
                };
            }
        }
        let spell = if self.difficulty.is_25_man() {
            SPELL_FAERLINA_WIDOWS_EMBRACE_25_LIKE_CPP
        } else {
            SPELL_FAERLINA_WIDOWS_EMBRACE_10_LIKE_CPP
        };
        vec![trig(spell, BossSpellTargetLikeCpp::SelfUnit)]
    }

    /// Returns whether Faerlina is still eligible for *Momma Said Knock You Out* (no Widow's Embrace used).
    #[must_use]
    pub const fn is_faerlina_no_embrace_like_cpp(&self) -> bool {
        matches!(self.kind, NaxxExtraBossKindLikeCpp::Faerlina) && (self.flags & 0x02) == 0
    }

    /// Spawn a Fallout Slime when Grobbulus's Slime Spray strikes a player.
    pub fn on_grobbulus_slime_spray_hit_like_cpp(&self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != NaxxExtraBossKindLikeCpp::Grobbulus || !self.engaged {
            return Vec::new();
        }
        vec![trig(
            SPELL_GROBBULUS_FALLOUT_SLIME_LIKE_CPP,
            BossSpellTargetLikeCpp::SelfUnit,
        )]
    }

    /// Returns whether Gothik's central gate has opened (`<= 30%` HP in Phase 2).
    #[must_use]
    pub const fn is_gothik_gate_open_like_cpp(&self) -> bool {
        matches!(self.kind, NaxxExtraBossKindLikeCpp::Gothik) && (self.flags & 0x01) != 0
    }

    /// Advance encounter timers by `diff_ms` at `hp_pct` (`0..=100`).
    pub fn tick_like_cpp(&mut self, diff_ms: u32, hp_pct: u8) -> Vec<BossEncounterActionLikeCpp> {
        use BossSpellTargetLikeCpp::{CurrentVictim, RandomPlayer, SelfUnit};
        if !self.engaged {
            return Vec::new();
        }
        let mut out = Vec::new();

        if self.kind == NaxxExtraBossKindLikeCpp::Maexxna
            && (self.flags & 0x01) == 0
            && hp_pct <= 30
        {
            self.flags |= 0x01;
            let frenzy = if self.difficulty.is_25_man() {
                SPELL_MAEXXNA_FRENZY_25_LIKE_CPP
            } else {
                SPELL_MAEXXNA_FRENZY_10_LIKE_CPP
            };
            out.push(trig(frenzy, SelfUnit));
        }

        if self.kind == NaxxExtraBossKindLikeCpp::Gothik
            && self.phase == 2
            && (self.flags & 0x01) == 0
            && hp_pct <= 30
        {
            self.flags |= 0x01;
        }

        let active_mask = 1u8 << (self.phase.saturating_sub(1).min(7));
        let is25 = self.difficulty.is_25_man();
        for id in tick_timers(&mut self.timers, diff_ms, active_mask) {
            match (self.kind, id) {
                (NaxxExtraBossKindLikeCpp::AnubRekhan, 1) => {
                    let s = if is25 {
                        SPELL_ANUB_IMPALE_25_LIKE_CPP
                    } else {
                        SPELL_ANUB_IMPALE_10_LIKE_CPP
                    };
                    out.push(cast(s, RandomPlayer));
                }
                (NaxxExtraBossKindLikeCpp::AnubRekhan, 2) => {
                    let s = if is25 {
                        SPELL_ANUB_LOCUST_SWARM_25_LIKE_CPP
                    } else {
                        SPELL_ANUB_LOCUST_SWARM_10_LIKE_CPP
                    };
                    out.push(cast(s, SelfUnit));
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_CRYPT_GUARD_LIKE_CPP,
                        count: 1,
                    });
                }
                (NaxxExtraBossKindLikeCpp::AnubRekhan, 3) => {
                    out.push(trig(SPELL_ANUB_BERSERK_LIKE_CPP, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Faerlina, 1) => {
                    out.push(cast(SPELL_FAERLINA_POISON_BOLT_VOLLEY_LIKE_CPP, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Faerlina, 2) => {
                    out.push(cast(SPELL_FAERLINA_RAIN_OF_FIRE_LIKE_CPP, RandomPlayer));
                }
                (NaxxExtraBossKindLikeCpp::Faerlina, 3) => {
                    self.flags |= 0x01;
                    out.push(trig(SPELL_FAERLINA_FRENZY_LIKE_CPP, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Maexxna, 1) => {
                    out.push(cast(SPELL_MAEXXNA_WEB_WRAP_LIKE_CPP, RandomPlayer));
                }
                (NaxxExtraBossKindLikeCpp::Maexxna, 2) => {
                    let s = if is25 {
                        SPELL_MAEXXNA_WEB_SPRAY_25_LIKE_CPP
                    } else {
                        SPELL_MAEXXNA_WEB_SPRAY_10_LIKE_CPP
                    };
                    out.push(cast(s, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Maexxna, 3) => {
                    out.push(cast(SPELL_MAEXXNA_POISON_SHOCK_LIKE_CPP, CurrentVictim));
                }
                (NaxxExtraBossKindLikeCpp::Maexxna, 4) => {
                    out.push(cast(SPELL_MAEXXNA_NECROTIC_POISON_LIKE_CPP, CurrentVictim));
                }
                (NaxxExtraBossKindLikeCpp::Maexxna, 5) => {
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_MAEXXNA_SPIDERLING_LIKE_CPP,
                        count: 8,
                    });
                }
                (NaxxExtraBossKindLikeCpp::Noth, 1) => {
                    let s = if is25 {
                        SPELL_NOTH_CURSE_25_LIKE_CPP
                    } else {
                        SPELL_NOTH_CURSE_10_LIKE_CPP
                    };
                    out.push(cast(s, RandomPlayer));
                }
                (NaxxExtraBossKindLikeCpp::Noth, 2) => {
                    let s = if is25 {
                        SPELL_NOTH_CRIPPLE_25_LIKE_CPP
                    } else {
                        SPELL_NOTH_CRIPPLE_10_LIKE_CPP
                    };
                    out.push(cast(s, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Noth, 3) => {
                    out.push(trig(SPELL_NOTH_BLINK_LIKE_CPP, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Noth, 4) => {
                    self.phase = 2;
                    self.counter = self.counter.saturating_add(1);
                    out.push(trig(SPELL_NOTH_TELEPORT_LIKE_CPP, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Noth, 5) => {
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_PLAGUED_WARRIOR_LIKE_CPP,
                        count: if is25 { 3 } else { 2 },
                    });
                }
                (NaxxExtraBossKindLikeCpp::Noth, 6) => {
                    self.phase = 1;
                    out.push(trig(SPELL_NOTH_TELEPORT_BACK_LIKE_CPP, SelfUnit));
                    if self.counter >= 3 {
                        out.push(trig(SPELL_NAXX_BERSERK_LIKE_CPP, SelfUnit));
                    }
                }
                (NaxxExtraBossKindLikeCpp::Razuvious, 1) => {
                    out.push(cast(
                        SPELL_RAZUVIOUS_UNBALANCING_STRIKE_LIKE_CPP,
                        CurrentVictim,
                    ));
                }
                (NaxxExtraBossKindLikeCpp::Razuvious, 2) => {
                    out.push(cast(SPELL_RAZUVIOUS_DISRUPTING_SHOUT_LIKE_CPP, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Razuvious, 3) => {
                    out.push(cast(SPELL_RAZUVIOUS_JAGGED_KNIFE_LIKE_CPP, RandomPlayer));
                }
                (NaxxExtraBossKindLikeCpp::Gothik, 1) => {
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_GOTHIK_LIVE_TRAINEE_LIKE_CPP,
                        count: if is25 { 3 } else { 2 },
                    });
                }
                (NaxxExtraBossKindLikeCpp::Gothik, 2) => {
                    self.phase = 2;
                    self.counter = 0; // on live side
                    out.push(trig(SPELL_GOTHIK_TELEPORT_LIVE_LIKE_CPP, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Gothik, 3) => {
                    out.push(cast(SPELL_GOTHIK_SHADOW_BOLT_LIKE_CPP, CurrentVictim));
                }
                (NaxxExtraBossKindLikeCpp::Gothik, 4) => {
                    out.push(cast(SPELL_GOTHIK_HARVEST_SOUL_LIKE_CPP, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Gothik, 5) if (self.flags & 0x01) == 0 => {
                    self.counter ^= 1;
                    let tp = if self.counter == 1 {
                        SPELL_GOTHIK_TELEPORT_DEAD_LIKE_CPP
                    } else {
                        SPELL_GOTHIK_TELEPORT_LIVE_LIKE_CPP
                    };
                    out.push(trig(tp, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Grobbulus, 1) => {
                    out.push(trig(SPELL_GROBBULUS_POISON_CLOUD_LIKE_CPP, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Grobbulus, 2) => {
                    out.push(cast(
                        SPELL_GROBBULUS_MUTATING_INJECTION_LIKE_CPP,
                        RandomPlayer,
                    ));
                }
                (NaxxExtraBossKindLikeCpp::Grobbulus, 3) => {
                    let s = if is25 {
                        SPELL_GROBBULUS_SLIME_SPRAY_25_LIKE_CPP
                    } else {
                        SPELL_GROBBULUS_SLIME_SPRAY_10_LIKE_CPP
                    };
                    out.push(cast(s, CurrentVictim));
                }
                (NaxxExtraBossKindLikeCpp::Grobbulus, 4) | (NaxxExtraBossKindLikeCpp::Gluth, 6) => {
                    out.push(trig(SPELL_NAXX_BERSERK_LIKE_CPP, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Gluth, 1) => {
                    out.push(cast(SPELL_GLUTH_MORTAL_WOUND_LIKE_CPP, CurrentVictim));
                }
                (NaxxExtraBossKindLikeCpp::Gluth, 2) => {
                    let s = if is25 {
                        SPELL_GLUTH_ENRAGE_25_LIKE_CPP
                    } else {
                        SPELL_GLUTH_ENRAGE_10_LIKE_CPP
                    };
                    out.push(trig(s, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Gluth, 3) => {
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: if is25 {
                            NPC_ZOMBIE_CHOW_25_LIKE_CPP
                        } else {
                            NPC_ZOMBIE_CHOW_10_LIKE_CPP
                        },
                        count: if is25 { 2 } else { 1 },
                    });
                }
                (NaxxExtraBossKindLikeCpp::Gluth, 4) => {
                    out.push(trig(SPELL_GLUTH_ZOMBIE_SEARCH_LIKE_CPP, SelfUnit));
                }
                (NaxxExtraBossKindLikeCpp::Gluth, 5) => {
                    let s = if is25 {
                        SPELL_GLUTH_DECIMATE_25_LIKE_CPP
                    } else {
                        SPELL_GLUTH_DECIMATE_10_LIKE_CPP
                    };
                    out.push(cast(s, SelfUnit));
                }
                _ => {}
            }
        }
        out
    }

    pub fn on_death_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.engaged = false;
        self.timers.clear();
        let mut out = Vec::with_capacity(2);
        if self.kind == NaxxExtraBossKindLikeCpp::Razuvious {
            out.push(trig(
                SPELL_RAZUVIOUS_HOPELESS_LIKE_CPP,
                BossSpellTargetLikeCpp::SelfUnit,
            ));
        }
        out.push(self.boss_state(EncounterStateLikeCpp::Done));
        out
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

fn tick_timers(timers: &mut Vec<EncTimer>, diff_ms: u32, active_mask: u8) -> Vec<u16> {
    let mut fired = Vec::new();
    let mut i = 0;
    while i < timers.len() {
        if (timers[i].mask & active_mask) == 0 {
            i += 1;
            continue;
        }
        if diff_ms >= timers[i].rem_ms {
            fired.push(timers[i].id);
            if let Some(rep) = timers[i].rep_ms {
                timers[i].rem_ms = rep;
                i += 1;
            } else {
                timers.remove(i);
            }
        } else {
            timers[i].rem_ms -= diff_ms;
            i += 1;
        }
    }
    fired
}
