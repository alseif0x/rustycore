// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Related creature-death and evade-guard hooks on [`WotlkAnyBossEncounterLikeCpp`],
//! wiring previously uninvoked multi-phase, partner-death, add-clear, and hard-mode
//! boss transitions into the live combat driver.

use crate::boss_encounter_factory::WotlkAnyBossEncounterLikeCpp;
use crate::boss_encounters::BossEncounterActionLikeCpp;
use crate::boss_encounters_early_5man::{
    Early5ManBossKindLikeCpp, NPC_DALRONN_LIKE_CPP, NPC_SKARVALD_LIKE_CPP,
};
use crate::boss_encounters_frozen_toc5::FrozenToc5BossKindLikeCpp;
use crate::boss_encounters_icc_extra::IccExtraBossKindLikeCpp;
use crate::boss_encounters_late_5man::Late5ManBossKindLikeCpp;
use crate::boss_encounters_mid_5man::Mid5ManBossKindLikeCpp;
use crate::boss_encounters_naxx_extra::NaxxExtraBossKindLikeCpp;
use crate::boss_encounters_naxx_toc::{
    NPC_FEUGEN_LIKE_CPP, NPC_FOUR_HORSEMEN_BARON_LIKE_CPP, NPC_FOUR_HORSEMEN_LADY_LIKE_CPP,
    NPC_FOUR_HORSEMEN_SIR_LIKE_CPP, NPC_FOUR_HORSEMEN_THANE_LIKE_CPP,
    NPC_NORTHREND_BEASTS_ACIDMAW_LIKE_CPP, NPC_NORTHREND_BEASTS_DREADSCALE_LIKE_CPP,
    NPC_NORTHREND_BEASTS_GORMOK_LIKE_CPP, NPC_NORTHREND_BEASTS_ICEHOWL_LIKE_CPP,
    NPC_STALAGG_LIKE_CPP, WotlkNaxxTocBossEncounterLikeCpp,
};
use crate::boss_encounters_ulduar_extra::{
    NPC_IGNIS_IRON_CONSTRUCT_LIKE_CPP, NPC_KOLOGARN_LEFT_ARM_LIKE_CPP,
    NPC_KOLOGARN_RIGHT_ARM_LIKE_CPP, NPC_RUNEMASTER_MOLGEIM_LIKE_CPP, NPC_STEELBREAKER_LIKE_CPP,
    NPC_STORMCALLER_BRUNDIR_LIKE_CPP, UlduarExtraBossKindLikeCpp,
};
use crate::boss_encounters_ulduar_toc::{
    NPC_XT002_DECONSTRUCTOR_LIKE_CPP, NPC_YOGG_SARON_LIKE_CPP,
};
use crate::boss_encounters_voa::{NPC_TEMPEST_MINION_LIKE_CPP, VoaBossKindLikeCpp};

const NPC_XT002_HEART_LIKE_CPP: u32 = 33_329;
const NPC_YOGG_SARA_LIKE_CPP: u32 = 33_134;
const NPC_NAXX_WORSHIPPER_LIKE_CPP: u32 = 16_506;
const NPC_AURIAYA_FERAL_DEFENDER_LIKE_CPP: u32 = 34_035;
const NPC_VEZAX_SARONITE_VAPOR_LIKE_CPP: u32 = 33_488;
const NPC_VEZAX_SARONITE_ANIMUS_LIKE_CPP: u32 = 33_524;
const NPC_MALYGOS_NEXUS_LORD_LIKE_CPP: u32 = 30_245;
const NPC_MALYGOS_SCION_OF_ETERNITY_LIKE_CPP: u32 = 30_249;
const NPC_ANOMALUS_CHAOTIC_RIFT_LIKE_CPP: u32 = 26_918;
const NPC_NOVOS_CRYSTAL_HANDLER_LIKE_CPP: u32 = 26_627;
const NPC_EREKEM_GUARD_LIKE_CPP: u32 = 29_395;

impl WotlkAnyBossEncounterLikeCpp {
    /// True when the active boss is in a scripted phase that blocks evade/wipe reset
    /// (currently The Lich King Phase 6 Frostmourne outro, `boss_the_lich_king.cpp:587, 873`).
    #[must_use]
    pub const fn blocks_evade_like_cpp(&self) -> bool {
        match self {
            Self::CoreRaid(b) => b.blocks_evade_like_cpp(),
            _ => false,
        }
    }

    /// Dispatch a creature death (`dead_npc_entry`) on the same instance map to an actively
    /// engaged boss encounter so multi-boss, add-phase, and hard-mode hooks fire live.
    pub fn on_related_creature_death_like_cpp(
        &mut self,
        dead_npc_entry: u32,
    ) -> Vec<BossEncounterActionLikeCpp> {
        match self {
            Self::Tier2Raid(b) => match (b.creature_entry, dead_npc_entry) {
                (NPC_XT002_DECONSTRUCTOR_LIKE_CPP, NPC_XT002_HEART_LIKE_CPP) => {
                    b.trigger_xt002_hard_mode_like_cpp()
                }
                (NPC_YOGG_SARON_LIKE_CPP, NPC_YOGG_SARA_LIKE_CPP) => {
                    b.advance_yogg_phase_two_like_cpp()
                }
                _ => Vec::new(),
            },
            Self::NaxxToc(b) => match b.as_mut() {
                WotlkNaxxTocBossEncounterLikeCpp::Thaddius { .. }
                    if matches!(dead_npc_entry, NPC_FEUGEN_LIKE_CPP | NPC_STALAGG_LIKE_CPP) =>
                {
                    b.on_thaddius_add_died_like_cpp(dead_npc_entry)
                }
                WotlkNaxxTocBossEncounterLikeCpp::FourHorsemen { .. }
                    if matches!(
                        dead_npc_entry,
                        NPC_FOUR_HORSEMEN_BARON_LIKE_CPP
                            | NPC_FOUR_HORSEMEN_LADY_LIKE_CPP
                            | NPC_FOUR_HORSEMEN_SIR_LIKE_CPP
                            | NPC_FOUR_HORSEMEN_THANE_LIKE_CPP
                    ) =>
                {
                    b.on_horseman_died_like_cpp()
                }
                WotlkNaxxTocBossEncounterLikeCpp::NorthrendBeasts { .. }
                    if matches!(
                        dead_npc_entry,
                        NPC_NORTHREND_BEASTS_GORMOK_LIKE_CPP
                            | NPC_NORTHREND_BEASTS_ACIDMAW_LIKE_CPP
                            | NPC_NORTHREND_BEASTS_DREADSCALE_LIKE_CPP
                            | NPC_NORTHREND_BEASTS_ICEHOWL_LIKE_CPP
                    ) =>
                {
                    b.on_northrend_beast_died_like_cpp(dead_npc_entry)
                }
                _ => Vec::new(),
            },
            Self::UlduarExtra(b) => match (b.kind, dead_npc_entry) {
                (UlduarExtraBossKindLikeCpp::Ignis, NPC_IGNIS_IRON_CONSTRUCT_LIKE_CPP) => {
                    b.on_ignis_construct_shattered_like_cpp()
                }
                (
                    UlduarExtraBossKindLikeCpp::AssemblyOfIron,
                    NPC_STEELBREAKER_LIKE_CPP
                    | NPC_RUNEMASTER_MOLGEIM_LIKE_CPP
                    | NPC_STORMCALLER_BRUNDIR_LIKE_CPP,
                ) => b.on_assembly_member_died_like_cpp(dead_npc_entry),
                (
                    UlduarExtraBossKindLikeCpp::Kologarn,
                    NPC_KOLOGARN_LEFT_ARM_LIKE_CPP | NPC_KOLOGARN_RIGHT_ARM_LIKE_CPP,
                ) => b.on_kologarn_arm_died_like_cpp(dead_npc_entry),
                (UlduarExtraBossKindLikeCpp::Auriaya, NPC_AURIAYA_FERAL_DEFENDER_LIKE_CPP) => {
                    b.on_auriaya_defender_died_like_cpp()
                }
                (UlduarExtraBossKindLikeCpp::GeneralVezax, NPC_VEZAX_SARONITE_VAPOR_LIKE_CPP) => {
                    b.on_vezax_vapor_killed_like_cpp();
                    Vec::new()
                }
                (UlduarExtraBossKindLikeCpp::GeneralVezax, NPC_VEZAX_SARONITE_ANIMUS_LIKE_CPP) => {
                    b.on_vezax_animus_died_like_cpp();
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Self::NaxxExtra(b)
                if b.kind == NaxxExtraBossKindLikeCpp::Faerlina
                    && dead_npc_entry == NPC_NAXX_WORSHIPPER_LIKE_CPP =>
            {
                b.on_faerlina_widows_embrace_like_cpp()
            }
            Self::Voa(b)
                if b.kind == VoaBossKindLikeCpp::Emalon
                    && dead_npc_entry == NPC_TEMPEST_MINION_LIKE_CPP =>
            {
                b.on_emalon_minion_died_like_cpp()
            }
            Self::IccExtra(b)
                if b.kind == IccExtraBossKindLikeCpp::Malygos
                    && matches!(
                        dead_npc_entry,
                        NPC_MALYGOS_NEXUS_LORD_LIKE_CPP | NPC_MALYGOS_SCION_OF_ETERNITY_LIKE_CPP
                    ) =>
            {
                b.on_malygos_p2_adds_cleared_like_cpp()
            }
            Self::Early5Man(b) => match (b.kind, dead_npc_entry) {
                (
                    Early5ManBossKindLikeCpp::SkarvaldAndDalronn,
                    NPC_SKARVALD_LIKE_CPP | NPC_DALRONN_LIKE_CPP,
                ) => b.on_skarvald_partner_died_like_cpp(dead_npc_entry == NPC_SKARVALD_LIKE_CPP),
                (Early5ManBossKindLikeCpp::Anomalus, NPC_ANOMALUS_CHAOTIC_RIFT_LIKE_CPP) => {
                    b.on_anomalus_rift_destroyed_like_cpp();
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Self::Mid5Man(b)
                if b.kind == Mid5ManBossKindLikeCpp::Novos
                    && dead_npc_entry == NPC_NOVOS_CRYSTAL_HANDLER_LIKE_CPP =>
            {
                b.on_novos_crystal_handler_died_like_cpp()
            }
            Self::FrozenToc5(b)
                if b.kind == FrozenToc5BossKindLikeCpp::ConfessorPaletress
                    && (34_942..=35_061).contains(&dead_npc_entry) =>
            {
                b.on_paletress_memory_died_like_cpp();
                Vec::new()
            }
            Self::Late5Man(b)
                if b.kind == Late5ManBossKindLikeCpp::Erekem
                    && dead_npc_entry == NPC_EREKEM_GUARD_LIKE_CPP =>
            {
                b.on_erekem_guard_died_like_cpp()
            }
            _ => Vec::new(),
        }
    }
}
