// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.70 concrete WotLK 3.4.3 5-man dungeon boss encounter scripts completing
//! **Ahn'kahet: The Old Kingdom (5/5)**, **The Oculus (4/4)**, **Drak'Tharon Keep (4/4)**,
//! and **The Culling of Stratholme (5/5 boss slots)** (`L15` / `#48`, verified against
//! `woltk-trinity-legacy`):
//! - Ahn'kahet (`619`): Elder Nadox, Prince Taldaram, Jedoga Shadowseeker, Amanitar, Herald Volazj
//! - The Oculus (`578`): Drakos the Interrogator, Varos Cloudstrider, Mage-Lord Urom, Ley-Guardian Eregos
//! - Drak'Tharon Keep (`600`): Trollgore, Novos the Summoner, King Dred, The Prophet Tharon'ja
//! - Culling of Stratholme (`595`): Meathook, Salramm the Fleshcrafter, Chrono-Lord Epoch,
//!   Infinite Corruptor (joins Mal'Ganis in P2.38)

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
};
use crate::instance_blueprints_more::{
    INSTANCE_MAP_AHNKAHET_LIKE_CPP, INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP,
    INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP, INSTANCE_MAP_THE_OCULUS_LIKE_CPP,
};
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 NPC Entries & Instance Boss Indices ────────────────

pub const NPC_ELDER_NADOX_LIKE_CPP: u32 = 29_309;
pub const BOSS_ID_ELDER_NADOX_LIKE_CPP: u32 = 0;

pub const NPC_PRINCE_TALDARAM_AK_LIKE_CPP: u32 = 29_308;
pub const BOSS_ID_PRINCE_TALDARAM_AK_LIKE_CPP: u32 = 1;

pub const NPC_JEDOGA_SHADOWSEEKER_LIKE_CPP: u32 = 29_310;
pub const BOSS_ID_JEDOGA_SHADOWSEEKER_LIKE_CPP: u32 = 2;

pub const NPC_AMANITAR_LIKE_CPP: u32 = 30_258;
pub const BOSS_ID_AMANITAR_LIKE_CPP: u32 = 3;

pub const NPC_HERALD_VOLAZJ_LIKE_CPP: u32 = 29_311;
pub const BOSS_ID_HERALD_VOLAZJ_LIKE_CPP: u32 = 4;

pub const NPC_DRAKOS_LIKE_CPP: u32 = 27_654;
pub const BOSS_ID_DRAKOS_LIKE_CPP: u32 = 0;

pub const NPC_VAROS_LIKE_CPP: u32 = 27_447;
pub const BOSS_ID_VAROS_LIKE_CPP: u32 = 1;

pub const NPC_UROM_LIKE_CPP: u32 = 27_655;
pub const BOSS_ID_UROM_LIKE_CPP: u32 = 2;

pub const NPC_EREGOS_LIKE_CPP: u32 = 27_656;
pub const BOSS_ID_EREGOS_LIKE_CPP: u32 = 3;

pub const NPC_TROLLGORE_LIKE_CPP: u32 = 26_630;
pub const BOSS_ID_TROLLGORE_LIKE_CPP: u32 = 0;

pub const NPC_NOVOS_LIKE_CPP: u32 = 26_631;
pub const BOSS_ID_NOVOS_LIKE_CPP: u32 = 1;

pub const NPC_KING_DRED_LIKE_CPP: u32 = 27_483;
pub const BOSS_ID_KING_DRED_LIKE_CPP: u32 = 2;

pub const NPC_THARON_JA_LIKE_CPP: u32 = 26_632;
pub const BOSS_ID_THARON_JA_LIKE_CPP: u32 = 3;

pub const NPC_MEATHOOK_LIKE_CPP: u32 = 26_529;
pub const BOSS_ID_MEATHOOK_LIKE_CPP: u32 = 0;

pub const NPC_SALRAMM_LIKE_CPP: u32 = 26_530;
pub const BOSS_ID_SALRAMM_LIKE_CPP: u32 = 1;

pub const NPC_CHRONO_LORD_EPOCH_LIKE_CPP: u32 = 26_532;
pub const BOSS_ID_CHRONO_LORD_EPOCH_LIKE_CPP: u32 = 2;

pub const NPC_INFINITE_CORRUPTOR_LIKE_CPP: u32 = 32_273;
pub const BOSS_ID_INFINITE_CORRUPTOR_LIKE_CPP: u32 = 4;

// ── Verified C++ 3.4.3 Spell IDs ─────────────────────────────────────────────

pub(crate) const SPELL_NADOX_BROOD_PLAGUE_LIKE_CPP: u32 = 56_130;
pub(crate) const SPELL_NADOX_BROOD_RAGE_LIKE_CPP: u32 = 59_465;
pub(crate) const SPELL_NADOX_SUMMON_SWARMERS_LIKE_CPP: u32 = 56_119;
pub(crate) const SPELL_NADOX_SUMMON_GUARD_LIKE_CPP: u32 = 56_120;

pub(crate) const SPELL_TALDARAM_BLOODTHIRST_LIKE_CPP: u32 = 55_968;
pub(crate) const SPELL_TALDARAM_FLAME_SPHERE_LIKE_CPP: u32 = 55_931;
pub(crate) const SPELL_TALDARAM_EMBRACE_LIKE_CPP: u32 = 55_959;
pub(crate) const SPELL_TALDARAM_VANISH_LIKE_CPP: u32 = 55_964;

pub(crate) const SPELL_JEDOGA_CYCLONE_STRIKE_LIKE_CPP: u32 = 56_855;
pub(crate) const SPELL_JEDOGA_LIGHTNING_BOLT_LIKE_CPP: u32 = 56_891;
pub(crate) const SPELL_JEDOGA_THUNDERSHOCK_LIKE_CPP: u32 = 56_926;
pub(crate) const SPELL_JEDOGA_SACRIFICE_BEAM_LIKE_CPP: u32 = 56_150;

pub(crate) const SPELL_AMANITAR_BASH_LIKE_CPP: u32 = 57_094;
pub(crate) const SPELL_AMANITAR_ROOTS_LIKE_CPP: u32 = 57_095;
pub(crate) const SPELL_AMANITAR_MINI_LIKE_CPP: u32 = 57_055;
pub(crate) const SPELL_AMANITAR_VENOM_VOLLEY_LIKE_CPP: u32 = 57_088;

pub(crate) const SPELL_VOLAZJ_MIND_FLAY_LIKE_CPP: u32 = 57_941;
pub(crate) const SPELL_VOLAZJ_SB_VOLLEY_LIKE_CPP: u32 = 57_942;
pub(crate) const SPELL_VOLAZJ_SHIVER_LIKE_CPP: u32 = 57_949;
pub(crate) const SPELL_VOLAZJ_INSANITY_LIKE_CPP: u32 = 57_496;

pub(crate) const SPELL_DRAKOS_MAGIC_PULL_LIKE_CPP: u32 = 51_336;
pub(crate) const SPELL_DRAKOS_STOMP_LIKE_CPP: u32 = 50_774;
pub(crate) const SPELL_DRAKOS_STOMP_H_LIKE_CPP: u32 = 59_370;

pub(crate) const SPELL_VAROS_ENERGIZE_CORES_LIKE_CPP: u32 = 50_785;
pub(crate) const SPELL_VAROS_RING_CAPTAIN_LIKE_CPP: u32 = 51_002;
pub(crate) const SPELL_VAROS_AMPLIFY_MAGIC_LIKE_CPP: u32 = 51_054;

pub(crate) const SPELL_UROM_FROSTBOMB_LIKE_CPP: u32 = 51_103;
pub(crate) const SPELL_UROM_TIME_BOMB_LIKE_CPP: u32 = 51_121;
pub(crate) const SPELL_UROM_TIME_BOMB_H_LIKE_CPP: u32 = 59_376;
pub(crate) const SPELL_UROM_TELEPORT_LIKE_CPP: u32 = 51_112;
pub(crate) const SPELL_UROM_ARCANE_EXPL_LIKE_CPP: u32 = 51_110;
pub(crate) const SPELL_UROM_ARCANE_EXPL_H_LIKE_CPP: u32 = 59_377;

pub(crate) const SPELL_EREGOS_ARCANE_BARRAGE_LIKE_CPP: u32 = 50_804;
pub(crate) const SPELL_EREGOS_ARCANE_VOLLEY_LIKE_CPP: u32 = 51_153;
pub(crate) const SPELL_EREGOS_ENRAGED_ASSAULT_LIKE_CPP: u32 = 51_170;
pub(crate) const SPELL_EREGOS_PLANAR_SHIFT_LIKE_CPP: u32 = 51_162;

pub(crate) const SPELL_TROLLGORE_INFECTED_WOUND_LIKE_CPP: u32 = 49_637;
pub(crate) const SPELL_TROLLGORE_CRUSH_LIKE_CPP: u32 = 49_639;
pub(crate) const SPELL_TROLLGORE_CORPSE_EXPLODE_LIKE_CPP: u32 = 49_555;
pub(crate) const SPELL_TROLLGORE_CONSUME_LIKE_CPP: u32 = 49_380;

pub(crate) const SPELL_NOVOS_ARCANE_FIELD_LIKE_CPP: u32 = 47_346;
pub(crate) const SPELL_NOVOS_SUMMON_HANDLER_LIKE_CPP: u32 = 49_179;
pub(crate) const SPELL_NOVOS_ARCANE_BLAST_LIKE_CPP: u32 = 49_198;
pub(crate) const SPELL_NOVOS_BLIZZARD_LIKE_CPP: u32 = 49_034;
pub(crate) const SPELL_NOVOS_FROSTBOLT_LIKE_CPP: u32 = 49_037;
pub(crate) const SPELL_NOVOS_WRATH_OF_MISERY_LIKE_CPP: u32 = 50_089;

pub(crate) const SPELL_DRED_BELLOWING_ROAR_LIKE_CPP: u32 = 22_686;
pub(crate) const SPELL_DRED_GRIEVOUS_BITE_LIKE_CPP: u32 = 48_920;
pub(crate) const SPELL_DRED_MANGLING_SLASH_LIKE_CPP: u32 = 48_873;
pub(crate) const SPELL_DRED_PIERCING_SLASH_LIKE_CPP: u32 = 48_878;
pub(crate) const SPELL_DRED_RAPTOR_CALL_LIKE_CPP: u32 = 59_416;

pub(crate) const SPELL_THARON_CURSE_OF_LIFE_LIKE_CPP: u32 = 49_527;
pub(crate) const SPELL_THARON_RAIN_OF_FIRE_LIKE_CPP: u32 = 49_518;
pub(crate) const SPELL_THARON_SHADOW_VOLLEY_LIKE_CPP: u32 = 49_528;
pub(crate) const SPELL_THARON_DECAY_FLESH_LIKE_CPP: u32 = 49_356;
pub(crate) const SPELL_THARON_EYE_BEAM_LIKE_CPP: u32 = 49_544;
pub(crate) const SPELL_THARON_LIGHTNING_BREATH_LIKE_CPP: u32 = 49_537;
pub(crate) const SPELL_THARON_POISON_CLOUD_LIKE_CPP: u32 = 49_548;
pub(crate) const SPELL_THARON_RETURN_FLESH_LIKE_CPP: u32 = 53_463;

pub(crate) const SPELL_MEATHOOK_CHAINS_LIKE_CPP: u32 = 52_696;
pub(crate) const SPELL_MEATHOOK_CHAINS_H_LIKE_CPP: u32 = 58_823;
pub(crate) const SPELL_MEATHOOK_DISEASE_LIKE_CPP: u32 = 52_666;
pub(crate) const SPELL_MEATHOOK_DISEASE_H_LIKE_CPP: u32 = 58_824;
pub(crate) const SPELL_MEATHOOK_FRENZY_LIKE_CPP: u32 = 58_841;

pub(crate) const SPELL_SALRAMM_SHADOW_BOLT_LIKE_CPP: u32 = 57_725;
pub(crate) const SPELL_SALRAMM_SHADOW_BOLT_H_LIKE_CPP: u32 = 58_827;
pub(crate) const SPELL_SALRAMM_STEAL_FLESH_LIKE_CPP: u32 = 52_708;
pub(crate) const SPELL_SALRAMM_SUMMON_GHOULS_LIKE_CPP: u32 = 52_451;
pub(crate) const SPELL_SALRAMM_EXPLODE_GHOUL_LIKE_CPP: u32 = 52_480;
pub(crate) const SPELL_SALRAMM_EXPLODE_GHOUL_H_LIKE_CPP: u32 = 58_825;
pub(crate) const SPELL_SALRAMM_CURSE_TWISTED_LIKE_CPP: u32 = 58_845;

pub(crate) const SPELL_EPOCH_CURSE_OF_EXERTION_LIKE_CPP: u32 = 52_772;
pub(crate) const SPELL_EPOCH_TIME_WARP_LIKE_CPP: u32 = 52_766;
pub(crate) const SPELL_EPOCH_TIME_STOP_LIKE_CPP: u32 = 58_848;
pub(crate) const SPELL_EPOCH_WOUNDING_STRIKE_LIKE_CPP: u32 = 52_771;
pub(crate) const SPELL_EPOCH_WOUNDING_STRIKE_H_LIKE_CPP: u32 = 58_830;

pub(crate) const SPELL_CORRUPTOR_BLIGHT_LIKE_CPP: u32 = 60_588;
pub(crate) const SPELL_CORRUPTOR_VOID_STRIKE_LIKE_CPP: u32 = 60_590;

/// Which of the 17 Wave P2.70 mid-WotLK 5-man boss encounters this state machine drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mid5ManBossKindLikeCpp {
    ElderNadox,
    PrinceTaldaramAk,
    JedogaShadowseeker,
    Amanitar,
    HeraldVolazj,
    Drakos,
    Varos,
    Urom,
    Eregos,
    Trollgore,
    Novos,
    KingDred,
    TharonJa,
    Meathook,
    Salramm,
    ChronoLordEpoch,
    InfiniteCorruptor,
}

/// Concrete state machine for one Wave P2.70 mid-WotLK 5-man dungeon boss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WotlkMid5ManBossLikeCpp {
    pub kind: Mid5ManBossKindLikeCpp,
    pub heroic: bool,
    pub engaged: bool,
    pub phase: u8,
    timers: [u32; 5],
    flag_a: bool,
    flag_b: bool,
    counter: u8,
    shielded: bool,
}

impl WotlkMid5ManBossLikeCpp {
    #[must_use]
    pub fn for_npc_entry_like_cpp(
        npc_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        let kind = match npc_entry {
            NPC_ELDER_NADOX_LIKE_CPP => Mid5ManBossKindLikeCpp::ElderNadox,
            NPC_PRINCE_TALDARAM_AK_LIKE_CPP => Mid5ManBossKindLikeCpp::PrinceTaldaramAk,
            NPC_JEDOGA_SHADOWSEEKER_LIKE_CPP => Mid5ManBossKindLikeCpp::JedogaShadowseeker,
            NPC_AMANITAR_LIKE_CPP => Mid5ManBossKindLikeCpp::Amanitar,
            NPC_HERALD_VOLAZJ_LIKE_CPP => Mid5ManBossKindLikeCpp::HeraldVolazj,
            NPC_DRAKOS_LIKE_CPP => Mid5ManBossKindLikeCpp::Drakos,
            NPC_VAROS_LIKE_CPP => Mid5ManBossKindLikeCpp::Varos,
            NPC_UROM_LIKE_CPP => Mid5ManBossKindLikeCpp::Urom,
            NPC_EREGOS_LIKE_CPP => Mid5ManBossKindLikeCpp::Eregos,
            NPC_TROLLGORE_LIKE_CPP => Mid5ManBossKindLikeCpp::Trollgore,
            NPC_NOVOS_LIKE_CPP => Mid5ManBossKindLikeCpp::Novos,
            NPC_KING_DRED_LIKE_CPP => Mid5ManBossKindLikeCpp::KingDred,
            NPC_THARON_JA_LIKE_CPP => Mid5ManBossKindLikeCpp::TharonJa,
            NPC_MEATHOOK_LIKE_CPP => Mid5ManBossKindLikeCpp::Meathook,
            NPC_SALRAMM_LIKE_CPP => Mid5ManBossKindLikeCpp::Salramm,
            NPC_CHRONO_LORD_EPOCH_LIKE_CPP => Mid5ManBossKindLikeCpp::ChronoLordEpoch,
            NPC_INFINITE_CORRUPTOR_LIKE_CPP => Mid5ManBossKindLikeCpp::InfiniteCorruptor,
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
            shielded: false,
        })
    }

    #[must_use]
    pub const fn map_id_like_cpp(&self) -> u16 {
        match self.kind {
            Mid5ManBossKindLikeCpp::ElderNadox
            | Mid5ManBossKindLikeCpp::PrinceTaldaramAk
            | Mid5ManBossKindLikeCpp::JedogaShadowseeker
            | Mid5ManBossKindLikeCpp::Amanitar
            | Mid5ManBossKindLikeCpp::HeraldVolazj => INSTANCE_MAP_AHNKAHET_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Drakos
            | Mid5ManBossKindLikeCpp::Varos
            | Mid5ManBossKindLikeCpp::Urom
            | Mid5ManBossKindLikeCpp::Eregos => INSTANCE_MAP_THE_OCULUS_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Trollgore
            | Mid5ManBossKindLikeCpp::Novos
            | Mid5ManBossKindLikeCpp::KingDred
            | Mid5ManBossKindLikeCpp::TharonJa => INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Meathook
            | Mid5ManBossKindLikeCpp::Salramm
            | Mid5ManBossKindLikeCpp::ChronoLordEpoch
            | Mid5ManBossKindLikeCpp::InfiniteCorruptor => {
                INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP
            }
        }
    }

    #[must_use]
    pub const fn boss_id_like_cpp(&self) -> u32 {
        match self.kind {
            Mid5ManBossKindLikeCpp::ElderNadox => BOSS_ID_ELDER_NADOX_LIKE_CPP,
            Mid5ManBossKindLikeCpp::PrinceTaldaramAk => BOSS_ID_PRINCE_TALDARAM_AK_LIKE_CPP,
            Mid5ManBossKindLikeCpp::JedogaShadowseeker => BOSS_ID_JEDOGA_SHADOWSEEKER_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Amanitar => BOSS_ID_AMANITAR_LIKE_CPP,
            Mid5ManBossKindLikeCpp::HeraldVolazj => BOSS_ID_HERALD_VOLAZJ_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Drakos => BOSS_ID_DRAKOS_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Varos => BOSS_ID_VAROS_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Urom => BOSS_ID_UROM_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Eregos => BOSS_ID_EREGOS_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Trollgore => BOSS_ID_TROLLGORE_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Novos => BOSS_ID_NOVOS_LIKE_CPP,
            Mid5ManBossKindLikeCpp::KingDred => BOSS_ID_KING_DRED_LIKE_CPP,
            Mid5ManBossKindLikeCpp::TharonJa => BOSS_ID_THARON_JA_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Meathook => BOSS_ID_MEATHOOK_LIKE_CPP,
            Mid5ManBossKindLikeCpp::Salramm => BOSS_ID_SALRAMM_LIKE_CPP,
            Mid5ManBossKindLikeCpp::ChronoLordEpoch => BOSS_ID_CHRONO_LORD_EPOCH_LIKE_CPP,
            Mid5ManBossKindLikeCpp::InfiniteCorruptor => BOSS_ID_INFINITE_CORRUPTOR_LIKE_CPP,
        }
    }

    /// Returns whether Novos's Arcane Field bubble or Eregos's Planar Shift is currently active.
    #[must_use]
    pub const fn is_shielded_like_cpp(&self) -> bool {
        self.shielded
    }

    /// Record a defeated Crystal Handler during Novos's Phase 1 (`boss_novos.cpp`); 4 drop the shield.
    pub fn on_novos_crystal_handler_died_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != Mid5ManBossKindLikeCpp::Novos || !self.engaged || self.phase != 1 {
            return Vec::new();
        }
        self.counter = self.counter.saturating_add(1);
        if self.counter >= 4 {
            self.phase = 2;
            self.shielded = false;
            return vec![BossEncounterActionLikeCpp::EnterPhase { phase: 2 }];
        }
        Vec::new()
    }

    /// Clear Eregos's Planar Shift shield once the planar phase ends (`boss_eregos.cpp`).
    pub fn on_eregos_planar_shift_ended_like_cpp(&mut self) {
        if self.kind == Mid5ManBossKindLikeCpp::Eregos {
            self.shielded = false;
        }
    }

    fn reset_internal(&mut self) {
        self.engaged = false;
        self.phase = 1;
        self.flag_a = false;
        self.flag_b = false;
        self.counter = 0;
        self.shielded = false;
        self.timers = match self.kind {
            Mid5ManBossKindLikeCpp::ElderNadox => [13_000, 12_000, 10_000, 0, 0],
            Mid5ManBossKindLikeCpp::PrinceTaldaramAk => [10_000, 14_000, 24_000, 0, 0],
            Mid5ManBossKindLikeCpp::JedogaShadowseeker => [3_000, 1_000, 25_000, 0, 0],
            Mid5ManBossKindLikeCpp::Amanitar => [10_000, 18_000, 12_000, 15_000, 0],
            Mid5ManBossKindLikeCpp::HeraldVolazj => [8_000, 5_000, 15_000, 0, 0],
            Mid5ManBossKindLikeCpp::Drakos => [15_000, 17_000, 0, 0, 0],
            Mid5ManBossKindLikeCpp::Varos => [12_000, 16_000, 20_000, 0, 0],
            Mid5ManBossKindLikeCpp::Urom => [8_000, 20_000, 30_000, 0, 0],
            Mid5ManBossKindLikeCpp::Eregos => [6_000, 15_000, 35_000, 0, 0],
            Mid5ManBossKindLikeCpp::Trollgore => [10_000, 5_000, 18_000, 15_000, 0],
            Mid5ManBossKindLikeCpp::Novos => [15_000, 10_000, 12_000, 4_000, 8_000],
            Mid5ManBossKindLikeCpp::KingDred => [22_000, 15_000, 12_000, 18_000, 25_000],
            Mid5ManBossKindLikeCpp::TharonJa => [10_000, 14_000, 8_000, 20_000, 0],
            Mid5ManBossKindLikeCpp::Meathook => [15_000, 4_000, 25_000, 0, 0],
            Mid5ManBossKindLikeCpp::Salramm => [2_000, 11_000, 19_000, 22_000, 30_000],
            Mid5ManBossKindLikeCpp::ChronoLordEpoch => [9_000, 25_000, 21_000, 5_000, 0],
            Mid5ManBossKindLikeCpp::InfiniteCorruptor => [12_000, 8_000, 0, 0, 0],
        };
    }

    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.reset_internal();
        self.engaged = true;
        let mut out = vec![
            BossEncounterActionLikeCpp::Talk { text_id: 0 },
            BossEncounterActionLikeCpp::SetInstanceBossState {
                map_id: self.map_id_like_cpp(),
                boss_id: self.boss_id_like_cpp(),
                state: EncounterStateLikeCpp::InProgress,
            },
        ];
        if self.kind == Mid5ManBossKindLikeCpp::Novos {
            self.shielded = true;
            out.push(cast(
                SPELL_NOVOS_ARCANE_FIELD_LIKE_CPP,
                BossSpellTargetLikeCpp::SelfUnit,
                false,
            ));
        }
        out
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

    pub fn tick_like_cpp(&mut self, diff_ms: u32, hp_pct: u8) -> Vec<BossEncounterActionLikeCpp> {
        if !self.engaged {
            return Vec::new();
        }
        let h = self.heroic;
        let mut out = Vec::new();
        use BossSpellTargetLikeCpp::{CurrentVictim as V, RandomPlayer as R, SelfUnit as S};
        match self.kind {
            Mid5ManBossKindLikeCpp::ElderNadox => {
                if !self.flag_a && hp_pct < 50 {
                    self.flag_a = true;
                    out.push(cast(SPELL_NADOX_SUMMON_GUARD_LIKE_CPP, S, true));
                }
                if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                    out.push(cast(SPELL_NADOX_BROOD_PLAGUE_LIKE_CPP, R, false));
                }
                if h && tick_timer(&mut self.timers[1], diff_ms, 12_000) {
                    out.push(cast(SPELL_NADOX_BROOD_RAGE_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 10_000) {
                    out.push(cast(SPELL_NADOX_SUMMON_SWARMERS_LIKE_CPP, S, false));
                }
            }
            Mid5ManBossKindLikeCpp::PrinceTaldaramAk => {
                if tick_timer(&mut self.timers[0], diff_ms, 10_000) {
                    out.push(cast(SPELL_TALDARAM_BLOODTHIRST_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 15_000) {
                    out.push(cast(SPELL_TALDARAM_FLAME_SPHERE_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 24_000) {
                    out.push(cast(SPELL_TALDARAM_VANISH_LIKE_CPP, S, true));
                    out.push(cast(SPELL_TALDARAM_EMBRACE_LIKE_CPP, R, false));
                }
            }
            Mid5ManBossKindLikeCpp::JedogaShadowseeker => {
                if !self.flag_a && hp_pct < 55 {
                    self.flag_a = true;
                    out.push(cast(SPELL_JEDOGA_SACRIFICE_BEAM_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                    out.push(cast(SPELL_JEDOGA_CYCLONE_STRIKE_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 4_000) {
                    out.push(cast(SPELL_JEDOGA_LIGHTNING_BOLT_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 25_000) {
                    out.push(cast(SPELL_JEDOGA_THUNDERSHOCK_LIKE_CPP, R, false));
                }
            }
            Mid5ManBossKindLikeCpp::Amanitar => {
                if tick_timer(&mut self.timers[0], diff_ms, 10_000) {
                    out.push(cast(SPELL_AMANITAR_BASH_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 20_000) {
                    out.push(cast(SPELL_AMANITAR_ROOTS_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 25_000) {
                    out.push(cast(SPELL_AMANITAR_MINI_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[3], diff_ms, 15_000) {
                    out.push(cast(SPELL_AMANITAR_VENOM_VOLLEY_LIKE_CPP, R, false));
                }
            }
            Mid5ManBossKindLikeCpp::HeraldVolazj => {
                // `boss_herald_volazj.cpp:199`: Insanity at <66% and <33% HP.
                if (!self.flag_a && hp_pct < 66) || (!self.flag_b && hp_pct < 33) {
                    if !self.flag_a {
                        self.flag_a = true;
                    } else {
                        self.flag_b = true;
                    }
                    out.push(cast(SPELL_VOLAZJ_INSANITY_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[0], diff_ms, 20_000) {
                    out.push(cast(SPELL_VOLAZJ_MIND_FLAY_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 5_000) {
                    out.push(cast(SPELL_VOLAZJ_SB_VOLLEY_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 15_000) {
                    out.push(cast(SPELL_VOLAZJ_SHIVER_LIKE_CPP, R, false));
                }
            }
            Mid5ManBossKindLikeCpp::Drakos => {
                if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                    out.push(cast(SPELL_DRAKOS_MAGIC_PULL_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 17_000) {
                    out.push(cast(
                        if h {
                            SPELL_DRAKOS_STOMP_H_LIKE_CPP
                        } else {
                            SPELL_DRAKOS_STOMP_LIKE_CPP
                        },
                        S,
                        false,
                    ));
                }
            }
            Mid5ManBossKindLikeCpp::Varos => {
                if tick_timer(&mut self.timers[0], diff_ms, 12_000) {
                    out.push(cast(SPELL_VAROS_ENERGIZE_CORES_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 16_000) {
                    out.push(cast(SPELL_VAROS_RING_CAPTAIN_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 20_000) {
                    out.push(cast(SPELL_VAROS_AMPLIFY_MAGIC_LIKE_CPP, R, false));
                }
            }
            Mid5ManBossKindLikeCpp::Urom => {
                if tick_timer(&mut self.timers[0], diff_ms, 10_000) {
                    out.push(cast(SPELL_UROM_FROSTBOMB_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 20_000) {
                    out.push(cast(
                        if h {
                            SPELL_UROM_TIME_BOMB_H_LIKE_CPP
                        } else {
                            SPELL_UROM_TIME_BOMB_LIKE_CPP
                        },
                        R,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 30_000) {
                    out.push(cast(SPELL_UROM_TELEPORT_LIKE_CPP, S, true));
                    out.push(cast(
                        if h {
                            SPELL_UROM_ARCANE_EXPL_H_LIKE_CPP
                        } else {
                            SPELL_UROM_ARCANE_EXPL_LIKE_CPP
                        },
                        S,
                        false,
                    ));
                }
            }
            Mid5ManBossKindLikeCpp::Eregos => {
                // `boss_eregos.cpp:181-188`: Planar Shift at <60% and <20% HP.
                if (!self.flag_a && hp_pct < 60) || (!self.flag_b && hp_pct < 20) {
                    if !self.flag_a {
                        self.flag_a = true;
                    } else {
                        self.flag_b = true;
                    }
                    self.shielded = true;
                    out.push(cast(SPELL_EREGOS_PLANAR_SHIFT_LIKE_CPP, S, false));
                    return out;
                }
                if self.shielded {
                    return out;
                }
                if tick_timer(&mut self.timers[0], diff_ms, 6_000) {
                    out.push(cast(SPELL_EREGOS_ARCANE_BARRAGE_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 15_000) {
                    out.push(cast(SPELL_EREGOS_ARCANE_VOLLEY_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 35_000) {
                    out.push(cast(SPELL_EREGOS_ENRAGED_ASSAULT_LIKE_CPP, S, false));
                }
            }
            Mid5ManBossKindLikeCpp::Trollgore => {
                if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                    out.push(cast(SPELL_TROLLGORE_INFECTED_WOUND_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 10_000) {
                    out.push(cast(SPELL_TROLLGORE_CRUSH_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 18_000) {
                    out.push(cast(SPELL_TROLLGORE_CORPSE_EXPLODE_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[3], diff_ms, 15_000) {
                    out.push(cast(SPELL_TROLLGORE_CONSUME_LIKE_CPP, S, false));
                }
            }
            Mid5ManBossKindLikeCpp::Novos => {
                if self.phase == 1 {
                    if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                        out.push(cast(SPELL_NOVOS_SUMMON_HANDLER_LIKE_CPP, S, false));
                    }
                } else {
                    if tick_timer(&mut self.timers[1], diff_ms, 15_000) {
                        out.push(cast(SPELL_NOVOS_ARCANE_BLAST_LIKE_CPP, S, false));
                    }
                    if tick_timer(&mut self.timers[2], diff_ms, 12_000) {
                        out.push(cast(SPELL_NOVOS_BLIZZARD_LIKE_CPP, R, false));
                    }
                    if tick_timer(&mut self.timers[3], diff_ms, 4_000) {
                        out.push(cast(SPELL_NOVOS_FROSTBOLT_LIKE_CPP, R, false));
                    }
                    if tick_timer(&mut self.timers[4], diff_ms, 8_000) {
                        out.push(cast(SPELL_NOVOS_WRATH_OF_MISERY_LIKE_CPP, R, false));
                    }
                }
            }
            Mid5ManBossKindLikeCpp::KingDred => {
                if tick_timer(&mut self.timers[0], diff_ms, 30_000) {
                    out.push(cast(SPELL_DRED_BELLOWING_ROAR_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 20_000) {
                    out.push(cast(SPELL_DRED_GRIEVOUS_BITE_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 12_000) {
                    out.push(cast(SPELL_DRED_MANGLING_SLASH_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[3], diff_ms, 18_000) {
                    out.push(cast(SPELL_DRED_PIERCING_SLASH_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[4], diff_ms, 25_000) {
                    out.push(cast(SPELL_DRED_RAPTOR_CALL_LIKE_CPP, S, false));
                }
            }
            Mid5ManBossKindLikeCpp::TharonJa => {
                if tick_timer(&mut self.timers[3], diff_ms, 20_000) {
                    if self.phase == 1 {
                        self.phase = 2;
                        out.push(cast(SPELL_THARON_DECAY_FLESH_LIKE_CPP, S, false));
                        out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    } else {
                        self.phase = 1;
                        out.push(cast(SPELL_THARON_RETURN_FLESH_LIKE_CPP, S, false));
                        out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                    }
                    return out;
                }
                if self.phase == 1 {
                    if tick_timer(&mut self.timers[0], diff_ms, 12_000) {
                        out.push(cast(SPELL_THARON_CURSE_OF_LIFE_LIKE_CPP, R, false));
                    }
                    if tick_timer(&mut self.timers[1], diff_ms, 14_000) {
                        out.push(cast(SPELL_THARON_RAIN_OF_FIRE_LIKE_CPP, R, false));
                    }
                    if tick_timer(&mut self.timers[2], diff_ms, 8_000) {
                        out.push(cast(SPELL_THARON_SHADOW_VOLLEY_LIKE_CPP, S, false));
                    }
                } else {
                    if tick_timer(&mut self.timers[0], diff_ms, 8_000) {
                        out.push(cast(SPELL_THARON_EYE_BEAM_LIKE_CPP, R, false));
                    }
                    if tick_timer(&mut self.timers[1], diff_ms, 10_000) {
                        out.push(cast(SPELL_THARON_LIGHTNING_BREATH_LIKE_CPP, V, false));
                    }
                    if tick_timer(&mut self.timers[2], diff_ms, 12_000) {
                        out.push(cast(SPELL_THARON_POISON_CLOUD_LIKE_CPP, R, false));
                    }
                }
            }
            Mid5ManBossKindLikeCpp::Meathook => {
                if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                    out.push(cast(
                        if h {
                            SPELL_MEATHOOK_CHAINS_H_LIKE_CPP
                        } else {
                            SPELL_MEATHOOK_CHAINS_LIKE_CPP
                        },
                        R,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 6_000) {
                    out.push(cast(
                        if h {
                            SPELL_MEATHOOK_DISEASE_H_LIKE_CPP
                        } else {
                            SPELL_MEATHOOK_DISEASE_LIKE_CPP
                        },
                        S,
                        false,
                    ));
                }
                if h && tick_timer(&mut self.timers[2], diff_ms, 25_000) {
                    out.push(cast(SPELL_MEATHOOK_FRENZY_LIKE_CPP, S, false));
                }
            }
            Mid5ManBossKindLikeCpp::Salramm => {
                if tick_timer(&mut self.timers[0], diff_ms, 3_000) {
                    out.push(cast(
                        if h {
                            SPELL_SALRAMM_SHADOW_BOLT_H_LIKE_CPP
                        } else {
                            SPELL_SALRAMM_SHADOW_BOLT_LIKE_CPP
                        },
                        R,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 12_000) {
                    out.push(cast(SPELL_SALRAMM_STEAL_FLESH_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 20_000) {
                    out.push(cast(SPELL_SALRAMM_SUMMON_GHOULS_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[3], diff_ms, 24_000) {
                    out.push(cast(
                        if h {
                            SPELL_SALRAMM_EXPLODE_GHOUL_H_LIKE_CPP
                        } else {
                            SPELL_SALRAMM_EXPLODE_GHOUL_LIKE_CPP
                        },
                        S,
                        true,
                    ));
                }
                if h && tick_timer(&mut self.timers[4], diff_ms, 30_000) {
                    out.push(cast(SPELL_SALRAMM_CURSE_TWISTED_LIKE_CPP, V, false));
                }
            }
            Mid5ManBossKindLikeCpp::ChronoLordEpoch => {
                if tick_timer(&mut self.timers[0], diff_ms, 10_000) {
                    out.push(cast(SPELL_EPOCH_CURSE_OF_EXERTION_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 25_000) {
                    out.push(cast(SPELL_EPOCH_TIME_WARP_LIKE_CPP, S, false));
                }
                if h && tick_timer(&mut self.timers[2], diff_ms, 21_000) {
                    out.push(cast(SPELL_EPOCH_TIME_STOP_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[3], diff_ms, 5_000) {
                    out.push(cast(
                        if h {
                            SPELL_EPOCH_WOUNDING_STRIKE_H_LIKE_CPP
                        } else {
                            SPELL_EPOCH_WOUNDING_STRIKE_LIKE_CPP
                        },
                        V,
                        false,
                    ));
                }
            }
            Mid5ManBossKindLikeCpp::InfiniteCorruptor => {
                if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                    out.push(cast(SPELL_CORRUPTOR_BLIGHT_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 8_000) {
                    out.push(cast(SPELL_CORRUPTOR_VOID_STRIKE_LIKE_CPP, V, false));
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
