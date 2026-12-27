// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.67 concrete WotLK 3.4.3 5-man dungeon boss encounter scripts completing
//! **Utgarde Keep (3/3)**, **Utgarde Pinnacle (4/4)**, **The Nexus (5/5)**, and
//! **Azjol-Nerub (3/3)** (`L15` / `#48`, verified against `woltk-trinity-legacy`):
//! - Utgarde Keep (`574`): Prince Keleseth, Skarvald & Dalronn (joins Ingvar)
//! - Utgarde Pinnacle (`575`): Svala Sorrowgrave, Gortok Palehoof, Skadi the Ruthless (joins Ymiron)
//! - The Nexus (`576`): Commander Stoutbeard/Kolurg, Grand Magus Telestra, Anomalus, Ormorok (joins Keristrasza)
//! - Azjol-Nerub (`601`): Krik'thir the Gatewatcher, Hadronox (joins Anub'arak)

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
};
use crate::instance_blueprints::{
    INSTANCE_MAP_THE_NEXUS_LIKE_CPP, INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP,
};
use crate::instance_blueprints_more::{
    INSTANCE_MAP_AZJOL_NERUB_LIKE_CPP, INSTANCE_MAP_UTGARDE_PINNACLE_LIKE_CPP,
};
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 NPC Entries & Instance Boss Indices ────────────────

pub const NPC_PRINCE_KELESETH_UK_LIKE_CPP: u32 = 23_953;
pub const BOSS_ID_PRINCE_KELESETH_UK_LIKE_CPP: u32 = 0;

pub const NPC_SKARVALD_LIKE_CPP: u32 = 24_200;
pub const NPC_DALRONN_LIKE_CPP: u32 = 24_201;
pub const BOSS_ID_SKARVALD_DALRONN_LIKE_CPP: u32 = 1;

pub const NPC_SVALA_SORROWGRAVE_LIKE_CPP: u32 = 26_668;
pub const BOSS_ID_SVALA_SORROWGRAVE_LIKE_CPP: u32 = 0;

pub const NPC_GORTOK_PALEHOOF_LIKE_CPP: u32 = 26_687;
pub const BOSS_ID_GORTOK_PALEHOOF_LIKE_CPP: u32 = 1;

pub const NPC_SKADI_THE_RUTHLESS_LIKE_CPP: u32 = 26_693;
pub const BOSS_ID_SKADI_THE_RUTHLESS_LIKE_CPP: u32 = 2;

pub const NPC_COMMANDER_STOUTBEARD_LIKE_CPP: u32 = 26_796;
pub const NPC_COMMANDER_KOLURG_LIKE_CPP: u32 = 26_798;
pub const BOSS_ID_NEXUS_COMMANDER_LIKE_CPP: u32 = 0;

pub const NPC_MAGUS_TELESTRA_LIKE_CPP: u32 = 26_731;
pub const BOSS_ID_MAGUS_TELESTRA_LIKE_CPP: u32 = 1;

pub const NPC_ANOMALUS_LIKE_CPP: u32 = 26_763;
pub const BOSS_ID_ANOMALUS_LIKE_CPP: u32 = 2;

pub const NPC_ORMOROK_LIKE_CPP: u32 = 26_794;
pub const BOSS_ID_ORMOROK_LIKE_CPP: u32 = 3;

pub const NPC_KRIKTHIR_LIKE_CPP: u32 = 28_684;
pub const BOSS_ID_KRIKTHIR_LIKE_CPP: u32 = 0;

pub const NPC_HADRONOX_LIKE_CPP: u32 = 28_921;
pub const BOSS_ID_HADRONOX_LIKE_CPP: u32 = 1;

// ── Verified C++ 3.4.3 Spell & Summon IDs ────────────────────────────────────

pub(crate) const NPC_KELESETH_SKELETON_LIKE_CPP: u32 = 23_970;
pub(crate) const SPELL_KELESETH_SHADOWBOLT_LIKE_CPP: u32 = 43_667;
pub(crate) const SPELL_KELESETH_FROST_TOMB_LIKE_CPP: u32 = 48_400;

pub(crate) const SPELL_SKARVALD_CHARGE_LIKE_CPP: u32 = 43_651;
pub(crate) const SPELL_SKARVALD_STONE_STRIKE_LIKE_CPP: u32 = 48_583;
pub(crate) const SPELL_SKARVALD_ENRAGE_LIKE_CPP: u32 = 48_193;
pub(crate) const SPELL_SKARVALD_SUMMON_GHOST_LIKE_CPP: u32 = 48_613;
pub(crate) const SPELL_DALRONN_SHADOW_BOLT_LIKE_CPP: u32 = 43_649;
pub(crate) const SPELL_DALRONN_DEBILITATE_LIKE_CPP: u32 = 43_650;
pub(crate) const SPELL_DALRONN_SUMMON_SKELETONS_LIKE_CPP: u32 = 52_611;
pub(crate) const SPELL_DALRONN_SUMMON_GHOST_LIKE_CPP: u32 = 48_612;

pub(crate) const SPELL_SVALA_SINISTER_STRIKE_LIKE_CPP: u32 = 15_667;
pub(crate) const SPELL_SVALA_SINISTER_STRIKE_H_LIKE_CPP: u32 = 59_409;
pub(crate) const SPELL_SVALA_CALL_FLAMES_LIKE_CPP: u32 = 48_258;
pub(crate) const SPELL_SVALA_RITUAL_PREP_LIKE_CPP: u32 = 48_267;
pub(crate) const SPELL_SVALA_RITUAL_OF_SWORD_LIKE_CPP: u32 = 48_276;

pub(crate) const SPELL_GORTOK_ARCING_SMASH_LIKE_CPP: u32 = 48_260;
pub(crate) const SPELL_GORTOK_IMPALE_LIKE_CPP: u32 = 48_261;
pub(crate) const SPELL_GORTOK_IMPALE_H_LIKE_CPP: u32 = 59_268;
pub(crate) const SPELL_GORTOK_WITHERING_ROAR_LIKE_CPP: u32 = 48_256;
pub(crate) const SPELL_GORTOK_WITHERING_ROAR_H_LIKE_CPP: u32 = 59_267;

pub(crate) const SPELL_SKADI_FREEZING_CLOUD_LIKE_CPP: u32 = 47_579;
pub(crate) const SPELL_SKADI_CRUSH_LIKE_CPP: u32 = 50_234;
pub(crate) const SPELL_SKADI_POISONED_SPEAR_LIKE_CPP: u32 = 50_255;
pub(crate) const SPELL_SKADI_WHIRLWIND_LIKE_CPP: u32 = 50_228;

pub(crate) const SPELL_NEXCMD_BATTLE_SHOUT_LIKE_CPP: u32 = 31_403;
pub(crate) const SPELL_NEXCMD_CHARGE_LIKE_CPP: u32 = 60_067;
pub(crate) const SPELL_NEXCMD_FRIGHTENING_SHOUT_LIKE_CPP: u32 = 19_134;
pub(crate) const SPELL_NEXCMD_WHIRLWIND_LIKE_CPP: u32 = 38_618;

pub(crate) const SPELL_TELESTRA_ICE_NOVA_LIKE_CPP: u32 = 47_772;
pub(crate) const SPELL_TELESTRA_FIREBOMB_LIKE_CPP: u32 = 47_773;
pub(crate) const SPELL_TELESTRA_GRAVITY_WELL_LIKE_CPP: u32 = 47_756;
pub(crate) const SPELL_TELESTRA_SUMMON_CLONES_LIKE_CPP: u32 = 47_710;
pub(crate) const SPELL_TELESTRA_SPAWN_BACK_IN_LIKE_CPP: u32 = 47_714;

pub(crate) const SPELL_ANOMALUS_SPARK_LIKE_CPP: u32 = 47_751;
pub(crate) const SPELL_ANOMALUS_SPARK_H_LIKE_CPP: u32 = 57_062;
pub(crate) const SPELL_ANOMALUS_RIFT_SHIELD_LIKE_CPP: u32 = 47_748;
pub(crate) const SPELL_ANOMALUS_CREATE_RIFT_LIKE_CPP: u32 = 47_743;

pub(crate) const SPELL_ORMOROK_CRYSTAL_SPIKES_LIKE_CPP: u32 = 47_958;
pub(crate) const SPELL_ORMOROK_TRAMPLE_LIKE_CPP: u32 = 48_016;
pub(crate) const SPELL_ORMOROK_SPELL_REFLECTION_LIKE_CPP: u32 = 47_981;
pub(crate) const SPELL_ORMOROK_TANGLER_LIKE_CPP: u32 = 61_564;
pub(crate) const SPELL_ORMOROK_FRENZY_LIKE_CPP: u32 = 48_017;

pub(crate) const SPELL_KRIKTHIR_SWARM_LIKE_CPP: u32 = 52_440;
pub(crate) const SPELL_KRIKTHIR_MIND_FLAY_LIKE_CPP: u32 = 52_586;
pub(crate) const SPELL_KRIKTHIR_CURSE_OF_FATIGUE_LIKE_CPP: u32 = 52_592;
pub(crate) const SPELL_KRIKTHIR_FRENZY_LIKE_CPP: u32 = 28_747;

pub(crate) const SPELL_HADRONOX_LEECH_POISON_LIKE_CPP: u32 = 53_030;
pub(crate) const SPELL_HADRONOX_ACID_CLOUD_LIKE_CPP: u32 = 53_400;
pub(crate) const SPELL_HADRONOX_WEB_GRAB_LIKE_CPP: u32 = 57_731;
pub(crate) const SPELL_HADRONOX_PIERCE_ARMOR_LIKE_CPP: u32 = 53_418;
pub(crate) const SPELL_HADRONOX_WEB_FRONT_DOORS_LIKE_CPP: u32 = 53_177;

/// Which of the 11 Wave P2.67 early WotLK 5-man boss encounters this state machine drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Early5ManBossKindLikeCpp {
    PrinceKeleseth,
    SkarvaldAndDalronn,
    SvalaSorrowgrave,
    GortokPalehoof,
    SkadiTheRuthless,
    NexusCommander,
    GrandMagusTelestra,
    Anomalus,
    Ormorok,
    KrikthirTheGatewatcher,
    Hadronox,
}

/// Concrete state machine for one Wave P2.67 early WotLK 5-man dungeon boss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WotlkEarly5ManBossLikeCpp {
    pub kind: Early5ManBossKindLikeCpp,
    pub heroic: bool,
    pub engaged: bool,
    pub phase: u8,
    timers: [u32; 5],
    flag_a: bool,
    flag_b: bool,
    counter: u8,
    active_shield_or_split: bool,
}

impl WotlkEarly5ManBossLikeCpp {
    #[must_use]
    pub fn for_npc_entry_like_cpp(
        npc_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        let kind = match npc_entry {
            NPC_PRINCE_KELESETH_UK_LIKE_CPP => Early5ManBossKindLikeCpp::PrinceKeleseth,
            NPC_SKARVALD_LIKE_CPP | NPC_DALRONN_LIKE_CPP => {
                Early5ManBossKindLikeCpp::SkarvaldAndDalronn
            }
            NPC_SVALA_SORROWGRAVE_LIKE_CPP => Early5ManBossKindLikeCpp::SvalaSorrowgrave,
            NPC_GORTOK_PALEHOOF_LIKE_CPP => Early5ManBossKindLikeCpp::GortokPalehoof,
            NPC_SKADI_THE_RUTHLESS_LIKE_CPP => Early5ManBossKindLikeCpp::SkadiTheRuthless,
            NPC_COMMANDER_STOUTBEARD_LIKE_CPP | NPC_COMMANDER_KOLURG_LIKE_CPP => {
                Early5ManBossKindLikeCpp::NexusCommander
            }
            NPC_MAGUS_TELESTRA_LIKE_CPP => Early5ManBossKindLikeCpp::GrandMagusTelestra,
            NPC_ANOMALUS_LIKE_CPP => Early5ManBossKindLikeCpp::Anomalus,
            NPC_ORMOROK_LIKE_CPP => Early5ManBossKindLikeCpp::Ormorok,
            NPC_KRIKTHIR_LIKE_CPP => Early5ManBossKindLikeCpp::KrikthirTheGatewatcher,
            NPC_HADRONOX_LIKE_CPP => Early5ManBossKindLikeCpp::Hadronox,
            _ => return None,
        };
        Some(Self {
            kind,
            heroic: difficulty.is_heroic(),
            engaged: false,
            phase: 1,
            timers: [0; 5],
            flag_a: false,
            flag_b: false,
            counter: 0,
            active_shield_or_split: false,
        })
    }

    #[must_use]
    pub const fn map_id_like_cpp(&self) -> u16 {
        match self.kind {
            Early5ManBossKindLikeCpp::PrinceKeleseth
            | Early5ManBossKindLikeCpp::SkarvaldAndDalronn => INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP,
            Early5ManBossKindLikeCpp::SvalaSorrowgrave
            | Early5ManBossKindLikeCpp::GortokPalehoof
            | Early5ManBossKindLikeCpp::SkadiTheRuthless => INSTANCE_MAP_UTGARDE_PINNACLE_LIKE_CPP,
            Early5ManBossKindLikeCpp::NexusCommander
            | Early5ManBossKindLikeCpp::GrandMagusTelestra
            | Early5ManBossKindLikeCpp::Anomalus
            | Early5ManBossKindLikeCpp::Ormorok => INSTANCE_MAP_THE_NEXUS_LIKE_CPP,
            Early5ManBossKindLikeCpp::KrikthirTheGatewatcher
            | Early5ManBossKindLikeCpp::Hadronox => INSTANCE_MAP_AZJOL_NERUB_LIKE_CPP,
        }
    }

    #[must_use]
    pub const fn boss_id_like_cpp(&self) -> u32 {
        match self.kind {
            Early5ManBossKindLikeCpp::PrinceKeleseth => BOSS_ID_PRINCE_KELESETH_UK_LIKE_CPP,
            Early5ManBossKindLikeCpp::SkarvaldAndDalronn => BOSS_ID_SKARVALD_DALRONN_LIKE_CPP,
            Early5ManBossKindLikeCpp::SvalaSorrowgrave => BOSS_ID_SVALA_SORROWGRAVE_LIKE_CPP,
            Early5ManBossKindLikeCpp::GortokPalehoof => BOSS_ID_GORTOK_PALEHOOF_LIKE_CPP,
            Early5ManBossKindLikeCpp::SkadiTheRuthless => BOSS_ID_SKADI_THE_RUTHLESS_LIKE_CPP,
            Early5ManBossKindLikeCpp::NexusCommander => BOSS_ID_NEXUS_COMMANDER_LIKE_CPP,
            Early5ManBossKindLikeCpp::GrandMagusTelestra => BOSS_ID_MAGUS_TELESTRA_LIKE_CPP,
            Early5ManBossKindLikeCpp::Anomalus => BOSS_ID_ANOMALUS_LIKE_CPP,
            Early5ManBossKindLikeCpp::Ormorok => BOSS_ID_ORMOROK_LIKE_CPP,
            Early5ManBossKindLikeCpp::KrikthirTheGatewatcher => BOSS_ID_KRIKTHIR_LIKE_CPP,
            Early5ManBossKindLikeCpp::Hadronox => BOSS_ID_HADRONOX_LIKE_CPP,
        }
    }

    /// Returns whether Telestra is currently split into clones or Anomalus has Rift Shield up.
    #[must_use]
    pub const fn is_shielded_or_split_like_cpp(&self) -> bool {
        self.active_shield_or_split
    }

    fn reset_internal(&mut self) {
        self.engaged = false;
        self.phase = 1;
        self.flag_a = false;
        self.flag_b = false;
        self.counter = 0;
        self.active_shield_or_split = false;
        self.timers = match self.kind {
            Early5ManBossKindLikeCpp::PrinceKeleseth => [3_000, 14_000, 20_000, 0, 0],
            Early5ManBossKindLikeCpp::SkarvaldAndDalronn => [5_000, 10_000, 20_000, 2_000, 15_000],
            Early5ManBossKindLikeCpp::SvalaSorrowgrave => [7_000, 15_000, 0, 0, 0],
            Early5ManBossKindLikeCpp::GortokPalehoof => [15_000, 12_000, 10_000, 0, 0],
            Early5ManBossKindLikeCpp::SkadiTheRuthless => [10_000, 8_000, 10_000, 20_000, 0],
            Early5ManBossKindLikeCpp::NexusCommander => [2_000, 8_000, 15_000, 12_000, 0],
            Early5ManBossKindLikeCpp::GrandMagusTelestra => [7_000, 2_000, 15_000, 0, 0],
            Early5ManBossKindLikeCpp::Anomalus => [5_000, 25_000, 0, 0, 0],
            Early5ManBossKindLikeCpp::Ormorok => [12_000, 10_000, 30_000, 17_000, 0],
            Early5ManBossKindLikeCpp::KrikthirTheGatewatcher => [10_000, 15_000, 12_000, 0, 0],
            Early5ManBossKindLikeCpp::Hadronox => [5_000, 10_000, 15_000, 12_000, 25_000],
        };
    }

    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.reset_internal();
        self.engaged = true;
        vec![
            BossEncounterActionLikeCpp::Talk { text_id: 0 },
            BossEncounterActionLikeCpp::SetInstanceBossState {
                map_id: self.map_id_like_cpp(),
                boss_id: self.boss_id_like_cpp(),
                state: EncounterStateLikeCpp::InProgress,
            },
        ]
    }

    pub fn on_evade_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.reset_internal();
        vec![BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: self.map_id_like_cpp(),
            boss_id: self.boss_id_like_cpp(),
            state: EncounterStateLikeCpp::Fail,
        }]
    }

    pub fn on_death_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.engaged = false;
        vec![
            BossEncounterActionLikeCpp::Talk { text_id: 1 },
            BossEncounterActionLikeCpp::SetInstanceBossState {
                map_id: self.map_id_like_cpp(),
                boss_id: self.boss_id_like_cpp(),
                state: EncounterStateLikeCpp::Done,
            },
        ]
    }

    /// Trigger when either Skarvald or Dalronn falls first (`boss_skarvald_dalronn.cpp`).
    pub fn on_skarvald_partner_died_like_cpp(
        &mut self,
        skarvald_died: bool,
    ) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != Early5ManBossKindLikeCpp::SkarvaldAndDalronn || !self.engaged || self.flag_a
        {
            return Vec::new();
        }
        self.flag_a = true;
        let spell_id = if skarvald_died {
            SPELL_SKARVALD_SUMMON_GHOST_LIKE_CPP
        } else {
            SPELL_DALRONN_SUMMON_GHOST_LIKE_CPP
        };
        vec![cast(spell_id, BossSpellTargetLikeCpp::SelfUnit, true)]
    }

    /// Record one harpoon hit on Grauf (`boss_skadi.cpp`); 3 hits dismount Skadi into Phase 2.
    pub fn on_skadi_harpoon_hit_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != Early5ManBossKindLikeCpp::SkadiTheRuthless
            || !self.engaged
            || self.phase != 1
        {
            return Vec::new();
        }
        self.counter = self.counter.saturating_add(1);
        if self.counter >= 3 {
            self.phase = 2;
            return vec![BossEncounterActionLikeCpp::EnterPhase { phase: 2 }];
        }
        Vec::new()
    }

    /// Clear Telestra's clone split phase once all 3 elemental clones are defeated.
    pub fn on_telestra_clones_cleared_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != Early5ManBossKindLikeCpp::GrandMagusTelestra || !self.active_shield_or_split
        {
            return Vec::new();
        }
        self.active_shield_or_split = false;
        vec![cast(
            SPELL_TELESTRA_SPAWN_BACK_IN_LIKE_CPP,
            BossSpellTargetLikeCpp::SelfUnit,
            true,
        )]
    }

    /// Clear Anomalus's Rift Shield once the Chaotic Rift spawned at 50% HP is destroyed.
    pub fn on_anomalus_rift_destroyed_like_cpp(&mut self) {
        if self.kind == Early5ManBossKindLikeCpp::Anomalus {
            self.active_shield_or_split = false;
        }
    }

    pub fn tick_like_cpp(&mut self, diff_ms: u32, hp_pct: u8) -> Vec<BossEncounterActionLikeCpp> {
        if !self.engaged {
            return Vec::new();
        }
        let mut out = Vec::new();
        match self.kind {
            Early5ManBossKindLikeCpp::PrinceKeleseth => {
                if tick_timer(&mut self.timers[0], diff_ms, 3_000) {
                    out.push(cast(
                        SPELL_KELESETH_SHADOWBOLT_LIKE_CPP,
                        BossSpellTargetLikeCpp::CurrentVictim,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 28_000) {
                    out.push(cast(
                        SPELL_KELESETH_FROST_TOMB_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 25_000) {
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_KELESETH_SKELETON_LIKE_CPP,
                        count: 5,
                    });
                }
            }
            Early5ManBossKindLikeCpp::SkarvaldAndDalronn => {
                if tick_timer(&mut self.timers[0], diff_ms, 10_000) {
                    out.push(cast(
                        SPELL_SKARVALD_CHARGE_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 10_000) {
                    out.push(cast(
                        SPELL_SKARVALD_STONE_STRIKE_LIKE_CPP,
                        BossSpellTargetLikeCpp::CurrentVictim,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 25_000) {
                    out.push(cast(
                        SPELL_SKARVALD_ENRAGE_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[3], diff_ms, 3_000) {
                    out.push(cast(
                        SPELL_DALRONN_SHADOW_BOLT_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[4], diff_ms, 15_000) {
                    out.push(cast(
                        SPELL_DALRONN_DEBILITATE_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                    if self.heroic {
                        out.push(cast(
                            SPELL_DALRONN_SUMMON_SKELETONS_LIKE_CPP,
                            BossSpellTargetLikeCpp::SelfUnit,
                            false,
                        ));
                    }
                }
            }
            Early5ManBossKindLikeCpp::SvalaSorrowgrave => {
                if !self.flag_a && hp_pct < 50 {
                    self.flag_a = true;
                    out.push(cast(
                        SPELL_SVALA_RITUAL_PREP_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                    out.push(cast(
                        SPELL_SVALA_RITUAL_OF_SWORD_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[0], diff_ms, 7_000) {
                    let s = if self.heroic {
                        SPELL_SVALA_SINISTER_STRIKE_H_LIKE_CPP
                    } else {
                        SPELL_SVALA_SINISTER_STRIKE_LIKE_CPP
                    };
                    out.push(cast(s, BossSpellTargetLikeCpp::CurrentVictim, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 18_000) {
                    out.push(cast(
                        SPELL_SVALA_CALL_FLAMES_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
            }
            Early5ManBossKindLikeCpp::GortokPalehoof => {
                if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                    out.push(cast(
                        SPELL_GORTOK_ARCING_SMASH_LIKE_CPP,
                        BossSpellTargetLikeCpp::CurrentVictim,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 12_000) {
                    let s = if self.heroic {
                        SPELL_GORTOK_IMPALE_H_LIKE_CPP
                    } else {
                        SPELL_GORTOK_IMPALE_LIKE_CPP
                    };
                    out.push(cast(s, BossSpellTargetLikeCpp::RandomPlayer, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 10_000) {
                    let s = if self.heroic {
                        SPELL_GORTOK_WITHERING_ROAR_H_LIKE_CPP
                    } else {
                        SPELL_GORTOK_WITHERING_ROAR_LIKE_CPP
                    };
                    out.push(cast(s, BossSpellTargetLikeCpp::SelfUnit, false));
                }
            }
            Early5ManBossKindLikeCpp::SkadiTheRuthless => {
                if self.phase == 1 {
                    if tick_timer(&mut self.timers[0], diff_ms, 10_000) {
                        out.push(cast(
                            SPELL_SKADI_FREEZING_CLOUD_LIKE_CPP,
                            BossSpellTargetLikeCpp::SelfUnit,
                            false,
                        ));
                    }
                } else {
                    if tick_timer(&mut self.timers[1], diff_ms, 8_000) {
                        out.push(cast(
                            SPELL_SKADI_CRUSH_LIKE_CPP,
                            BossSpellTargetLikeCpp::CurrentVictim,
                            false,
                        ));
                    }
                    if tick_timer(&mut self.timers[2], diff_ms, 10_000) {
                        out.push(cast(
                            SPELL_SKADI_POISONED_SPEAR_LIKE_CPP,
                            BossSpellTargetLikeCpp::RandomPlayer,
                            false,
                        ));
                    }
                    if tick_timer(&mut self.timers[3], diff_ms, 20_000) {
                        out.push(cast(
                            SPELL_SKADI_WHIRLWIND_LIKE_CPP,
                            BossSpellTargetLikeCpp::SelfUnit,
                            false,
                        ));
                    }
                }
            }
            Early5ManBossKindLikeCpp::NexusCommander => {
                if tick_timer(&mut self.timers[0], diff_ms, 120_000) {
                    out.push(cast(
                        SPELL_NEXCMD_BATTLE_SHOUT_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 12_000) {
                    out.push(cast(
                        SPELL_NEXCMD_CHARGE_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 15_000) {
                    out.push(cast(
                        SPELL_NEXCMD_FRIGHTENING_SHOUT_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[3], diff_ms, 18_000) {
                    out.push(cast(
                        SPELL_NEXCMD_WHIRLWIND_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
            }
            Early5ManBossKindLikeCpp::GrandMagusTelestra => {
                // `boss_magus_telestra.cpp:164-177`: 1 split at <50% Normal; 2 splits at <65% & <35% Heroic.
                let trigger_split1 = if self.heroic {
                    hp_pct < 65
                } else {
                    hp_pct < 50
                };
                let trigger_split2 = self.heroic && hp_pct < 35;
                if (!self.flag_a && trigger_split1)
                    || (!self.flag_b && self.flag_a && trigger_split2)
                {
                    if !self.flag_a {
                        self.flag_a = true;
                    } else {
                        self.flag_b = true;
                    }
                    self.active_shield_or_split = true;
                    out.push(cast(
                        SPELL_TELESTRA_SUMMON_CLONES_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        true,
                    ));
                    return out;
                }
                if self.active_shield_or_split {
                    return out;
                }
                if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                    out.push(cast(
                        SPELL_TELESTRA_ICE_NOVA_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 4_000) {
                    out.push(cast(
                        SPELL_TELESTRA_FIREBOMB_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 15_000) {
                    out.push(cast(
                        SPELL_TELESTRA_GRAVITY_WELL_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
            }
            Early5ManBossKindLikeCpp::Anomalus => {
                if !self.flag_a && hp_pct < 50 {
                    self.flag_a = true;
                    self.active_shield_or_split = true;
                    out.push(cast(
                        SPELL_ANOMALUS_RIFT_SHIELD_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        true,
                    ));
                    out.push(cast(
                        SPELL_ANOMALUS_CREATE_RIFT_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        true,
                    ));
                }
                if tick_timer(&mut self.timers[0], diff_ms, 5_000) {
                    let s = if self.heroic {
                        SPELL_ANOMALUS_SPARK_H_LIKE_CPP
                    } else {
                        SPELL_ANOMALUS_SPARK_LIKE_CPP
                    };
                    out.push(cast(s, BossSpellTargetLikeCpp::RandomPlayer, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 25_000) {
                    out.push(cast(
                        SPELL_ANOMALUS_CREATE_RIFT_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
            }
            Early5ManBossKindLikeCpp::Ormorok => {
                if !self.flag_a && hp_pct < 25 {
                    self.flag_a = true;
                    out.push(cast(
                        SPELL_ORMOROK_FRENZY_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[0], diff_ms, 20_000) {
                    out.push(cast(
                        SPELL_ORMOROK_CRYSTAL_SPIKES_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 10_000) {
                    out.push(cast(
                        SPELL_ORMOROK_TRAMPLE_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 30_000) {
                    out.push(cast(
                        SPELL_ORMOROK_SPELL_REFLECTION_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
                if self.heroic && tick_timer(&mut self.timers[3], diff_ms, 17_000) {
                    out.push(cast(
                        SPELL_ORMOROK_TANGLER_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                }
            }
            Early5ManBossKindLikeCpp::KrikthirTheGatewatcher => {
                if !self.flag_a && hp_pct < 10 {
                    self.flag_a = true;
                    out.push(cast(
                        SPELL_KRIKTHIR_FRENZY_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                    out.push(cast(
                        SPELL_KRIKTHIR_MIND_FLAY_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 15_000) {
                    out.push(cast(
                        SPELL_KRIKTHIR_CURSE_OF_FATIGUE_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 20_000) {
                    out.push(cast(
                        SPELL_KRIKTHIR_SWARM_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
            }
            Early5ManBossKindLikeCpp::Hadronox => {
                if tick_timer(&mut self.timers[0], diff_ms, 12_000) {
                    out.push(cast(
                        SPELL_HADRONOX_LEECH_POISON_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 15_000) {
                    out.push(cast(
                        SPELL_HADRONOX_ACID_CLOUD_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 15_000) {
                    out.push(cast(
                        SPELL_HADRONOX_WEB_GRAB_LIKE_CPP,
                        BossSpellTargetLikeCpp::RandomPlayer,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[3], diff_ms, 12_000) {
                    out.push(cast(
                        SPELL_HADRONOX_PIERCE_ARMOR_LIKE_CPP,
                        BossSpellTargetLikeCpp::CurrentVictim,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[4], diff_ms, 25_000) {
                    out.push(cast(
                        SPELL_HADRONOX_WEB_FRONT_DOORS_LIKE_CPP,
                        BossSpellTargetLikeCpp::SelfUnit,
                        false,
                    ));
                }
            }
        }
        out
    }
}

const fn cast(
    spell_id: u32,
    target: BossSpellTargetLikeCpp,
    triggered: bool,
) -> BossEncounterActionLikeCpp {
    BossEncounterActionLikeCpp::CastSpell {
        spell_id,
        target,
        triggered,
    }
}

fn tick_timer(remaining: &mut u32, diff_ms: u32, reset_ms: u32) -> bool {
    if diff_ms >= *remaining {
        *remaining = reset_ms;
        true
    } else {
        *remaining -= diff_ms;
        false
    }
}
