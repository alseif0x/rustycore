// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.64 unified WotLK 3.4.3 boss encounter factory and lifecycle dispatcher
//! across all **71** concrete boss scripts (54 raid bosses across 9/9 raids + 17 5-man bosses)
//! (`L15` / `#48`).

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, RaidDifficultyLikeCpp, WotlkBossEncounterLikeCpp,
};
use crate::boss_encounters_dungeons::WotlkDungeonBossEncounterLikeCpp;
use crate::boss_encounters_frozen_toc5::WotlkFrozenToc5BossLikeCpp;
use crate::boss_encounters_icc_extra::WotlkIccExtraBossLikeCpp;
use crate::boss_encounters_icc_ulduar::WotlkWingBossEncounterLikeCpp;
use crate::boss_encounters_naxx_extra::WotlkNaxxExtraBossLikeCpp;
use crate::boss_encounters_naxx_toc::WotlkNaxxTocBossEncounterLikeCpp;
use crate::boss_encounters_ulduar_extra::WotlkUlduarExtraBossLikeCpp;
use crate::boss_encounters_ulduar_toc::WotlkTier2BossEncounterLikeCpp;
use crate::boss_encounters_voa::WotlkVoaBossLikeCpp;
use crate::instance_blueprints::{
    INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
};
use crate::{
    BOSS_ID_FACTION_CHAMPIONS_LIKE_CPP, BOSS_ID_FOUR_HORSEMEN_LIKE_CPP, BOSS_ID_HEIGAN_LIKE_CPP,
    BOSS_ID_LOATHEB_LIKE_CPP, BOSS_ID_NORTHREND_BEASTS_LIKE_CPP, BOSS_ID_SAPPHIRON_LIKE_CPP,
    BOSS_ID_THADDIUS_LIKE_CPP, BOSS_ID_TWIN_VALKYR_LIKE_CPP,
};

/// Unified handle wrapping every concrete WotLK 3.4.3 boss encounter state machine.
#[derive(Debug, Clone)]
pub enum WotlkAnyBossEncounterLikeCpp {
    CoreRaid(Box<WotlkBossEncounterLikeCpp>),
    Tier2Raid(Box<WotlkTier2BossEncounterLikeCpp>),
    IccUlduarWing(Box<WotlkWingBossEncounterLikeCpp>),
    NaxxToc(Box<WotlkNaxxTocBossEncounterLikeCpp>),
    IccExtra(Box<WotlkIccExtraBossLikeCpp>),
    UlduarExtra(Box<WotlkUlduarExtraBossLikeCpp>),
    NaxxExtra(Box<WotlkNaxxExtraBossLikeCpp>),
    Voa(Box<WotlkVoaBossLikeCpp>),
    DungeonCore(Box<WotlkDungeonBossEncounterLikeCpp>),
    FrozenToc5(Box<WotlkFrozenToc5BossLikeCpp>),
}

impl WotlkAnyBossEncounterLikeCpp {
    /// Resolve and construct the concrete WotLK boss encounter state machine for `npc_entry`.
    #[must_use]
    pub fn for_npc_entry_like_cpp(
        npc_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        if let Some(b) = WotlkBossEncounterLikeCpp::for_creature_entry_like_cpp(npc_entry, difficulty) {
            return Some(Self::CoreRaid(Box::new(b)));
        }
        if let Some(b) =
            WotlkTier2BossEncounterLikeCpp::for_creature_entry_like_cpp(npc_entry, difficulty)
        {
            return Some(Self::Tier2Raid(Box::new(b)));
        }
        if let Some(b) =
            WotlkWingBossEncounterLikeCpp::for_creature_like_cpp(npc_entry, difficulty)
        {
            return Some(Self::IccUlduarWing(Box::new(b)));
        }
        if let Some(b) = WotlkNaxxTocBossEncounterLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty)
        {
            return Some(Self::NaxxToc(Box::new(b)));
        }
        if let Some(b) = WotlkIccExtraBossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty) {
            return Some(Self::IccExtra(Box::new(b)));
        }
        if let Some(b) = WotlkUlduarExtraBossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty) {
            return Some(Self::UlduarExtra(Box::new(b)));
        }
        if let Some(b) = WotlkNaxxExtraBossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty) {
            return Some(Self::NaxxExtra(Box::new(b)));
        }
        if let Some(b) = WotlkVoaBossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty) {
            return Some(Self::Voa(Box::new(b)));
        }
        if let Some(b) =
            WotlkDungeonBossEncounterLikeCpp::for_creature_like_cpp(npc_entry, difficulty.is_heroic())
        {
            return Some(Self::DungeonCore(Box::new(b)));
        }
        WotlkFrozenToc5BossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty)
            .map(|b| Self::FrozenToc5(Box::new(b)))
    }

    #[must_use]
    pub fn map_and_boss_id_like_cpp(&self) -> (u16, u32) {
        match self {
            Self::CoreRaid(b) => (b.map_id, b.boss_id),
            Self::Tier2Raid(b) => (b.map_id, b.boss_id),
            Self::IccUlduarWing(b) => (b.map_id, b.boss_id),
            Self::NaxxToc(b) => match b.as_ref() {
                WotlkNaxxTocBossEncounterLikeCpp::Heigan { .. } => {
                    (INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, BOSS_ID_HEIGAN_LIKE_CPP)
                }
                WotlkNaxxTocBossEncounterLikeCpp::Loatheb { .. } => {
                    (INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, BOSS_ID_LOATHEB_LIKE_CPP)
                }
                WotlkNaxxTocBossEncounterLikeCpp::Thaddius { .. } => {
                    (INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, BOSS_ID_THADDIUS_LIKE_CPP)
                }
                WotlkNaxxTocBossEncounterLikeCpp::FourHorsemen { .. } => {
                    (INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, BOSS_ID_FOUR_HORSEMEN_LIKE_CPP)
                }
                WotlkNaxxTocBossEncounterLikeCpp::Sapphiron { .. } => {
                    (INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, BOSS_ID_SAPPHIRON_LIKE_CPP)
                }
                WotlkNaxxTocBossEncounterLikeCpp::NorthrendBeasts { .. } => (
                    INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
                    BOSS_ID_NORTHREND_BEASTS_LIKE_CPP,
                ),
                WotlkNaxxTocBossEncounterLikeCpp::FactionChampions { .. } => (
                    INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
                    BOSS_ID_FACTION_CHAMPIONS_LIKE_CPP,
                ),
                WotlkNaxxTocBossEncounterLikeCpp::TwinValkyr { .. } => (
                    INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
                    BOSS_ID_TWIN_VALKYR_LIKE_CPP,
                ),
            },
            Self::IccExtra(b) => (b.map_id_like_cpp(), b.boss_id_like_cpp()),
            Self::UlduarExtra(b) => (b.map_id_like_cpp(), b.boss_id_like_cpp()),
            Self::NaxxExtra(b) => (b.map_id_like_cpp(), b.boss_id_like_cpp()),
            Self::Voa(b) => (b.map_id_like_cpp(), b.boss_id_like_cpp()),
            Self::DungeonCore(b) => (b.map_id, b.boss_id),
            Self::FrozenToc5(b) => (b.map_id_like_cpp(), b.boss_id_like_cpp()),
        }
    }

    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        match self {
            Self::CoreRaid(b) => b.on_engage_like_cpp(),
            Self::Tier2Raid(b) => b.on_engage_like_cpp(),
            Self::IccUlduarWing(b) => b.on_engage_like_cpp(),
            Self::NaxxToc(b) => b.on_engage_like_cpp(),
            Self::IccExtra(b) => b.on_engage_like_cpp(),
            Self::UlduarExtra(b) => b.on_engage_like_cpp(),
            Self::NaxxExtra(b) => b.on_engage_like_cpp(),
            Self::Voa(b) => b.on_engage_like_cpp(),
            Self::DungeonCore(b) => b.on_engage_like_cpp(),
            Self::FrozenToc5(b) => b.on_engage_like_cpp(),
        }
    }

    pub fn tick_like_cpp(&mut self, diff_ms: u32, hp_pct: u8) -> Vec<BossEncounterActionLikeCpp> {
        match self {
            Self::CoreRaid(b) => b.tick_like_cpp(diff_ms, hp_pct),
            Self::Tier2Raid(b) => b.tick_like_cpp(diff_ms, hp_pct),
            Self::IccUlduarWing(b) => {
                let mut out = b.on_health_pct_like_cpp(hp_pct);
                out.extend(b.tick_like_cpp(diff_ms));
                out
            }
            Self::NaxxToc(b) => b.tick_like_cpp(diff_ms, hp_pct),
            Self::IccExtra(b) => b.tick_like_cpp(diff_ms, hp_pct),
            Self::UlduarExtra(b) => b.tick_like_cpp(diff_ms, hp_pct),
            Self::NaxxExtra(b) => b.tick_like_cpp(diff_ms, hp_pct),
            Self::Voa(b) => b.tick_like_cpp(diff_ms),
            Self::DungeonCore(b) => {
                let mut out = b.on_health_pct_like_cpp(hp_pct);
                out.extend(b.tick_like_cpp(diff_ms));
                out
            }
            Self::FrozenToc5(b) => b.tick_like_cpp(diff_ms, hp_pct),
        }
    }

    pub fn on_death_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        match self {
            Self::CoreRaid(b) => b.on_death_like_cpp(),
            Self::Tier2Raid(b) => b.on_death_like_cpp(),
            Self::IccUlduarWing(b) => b.on_death_like_cpp(),
            Self::NaxxToc(b) => b.on_death_like_cpp(),
            Self::IccExtra(b) => b.on_death_like_cpp(),
            Self::UlduarExtra(b) => b.on_death_like_cpp(),
            Self::NaxxExtra(b) => b.on_death_like_cpp(),
            Self::Voa(b) => b.on_death_like_cpp(),
            Self::DungeonCore(b) => b.on_death_like_cpp(),
            Self::FrozenToc5(b) => b.on_death_like_cpp(),
        }
    }

    pub fn on_evade_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        match self {
            Self::CoreRaid(b) => b.on_evade_like_cpp(),
            Self::Tier2Raid(b) => b.on_evade_like_cpp(),
            Self::IccUlduarWing(b) => b.on_evade_like_cpp(),
            Self::NaxxToc(b) => b.on_evade_like_cpp(),
            Self::IccExtra(b) => b.on_evade_like_cpp(),
            Self::UlduarExtra(b) => b.on_evade_like_cpp(),
            Self::NaxxExtra(b) => b.on_evade_like_cpp(),
            Self::Voa(b) => b.on_evade_like_cpp(),
            Self::DungeonCore(b) => b.on_evade_like_cpp(),
            Self::FrozenToc5(b) => b.on_evade_like_cpp(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boss_encounters_frozen_toc5::*;
    use crate::instance_script::EncounterStateLikeCpp;
    use crate::*;

    fn has_spell(actions: &[BossEncounterActionLikeCpp], id: u32) -> bool {
        actions.iter().any(|a| {
            matches!(a, BossEncounterActionLikeCpp::CastSpell { spell_id, .. } if *spell_id == id)
        })
    }

    fn has_done(actions: &[BossEncounterActionLikeCpp]) -> bool {
        actions.iter().any(|a| {
            matches!(
                a,
                BossEncounterActionLikeCpp::SetInstanceBossState {
                    state: EncounterStateLikeCpp::Done,
                    ..
                }
            )
        })
    }

    #[test]
    fn unified_factory_resolves_every_module_and_frozen_toc5_mechanics_match_cpp() {
        // Resolve one representative from each of the 10 encounter modules.
        for npc in [
            NPC_THE_LICH_KING_LIKE_CPP,
            NPC_YOGG_SARON_LIKE_CPP,
            NPC_MIMIRON_LIKE_CPP,
            NPC_HEIGAN_LIKE_CPP,
            NPC_FESTERGUT_LIKE_CPP,
            NPC_HODIR_LIKE_CPP,
            NPC_ANUBREKHAN_LIKE_CPP,
            NPC_ARCHAVON_LIKE_CPP,
            NPC_INGVAR_LIKE_CPP,
            NPC_BRONJAHM_LIKE_CPP,
        ] {
            let mut enc = WotlkAnyBossEncounterLikeCpp::for_npc_entry_like_cpp(
                npc,
                RaidDifficultyLikeCpp::Heroic25,
            )
            .expect("boss should resolve");
            let (map_id, _) = enc.map_and_boss_id_like_cpp();
            assert!(map_id > 0);
            assert!(!enc.on_engage_like_cpp().is_empty());
            let _ = enc.tick_like_cpp(5_000, 80);
            assert!(has_done(&enc.on_death_like_cpp()));
        }
        assert!(
            WotlkAnyBossEncounterLikeCpp::for_npc_entry_like_cpp(
                999_999,
                RaidDifficultyLikeCpp::Normal10
            )
            .is_none()
        );

        // Frozen Halls & ToC5 mechanics spot checks.
        let mut bronj = WotlkFrozenToc5BossLikeCpp::for_npc_entry_like_cpp(
            NPC_BRONJAHM_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let _ = bronj.on_engage_like_cpp();
        assert!(has_spell(
            &bronj.tick_like_cpp(1_000, 29),
            SPELL_BRONJAHM_SOULSTORM_LIKE_CPP
        ));

        let mut garf = WotlkFrozenToc5BossLikeCpp::for_npc_entry_like_cpp(
            NPC_GARFROST_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let _ = garf.on_engage_like_cpp();
        assert!(has_spell(
            &garf.tick_like_cpp(1_000, 65),
            SPELL_GARFROST_FORGE_BLADE_LIKE_CPP
        ));
        assert!(has_spell(
            &garf.tick_like_cpp(1_000, 32),
            SPELL_GARFROST_FORGE_MACE_LIKE_CPP
        ));

        let mut ick = WotlkFrozenToc5BossLikeCpp::for_npc_entry_like_cpp(
            NPC_ICK_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = ick.on_engage_like_cpp();
        assert!(has_spell(
            &ick.tick_like_cpp(30_000, 80),
            SPELL_ICK_POISON_NOVA_LIKE_CPP
        ));
        assert!(has_spell(
            &ick.tick_like_cpp(30_000, 60),
            SPELL_ICK_PURSUIT_LIKE_CPP
        ));
        assert!(has_spell(
            &ick.tick_like_cpp(30_000, 40),
            SPELL_KRICK_EXPLOSIVE_BARRAGE_LIKE_CPP
        ));

        let mut hor = WotlkFrozenToc5BossLikeCpp::for_npc_entry_like_cpp(
            NPC_HOR_LICH_KING_ESCAPE_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let _ = hor.on_engage_like_cpp();
        for _ in 0..3 {
            assert!(!has_done(&hor.on_hor_ice_wall_broken_like_cpp()));
        }
        assert!(has_done(&hor.on_hor_ice_wall_broken_like_cpp()));

        let mut pale = WotlkFrozenToc5BossLikeCpp::for_npc_entry_like_cpp(
            NPC_CONFESSOR_PALETRESS_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let _ = pale.on_engage_like_cpp();
        assert!(has_spell(
            &pale.tick_like_cpp(1_000, 24),
            SPELL_PALETRESS_SHIELD_LIKE_CPP
        ));
        assert!(pale.is_paletress_shielded_like_cpp());
        pale.on_paletress_memory_died_like_cpp();
        assert!(!pale.is_paletress_shielded_like_cpp());

        let mut bk = WotlkFrozenToc5BossLikeCpp::for_npc_entry_like_cpp(
            NPC_THE_BLACK_KNIGHT_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let _ = bk.on_engage_like_cpp();
        assert!(has_spell(
            &bk.on_black_knight_phase_died_like_cpp(),
            SPELL_BK_ARMY_OF_DEAD_LIKE_CPP
        ));
        assert_eq!(bk.phase, 2);
        assert!(has_spell(
            &bk.on_black_knight_phase_died_like_cpp(),
            SPELL_BK_RES_LIKE_CPP
        ));
        assert_eq!(bk.phase, 3);
        assert!(has_spell(
            &bk.tick_like_cpp(4_000, 50),
            SPELL_BK_DEATH_BITE_H_LIKE_CPP
        ));
        assert!(has_done(&bk.on_black_knight_phase_died_like_cpp()));
    }
}
