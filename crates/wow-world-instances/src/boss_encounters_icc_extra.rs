// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.55 concrete WotLK 3.4.3 raid boss encounter scripts completing
//! **Icecrown Citadel (12/12)**, **Onyxia's Lair (1/1)**, and **The Eye of Eternity (1/1)**
//! (`L15` / `#48`):
//! - ICC (`631`): Icecrown Gunship Battle, Festergut, Rotface, Blood Prince Council,
//!   Blood-Queen Lana'thel, Valithria Dreamwalker (heal-to-100% encounter)
//! - Onyxia's Lair (`249`): Onyxia
//! - The Eye of Eternity (`616`): Malygos

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
};
use crate::instance_blueprints::INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP;
use crate::instance_blueprints_more::{
    INSTANCE_MAP_EYE_OF_ETERNITY_LIKE_CPP, INSTANCE_MAP_ONYXIAS_LAIR_LIKE_CPP,
};
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 NPC Entries & Instance Boss Indices ────────────────

pub const NPC_IGB_SAURFANG_LIKE_CPP: u32 = 36_939;
pub const NPC_IGB_MURADIN_LIKE_CPP: u32 = 36_948;
pub const BOSS_ID_GUNSHIP_LIKE_CPP: u32 = 2;

pub const NPC_FESTERGUT_LIKE_CPP: u32 = 36_626;
pub const BOSS_ID_FESTERGUT_LIKE_CPP: u32 = 4;

pub const NPC_ROTFACE_LIKE_CPP: u32 = 36_627;
pub const BOSS_ID_ROTFACE_LIKE_CPP: u32 = 5;

pub const NPC_PRINCE_VALANAR_LIKE_CPP: u32 = 37_970;
pub const NPC_PRINCE_KELESETH_LIKE_CPP: u32 = 37_972;
pub const NPC_PRINCE_TALDARAM_LIKE_CPP: u32 = 37_973;
pub const BOSS_ID_BLOOD_PRINCE_COUNCIL_LIKE_CPP: u32 = 7;

pub const NPC_BLOOD_QUEEN_LANATHEL_LIKE_CPP: u32 = 37_955;
pub const BOSS_ID_BLOOD_QUEEN_LANATHEL_LIKE_CPP: u32 = 8;

pub const NPC_VALITHRIA_DREAMWALKER_LIKE_CPP: u32 = 36_789;
pub const BOSS_ID_VALITHRIA_DREAMWALKER_LIKE_CPP: u32 = 9;

pub const NPC_ONYXIA_LIKE_CPP: u32 = 10_184;
pub const NPC_ONYXIA_WHELP_LIKE_CPP: u32 = 11_262;
pub const NPC_ONYXIA_LAIRGUARD_LIKE_CPP: u32 = 36_561;
pub const BOSS_ID_ONYXIA_LIKE_CPP: u32 = 0;

pub const NPC_MALYGOS_LIKE_CPP: u32 = 28_859;
pub const BOSS_ID_MALYGOS_LIKE_CPP: u32 = 0;

// ── Exact C++ 3.4.3 Spell IDs ────────────────────────────────────────────────

pub const SPELL_IGB_BELOW_ZERO_LIKE_CPP: u32 = 69_705;
pub const SPELL_IGB_BATTLE_FURY_LIKE_CPP: u32 = 69_637;
pub const SPELL_IGB_CLEAVE_LIKE_CPP: u32 = 15_284;

pub const SPELL_FESTERGUT_INHALE_BLIGHT_LIKE_CPP: u32 = 69_165;
pub const SPELL_FESTERGUT_PUNGENT_BLIGHT_LIKE_CPP: u32 = 69_195;
pub const SPELL_FESTERGUT_GASTRIC_BLOAT_LIKE_CPP: u32 = 72_219;
pub const SPELL_FESTERGUT_GAS_SPORE_LIKE_CPP: u32 = 69_278;
pub const SPELL_FESTERGUT_VILE_GAS_LIKE_CPP: u32 = 69_240;

pub const SPELL_ROTFACE_SLIME_SPRAY_LIKE_CPP: u32 = 69_508;
pub const SPELL_ROTFACE_MUTATED_INFECTION_LIKE_CPP: u32 = 69_674;
pub const SPELL_ROTFACE_UNSTABLE_OOZE_EXPLOSION_LIKE_CPP: u32 = 69_839;

pub const SPELL_BPC_INVOCATION_VALANAR_LIKE_CPP: u32 = 70_952;
pub const SPELL_BPC_INVOCATION_KELESETH_LIKE_CPP: u32 = 70_981;
pub const SPELL_BPC_INVOCATION_TALDARAM_LIKE_CPP: u32 = 70_982;
pub const SPELL_BPC_SHOCK_VORTEX_LIKE_CPP: u32 = 72_037;
pub const SPELL_BPC_KINETIC_BOMB_LIKE_CPP: u32 = 72_080;
pub const SPELL_BPC_CONJURE_FLAME_LIKE_CPP: u32 = 71_718;
pub const SPELL_BPC_SHADOW_LANCE_LIKE_CPP: u32 = 71_405;
pub const SPELL_BPC_SHADOW_PRISON_LIKE_CPP: u32 = 72_998;

pub const SPELL_BQL_SHROUD_OF_SORROW_LIKE_CPP: u32 = 70_986;
pub const SPELL_BQL_VAMPIRIC_BITE_LIKE_CPP: u32 = 71_726;
pub const SPELL_BQL_PACT_OF_THE_DARKFALLEN_LIKE_CPP: u32 = 71_340;
pub const SPELL_BQL_SWARMING_SHADOWS_LIKE_CPP: u32 = 71_264;
pub const SPELL_BQL_INCITE_TERROR_LIKE_CPP: u32 = 73_070;
pub const SPELL_BQL_BLOODBOLT_WHIRL_LIKE_CPP: u32 = 71_772;

pub const SPELL_VALITHRIA_DREAM_PORTAL_LIKE_CPP: u32 = 71_305;
pub const SPELL_VALITHRIA_NIGHTMARE_PORTAL_LIKE_CPP: u32 = 71_987;
pub const SPELL_VALITHRIA_SUMMON_SUPPRESSER_LIKE_CPP: u32 = 70_936;
pub const SPELL_VALITHRIA_BLAZING_SKELETON_LIKE_CPP: u32 = 70_913;
pub const SPELL_VALITHRIA_DREAMWALKERS_RAGE_LIKE_CPP: u32 = 71_189;
pub const SPELL_VALITHRIA_SPAWN_CHEST_LIKE_CPP: u32 = 71_207;

pub const SPELL_ONYXIA_FLAME_BREATH_LIKE_CPP: u32 = 18_435;
pub const SPELL_ONYXIA_WING_BUFFET_LIKE_CPP: u32 = 18_500;
pub const SPELL_ONYXIA_CLEAVE_LIKE_CPP: u32 = 68_868;
pub const SPELL_ONYXIA_TAIL_SWEEP_LIKE_CPP: u32 = 68_867;
pub const SPELL_ONYXIA_DEEP_BREATH_LIKE_CPP: u32 = 23_461;
pub const SPELL_ONYXIA_FIREBALL_LIKE_CPP: u32 = 18_392;
pub const SPELL_ONYXIA_BELLOWING_ROAR_LIKE_CPP: u32 = 18_431;

pub const SPELL_MALYGOS_ARCANE_BREATH_LIKE_CPP: u32 = 56_272;
pub const SPELL_MALYGOS_ARCANE_STORM_P1_LIKE_CPP: u32 = 61_693;
pub const SPELL_MALYGOS_VORTEX_LIKE_CPP: u32 = 56_105;
pub const SPELL_MALYGOS_ARCANE_OVERLOAD_LIKE_CPP: u32 = 56_432;
pub const SPELL_MALYGOS_SURGE_P2_LIKE_CPP: u32 = 56_505;
pub const SPELL_MALYGOS_STATIC_FIELD_LIKE_CPP: u32 = 57_430;
pub const SPELL_MALYGOS_ARCANE_PULSE_LIKE_CPP: u32 = 57_432;
pub const SPELL_MALYGOS_SURGE_P3_10_LIKE_CPP: u32 = 57_407;
pub const SPELL_MALYGOS_SURGE_P3_25_LIKE_CPP: u32 = 60_936;
pub const SPELL_MALYGOS_BERSERK_LIKE_CPP: u32 = 60_670;
pub const SPELL_ICC_RAID_BERSERK_LIKE_CPP: u32 = 26_662;

/// Selector identifying which Wave P2.55 raid encounter this instance drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IccExtraBossKindLikeCpp {
    GunshipBattle,
    Festergut,
    Rotface,
    BloodPrinceCouncil,
    BloodQueenLanathel,
    ValithriaDreamwalker,
    Onyxia,
    Malygos,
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

/// Compact state machine for the remaining 6 ICC bosses, Onyxia, and Malygos.
#[derive(Debug, Clone)]
pub struct WotlkIccExtraBossLikeCpp {
    pub kind: IccExtraBossKindLikeCpp,
    pub difficulty: RaidDifficultyLikeCpp,
    pub engaged: bool,
    pub phase: u8,
    /// Multi-purpose encounter counter (Inhale stacks, Ooze stacks, Prince rotation index,
    /// enemy gunship hull %, or remaining Malygos P2 adds).
    pub counter: u8,
    timers: Vec<EncTimer>,
}

impl WotlkIccExtraBossLikeCpp {
    #[must_use]
    pub fn for_npc_entry_like_cpp(
        npc_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        let kind = match npc_entry {
            NPC_IGB_SAURFANG_LIKE_CPP | NPC_IGB_MURADIN_LIKE_CPP => {
                IccExtraBossKindLikeCpp::GunshipBattle
            }
            NPC_FESTERGUT_LIKE_CPP => IccExtraBossKindLikeCpp::Festergut,
            NPC_ROTFACE_LIKE_CPP => IccExtraBossKindLikeCpp::Rotface,
            NPC_PRINCE_VALANAR_LIKE_CPP
            | NPC_PRINCE_KELESETH_LIKE_CPP
            | NPC_PRINCE_TALDARAM_LIKE_CPP => IccExtraBossKindLikeCpp::BloodPrinceCouncil,
            NPC_BLOOD_QUEEN_LANATHEL_LIKE_CPP => IccExtraBossKindLikeCpp::BloodQueenLanathel,
            NPC_VALITHRIA_DREAMWALKER_LIKE_CPP => IccExtraBossKindLikeCpp::ValithriaDreamwalker,
            NPC_ONYXIA_LIKE_CPP => IccExtraBossKindLikeCpp::Onyxia,
            NPC_MALYGOS_LIKE_CPP => IccExtraBossKindLikeCpp::Malygos,
            _ => return None,
        };
        Some(Self {
            kind,
            difficulty,
            engaged: false,
            phase: 1,
            counter: 0,
            timers: Vec::new(),
        })
    }

    #[must_use]
    pub const fn map_id_like_cpp(&self) -> u16 {
        match self.kind {
            IccExtraBossKindLikeCpp::Onyxia => INSTANCE_MAP_ONYXIAS_LAIR_LIKE_CPP,
            IccExtraBossKindLikeCpp::Malygos => INSTANCE_MAP_EYE_OF_ETERNITY_LIKE_CPP,
            _ => INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
        }
    }

    #[must_use]
    pub const fn boss_id_like_cpp(&self) -> u32 {
        match self.kind {
            IccExtraBossKindLikeCpp::GunshipBattle => BOSS_ID_GUNSHIP_LIKE_CPP,
            IccExtraBossKindLikeCpp::Festergut => BOSS_ID_FESTERGUT_LIKE_CPP,
            IccExtraBossKindLikeCpp::Rotface => BOSS_ID_ROTFACE_LIKE_CPP,
            IccExtraBossKindLikeCpp::BloodPrinceCouncil => BOSS_ID_BLOOD_PRINCE_COUNCIL_LIKE_CPP,
            IccExtraBossKindLikeCpp::BloodQueenLanathel => BOSS_ID_BLOOD_QUEEN_LANATHEL_LIKE_CPP,
            IccExtraBossKindLikeCpp::ValithriaDreamwalker => BOSS_ID_VALITHRIA_DREAMWALKER_LIKE_CPP,
            IccExtraBossKindLikeCpp::Onyxia => BOSS_ID_ONYXIA_LIKE_CPP,
            IccExtraBossKindLikeCpp::Malygos => BOSS_ID_MALYGOS_LIKE_CPP,
        }
    }

    fn boss_state(&self, state: EncounterStateLikeCpp) -> BossEncounterActionLikeCpp {
        BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id_like_cpp(),
            boss_id: self.boss_id_like_cpp(),
            state,
        }
    }

    /// Engage encounter (`JustEngagedWith`).
    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        use BossSpellTargetLikeCpp::SelfUnit;
        self.engaged = true;
        self.phase = 1;
        self.counter = 0;
        let mut out = vec![self.boss_state(EncounterStateLikeCpp::InProgress)];
        self.timers = match self.kind {
            IccExtraBossKindLikeCpp::GunshipBattle => {
                self.counter = 100; // enemy gunship hull %
                vec![
                    tm(1, 45_000, Some(60_000), 0xFF), // Below Zero
                    tm(2, 10_000, Some(10_000), 0xFF), // Cleave
                    tm(3, 15_000, Some(15_000), 0xFF), // Battle Fury
                ]
            }
            IccExtraBossKindLikeCpp::Festergut => vec![
                tm(1, 33_500, Some(33_500), 0xFF), // Inhale Blight (3x -> Pungent)
                tm(2, 10_000, Some(15_000), 0xFF), // Gastric Bloat
                tm(3, 20_000, Some(40_000), 0xFF), // Gas Spore
                tm(4, 28_000, Some(28_000), 0xFF), // Vile Gas
                tm(5, 300_000, None, 0xFF),        // 5m Berserk
            ],
            IccExtraBossKindLikeCpp::Rotface => vec![
                tm(1, 20_000, Some(20_000), 0xFF), // Slime Spray
                tm(2, 14_000, Some(14_000), 0xFF), // Mutated Infection
            ],
            IccExtraBossKindLikeCpp::BloodPrinceCouncil => {
                out.push(trig(SPELL_BPC_INVOCATION_VALANAR_LIKE_CPP, SelfUnit));
                if self.difficulty.is_heroic() {
                    out.push(trig(SPELL_BPC_SHADOW_PRISON_LIKE_CPP, SelfUnit));
                }
                vec![
                    tm(1, 45_000, Some(45_000), 0xFF), // Invocation of Blood switch
                    tm(2, 15_000, Some(18_000), 0xFF), // Active prince ability
                    tm(3, 20_000, Some(24_000), 0xFF), // Kinetic Bomb
                    tm(4, 600_000, None, 0xFF),        // 10m Berserk
                ]
            }
            IccExtraBossKindLikeCpp::BloodQueenLanathel => {
                out.push(trig(SPELL_BQL_SHROUD_OF_SORROW_LIKE_CPP, SelfUnit));
                vec![
                    tm(1, 15_000, None, 0x01),         // Vampiric Bite
                    tm(2, 16_000, Some(30_000), 0x01), // Pact of the Darkfallen
                    tm(3, 30_000, Some(30_000), 0x01), // Swarming Shadows
                    tm(4, 127_000, None, 0x01),        // Air Phase
                    tm(5, 320_000, None, 0xFF),        // Berserk
                ]
            }
            IccExtraBossKindLikeCpp::ValithriaDreamwalker => vec![
                tm(1, 45_000, Some(45_000), 0xFF), // Dream/Nightmare Portals
                tm(2, 20_000, Some(25_000), 0xFF), // Suppressers
                tm(3, 30_000, Some(35_000), 0xFF), // Blazing Skeleton
            ],
            IccExtraBossKindLikeCpp::Onyxia => vec![
                tm(1, 12_000, Some(15_000), 0x05), // Flame Breath (P1 & P3)
                tm(2, 15_000, Some(20_000), 0x05), // Wing Buffet
                tm(3, 8_000, Some(10_000), 0x05),  // Cleave
                tm(4, 10_000, Some(12_000), 0x05), // Tail Sweep
                tm(5, 25_000, Some(30_000), 0x04), // Bellowing Roar (P3)
            ],
            IccExtraBossKindLikeCpp::Malygos => vec![
                tm(1, 12_000, Some(16_000), 0x01), // Arcane Breath
                tm(2, 8_000, Some(12_000), 0x01),  // Arcane Storm
                tm(3, 60_000, Some(60_000), 0x01), // Vortex
                tm(4, 600_000, None, 0xFF),        // 10m Berserk
            ],
        };
        out
    }

    /// Damage enemy gunship hull (`GunshipBattle`); hitting `0%` finishes encounter.
    pub fn damage_enemy_gunship_like_cpp(&mut self, pct: u8) -> Vec<BossEncounterActionLikeCpp> {
        if self.engaged && self.kind == IccExtraBossKindLikeCpp::GunshipBattle {
            self.counter = self.counter.saturating_sub(pct);
            if self.counter == 0 {
                return self.on_death_like_cpp();
            }
        }
        Vec::new()
    }

    /// Record a Big Ooze merge on `Rotface`; reaching `5` stacks triggers `UnstableOozeExplosion`.
    pub fn on_rotface_ooze_merge_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.engaged && self.kind == IccExtraBossKindLikeCpp::Rotface {
            self.counter = self.counter.saturating_add(1);
            if self.counter >= 5 {
                self.counter = 0;
                return vec![cast(
                    SPELL_ROTFACE_UNSTABLE_OOZE_EXPLOSION_LIKE_CPP,
                    BossSpellTargetLikeCpp::SelfUnit,
                )];
            }
        }
        Vec::new()
    }

    /// Notify `Malygos` that all Phase 2 Nexus Lords & Scions of Eternity are dead -> Phase 3!
    pub fn on_malygos_p2_adds_cleared_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.engaged && self.kind == IccExtraBossKindLikeCpp::Malygos && self.phase == 2 {
            self.phase = 3;
            self.timers.retain(|t| t.id == 4);
            self.timers.extend([
                tm(6, 15_000, Some(20_000), 0x04), // Static Field
                tm(7, 10_000, Some(10_000), 0x04), // Arcane Pulse
                tm(8, 25_000, Some(30_000), 0x04), // Surge of Power P3
            ]);
            return vec![BossEncounterActionLikeCpp::EnterPhase { phase: 3 }];
        }
        Vec::new()
    }

    /// Tick active combat timers & HP-gated phase transitions (`UpdateAI`).
    pub fn tick_like_cpp(&mut self, diff_ms: u32, hp_pct: u8) -> Vec<BossEncounterActionLikeCpp> {
        use BossSpellTargetLikeCpp::{CurrentVictim, RandomPlayer, SelfUnit};
        if !self.engaged {
            return Vec::new();
        }
        let mut out = Vec::new();

        // HP-threshold phase transitions.
        match self.kind {
            IccExtraBossKindLikeCpp::ValithriaDreamwalker if hp_pct >= 100 => {
                out.push(trig(SPELL_VALITHRIA_DREAMWALKERS_RAGE_LIKE_CPP, SelfUnit));
                out.push(trig(SPELL_VALITHRIA_SPAWN_CHEST_LIKE_CPP, SelfUnit));
                out.extend(self.on_death_like_cpp());
                return out;
            }
            IccExtraBossKindLikeCpp::Onyxia => {
                if self.phase == 1 && hp_pct <= 65 {
                    self.phase = 2;
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_ONYXIA_WHELP_LIKE_CPP,
                        count: 10,
                    });
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_ONYXIA_LAIRGUARD_LIKE_CPP,
                        count: 1,
                    });
                    self.timers.extend([
                        tm(6, 5_000, Some(6_000), 0x02),   // Fireball
                        tm(7, 25_000, Some(35_000), 0x02), // Deep Breath
                    ]);
                } else if self.phase == 2 && hp_pct <= 40 {
                    self.phase = 3;
                    self.timers.retain(|t| t.mask != 0x02);
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 3 });
                }
            }
            IccExtraBossKindLikeCpp::Malygos if self.phase == 1 && hp_pct <= 50 => {
                self.phase = 2;
                out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                self.timers.extend([
                    tm(5, 18_000, Some(22_000), 0x02), // Arcane Overload + Surge P2
                ]);
            }
            _ => {}
        }

        let mask = 1u8 << (self.phase.saturating_sub(1));
        let fired = tick_timers(&mut self.timers, diff_ms, mask);
        for ev in fired {
            match (self.kind, ev) {
                (IccExtraBossKindLikeCpp::GunshipBattle, 1) => {
                    out.push(cast(SPELL_IGB_BELOW_ZERO_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::GunshipBattle, 2) => {
                    out.push(cast(SPELL_IGB_CLEAVE_LIKE_CPP, CurrentVictim));
                }
                (IccExtraBossKindLikeCpp::GunshipBattle, 3) => {
                    out.push(trig(SPELL_IGB_BATTLE_FURY_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::Festergut, 1) => {
                    if self.counter < 3 {
                        self.counter += 1;
                        out.push(cast(SPELL_FESTERGUT_INHALE_BLIGHT_LIKE_CPP, SelfUnit));
                    } else {
                        self.counter = 0;
                        out.push(cast(SPELL_FESTERGUT_PUNGENT_BLIGHT_LIKE_CPP, SelfUnit));
                    }
                }
                (IccExtraBossKindLikeCpp::Festergut, 2) => {
                    out.push(cast(SPELL_FESTERGUT_GASTRIC_BLOAT_LIKE_CPP, CurrentVictim));
                }
                (IccExtraBossKindLikeCpp::Festergut, 3) => {
                    out.push(cast(SPELL_FESTERGUT_GAS_SPORE_LIKE_CPP, RandomPlayer));
                }
                (IccExtraBossKindLikeCpp::Festergut, 4) => {
                    out.push(cast(SPELL_FESTERGUT_VILE_GAS_LIKE_CPP, RandomPlayer));
                }
                (IccExtraBossKindLikeCpp::Festergut, 5)
                | (IccExtraBossKindLikeCpp::BloodPrinceCouncil, 4)
                | (IccExtraBossKindLikeCpp::BloodQueenLanathel, 5) => {
                    out.push(trig(SPELL_ICC_RAID_BERSERK_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::Rotface, 1) => {
                    out.push(cast(SPELL_ROTFACE_SLIME_SPRAY_LIKE_CPP, RandomPlayer));
                }
                (IccExtraBossKindLikeCpp::Rotface, 2) => {
                    out.push(cast(SPELL_ROTFACE_MUTATED_INFECTION_LIKE_CPP, RandomPlayer));
                }
                (IccExtraBossKindLikeCpp::BloodPrinceCouncil, 1) => {
                    self.counter = (self.counter + 1) % 3;
                    let spell = match self.counter {
                        0 => SPELL_BPC_INVOCATION_VALANAR_LIKE_CPP,
                        1 => SPELL_BPC_INVOCATION_KELESETH_LIKE_CPP,
                        _ => SPELL_BPC_INVOCATION_TALDARAM_LIKE_CPP,
                    };
                    out.push(trig(spell, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::BloodPrinceCouncil, 2) => {
                    let (spell, target) = match self.counter {
                        0 => (SPELL_BPC_SHOCK_VORTEX_LIKE_CPP, RandomPlayer),
                        1 => (SPELL_BPC_SHADOW_LANCE_LIKE_CPP, CurrentVictim),
                        _ => (SPELL_BPC_CONJURE_FLAME_LIKE_CPP, RandomPlayer),
                    };
                    out.push(cast(spell, target));
                }
                (IccExtraBossKindLikeCpp::BloodPrinceCouncil, 3) => {
                    out.push(cast(SPELL_BPC_KINETIC_BOMB_LIKE_CPP, RandomPlayer));
                }
                (IccExtraBossKindLikeCpp::BloodQueenLanathel, 1) => {
                    out.push(cast(SPELL_BQL_VAMPIRIC_BITE_LIKE_CPP, RandomPlayer));
                }
                (IccExtraBossKindLikeCpp::BloodQueenLanathel, 2) => {
                    out.push(cast(
                        SPELL_BQL_PACT_OF_THE_DARKFALLEN_LIKE_CPP,
                        RandomPlayer,
                    ));
                }
                (IccExtraBossKindLikeCpp::BloodQueenLanathel, 3) => {
                    out.push(cast(SPELL_BQL_SWARMING_SHADOWS_LIKE_CPP, RandomPlayer));
                }
                (IccExtraBossKindLikeCpp::BloodQueenLanathel, 4) => {
                    self.phase = 2;
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    out.push(cast(SPELL_BQL_INCITE_TERROR_LIKE_CPP, SelfUnit));
                    out.push(cast(SPELL_BQL_BLOODBOLT_WHIRL_LIKE_CPP, SelfUnit));
                    self.timers.push(tm(6, 10_000, None, 0x02));
                }
                (IccExtraBossKindLikeCpp::BloodQueenLanathel, 6) => {
                    self.phase = 1;
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                    self.timers.push(tm(4, 100_000, None, 0x01));
                }
                (IccExtraBossKindLikeCpp::ValithriaDreamwalker, 1) => {
                    let portal = if self.difficulty.is_heroic() {
                        SPELL_VALITHRIA_NIGHTMARE_PORTAL_LIKE_CPP
                    } else {
                        SPELL_VALITHRIA_DREAM_PORTAL_LIKE_CPP
                    };
                    out.push(cast(portal, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::ValithriaDreamwalker, 2) => {
                    out.push(cast(SPELL_VALITHRIA_SUMMON_SUPPRESSER_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::ValithriaDreamwalker, 3) => {
                    out.push(cast(SPELL_VALITHRIA_BLAZING_SKELETON_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::Onyxia, 1) => {
                    out.push(cast(SPELL_ONYXIA_FLAME_BREATH_LIKE_CPP, CurrentVictim));
                }
                (IccExtraBossKindLikeCpp::Onyxia, 2) => {
                    out.push(cast(SPELL_ONYXIA_WING_BUFFET_LIKE_CPP, CurrentVictim));
                }
                (IccExtraBossKindLikeCpp::Onyxia, 3) => {
                    out.push(cast(SPELL_ONYXIA_CLEAVE_LIKE_CPP, CurrentVictim));
                }
                (IccExtraBossKindLikeCpp::Onyxia, 4) => {
                    out.push(cast(SPELL_ONYXIA_TAIL_SWEEP_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::Onyxia, 5) => {
                    out.push(cast(SPELL_ONYXIA_BELLOWING_ROAR_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::Onyxia, 6) => {
                    out.push(cast(SPELL_ONYXIA_FIREBALL_LIKE_CPP, RandomPlayer));
                }
                (IccExtraBossKindLikeCpp::Onyxia, 7) => {
                    out.push(cast(SPELL_ONYXIA_DEEP_BREATH_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::Malygos, 1) => {
                    out.push(cast(SPELL_MALYGOS_ARCANE_BREATH_LIKE_CPP, CurrentVictim));
                }
                (IccExtraBossKindLikeCpp::Malygos, 2) => {
                    out.push(cast(SPELL_MALYGOS_ARCANE_STORM_P1_LIKE_CPP, RandomPlayer));
                }
                (IccExtraBossKindLikeCpp::Malygos, 3) => {
                    out.push(cast(SPELL_MALYGOS_VORTEX_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::Malygos, 4) => {
                    out.push(trig(SPELL_MALYGOS_BERSERK_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::Malygos, 5) => {
                    out.push(cast(SPELL_MALYGOS_ARCANE_OVERLOAD_LIKE_CPP, RandomPlayer));
                    out.push(cast(SPELL_MALYGOS_SURGE_P2_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::Malygos, 6) => {
                    out.push(cast(SPELL_MALYGOS_STATIC_FIELD_LIKE_CPP, RandomPlayer));
                }
                (IccExtraBossKindLikeCpp::Malygos, 7) => {
                    out.push(cast(SPELL_MALYGOS_ARCANE_PULSE_LIKE_CPP, SelfUnit));
                }
                (IccExtraBossKindLikeCpp::Malygos, 8) => {
                    let surge = if self.difficulty.is_25_man() {
                        SPELL_MALYGOS_SURGE_P3_25_LIKE_CPP
                    } else {
                        SPELL_MALYGOS_SURGE_P3_10_LIKE_CPP
                    };
                    out.push(cast(surge, RandomPlayer));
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
