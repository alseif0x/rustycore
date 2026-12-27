// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.64/P2.67/P2.70/P2.73 unified WotLK 3.4.3 boss encounter factory, lifecycle
//! dispatcher, and `InstanceScript` persistence bridge across all **119** concrete boss scripts
//! (54 raid bosses across 9/9 raids + 65 5-man bosses across 16/16 dungeons; 13 modules) (`L15` / `#48`).

use wow_core::ObjectGuid;
use wow_persistence::{InstanceLockPersistenceOutcomeLikeCpp, InstanceLockPersistencePortLikeCpp};

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, RaidDifficultyLikeCpp, WotlkBossEncounterLikeCpp,
};
use crate::boss_encounters_dungeons::WotlkDungeonBossEncounterLikeCpp;
use crate::boss_encounters_early_5man::WotlkEarly5ManBossLikeCpp;
use crate::boss_encounters_frozen_toc5::WotlkFrozenToc5BossLikeCpp;
use crate::boss_encounters_icc_extra::WotlkIccExtraBossLikeCpp;
use crate::boss_encounters_icc_ulduar::WotlkWingBossEncounterLikeCpp;
use crate::boss_encounters_late_5man::WotlkLate5ManBossLikeCpp;
use crate::boss_encounters_mid_5man::WotlkMid5ManBossLikeCpp;
use crate::boss_encounters_naxx_extra::WotlkNaxxExtraBossLikeCpp;
use crate::boss_encounters_naxx_toc::WotlkNaxxTocBossEncounterLikeCpp;
use crate::boss_encounters_ulduar_extra::WotlkUlduarExtraBossLikeCpp;
use crate::boss_encounters_ulduar_toc::WotlkTier2BossEncounterLikeCpp;
use crate::boss_encounters_voa::WotlkVoaBossLikeCpp;
use crate::instance_blueprints::{
    INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
};
use crate::instance_script::{
    EncounterStateLikeCpp, SetBossStateOutcomeLikeCpp, instance_script_set_boss_state_like_cpp,
};
use crate::instance_script_persistence::persist_instance_script_state_like_cpp;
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
    Early5Man(Box<WotlkEarly5ManBossLikeCpp>),
    Mid5Man(Box<WotlkMid5ManBossLikeCpp>),
    Late5Man(Box<WotlkLate5ManBossLikeCpp>),
}

impl WotlkAnyBossEncounterLikeCpp {
    /// Resolve and construct the concrete WotLK boss encounter state machine for `npc_entry`.
    #[must_use]
    pub fn for_npc_entry_like_cpp(
        npc_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        if let Some(b) =
            WotlkBossEncounterLikeCpp::for_creature_entry_like_cpp(npc_entry, difficulty)
        {
            return Some(Self::CoreRaid(Box::new(b)));
        }
        if let Some(b) =
            WotlkTier2BossEncounterLikeCpp::for_creature_entry_like_cpp(npc_entry, difficulty)
        {
            return Some(Self::Tier2Raid(Box::new(b)));
        }
        if let Some(b) = WotlkWingBossEncounterLikeCpp::for_creature_like_cpp(npc_entry, difficulty)
        {
            return Some(Self::IccUlduarWing(Box::new(b)));
        }
        if let Some(b) =
            WotlkNaxxTocBossEncounterLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty)
        {
            return Some(Self::NaxxToc(Box::new(b)));
        }
        if let Some(b) = WotlkIccExtraBossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty) {
            return Some(Self::IccExtra(Box::new(b)));
        }
        if let Some(b) = WotlkUlduarExtraBossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty)
        {
            return Some(Self::UlduarExtra(Box::new(b)));
        }
        if let Some(b) = WotlkNaxxExtraBossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty) {
            return Some(Self::NaxxExtra(Box::new(b)));
        }
        if let Some(b) = WotlkVoaBossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty) {
            return Some(Self::Voa(Box::new(b)));
        }
        if let Some(b) = WotlkDungeonBossEncounterLikeCpp::for_creature_like_cpp(
            npc_entry,
            difficulty.is_heroic(),
        ) {
            return Some(Self::DungeonCore(Box::new(b)));
        }
        if let Some(b) = WotlkFrozenToc5BossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty) {
            return Some(Self::FrozenToc5(Box::new(b)));
        }
        if let Some(b) = WotlkEarly5ManBossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty) {
            return Some(Self::Early5Man(Box::new(b)));
        }
        if let Some(b) = WotlkMid5ManBossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty) {
            return Some(Self::Mid5Man(Box::new(b)));
        }
        WotlkLate5ManBossLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty)
            .map(|b| Self::Late5Man(Box::new(b)))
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
                WotlkNaxxTocBossEncounterLikeCpp::FourHorsemen { .. } => (
                    INSTANCE_MAP_NAXXRAMAS_LIKE_CPP,
                    BOSS_ID_FOUR_HORSEMEN_LIKE_CPP,
                ),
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
            Self::Early5Man(b) => (b.map_id_like_cpp(), b.boss_id_like_cpp()),
            Self::Mid5Man(b) => (b.map_id_like_cpp(), b.boss_id_like_cpp()),
            Self::Late5Man(b) => (b.map_id_like_cpp(), b.boss_id_like_cpp()),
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
            Self::Early5Man(b) => b.on_engage_like_cpp(),
            Self::Mid5Man(b) => b.on_engage_like_cpp(),
            Self::Late5Man(b) => b.on_engage_like_cpp(),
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
            Self::Early5Man(b) => b.tick_like_cpp(diff_ms, hp_pct),
            Self::Mid5Man(b) => b.tick_like_cpp(diff_ms, hp_pct),
            Self::Late5Man(b) => b.tick_like_cpp(diff_ms, hp_pct),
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
            Self::Early5Man(b) => b.on_death_like_cpp(),
            Self::Mid5Man(b) => b.on_death_like_cpp(),
            Self::Late5Man(b) => b.on_death_like_cpp(),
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
            Self::Early5Man(b) => b.on_evade_like_cpp(),
            Self::Mid5Man(b) => b.on_evade_like_cpp(),
            Self::Late5Man(b) => b.on_evade_like_cpp(),
        }
    }
}

/// Summary of applying `SetInstanceBossState` actions emitted by a boss encounter hook.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BossStateTransitionSummaryLikeCpp {
    pub transitions: Vec<(u16, u32, SetBossStateOutcomeLikeCpp)>,
    /// Maps that newly transitioned a boss to `EncounterStateLikeCpp::Done` and need `SaveToDB`.
    pub maps_to_persist: Vec<u16>,
    /// Non-instance-state actions (`CastSpell`, `SummonCreature`, `Talk`, etc.) for the creature AI.
    pub remaining_actions: Vec<BossEncounterActionLikeCpp>,
    /// Tracked summon GUIDs drained on evade (`BossAI::_Reset`) or death (`BossAI::_JustDied`).
    pub summons_to_despawn: Vec<ObjectGuid>,
}

/// Apply all `SetInstanceBossState` actions in `actions` against `INSTANCE_SCRIPT_REGISTRY`
/// (short sync lock per call, no `.await`) and collect distinct `map_id`s that newly entered
/// `EncounterStateLikeCpp::Done`.
#[must_use]
pub fn apply_boss_encounter_state_actions_like_cpp(
    instance_id: u32,
    actions: Vec<BossEncounterActionLikeCpp>,
) -> BossStateTransitionSummaryLikeCpp {
    let mut summary = BossStateTransitionSummaryLikeCpp::default();
    for action in actions {
        match action {
            BossEncounterActionLikeCpp::SetInstanceBossState {
                map_id,
                boss_id,
                state,
            } => {
                if let Some(outcome) =
                    instance_script_set_boss_state_like_cpp(map_id, instance_id, boss_id, state)
                {
                    if outcome.transitioned
                        && state == EncounterStateLikeCpp::Done
                        && !summary.maps_to_persist.contains(&map_id)
                    {
                        summary.maps_to_persist.push(map_id);
                    }
                    summary.transitions.push((map_id, boss_id, outcome));
                }
            }
            other => summary.remaining_actions.push(other),
        }
    }
    summary
}

/// Apply boss encounter state transitions synchronously and persist each `InstanceScript` that
/// newly transitioned to `Done` via `InstanceLockPersistencePortLikeCpp` (ZERO lock held across
/// `.await`).
pub async fn apply_and_persist_boss_encounter_actions_like_cpp(
    instance_id: u32,
    entrance_world_safe_loc_id: u32,
    actions: Vec<BossEncounterActionLikeCpp>,
    port: &dyn InstanceLockPersistencePortLikeCpp,
) -> (
    BossStateTransitionSummaryLikeCpp,
    Vec<(u16, InstanceLockPersistenceOutcomeLikeCpp)>,
) {
    let summary = apply_boss_encounter_state_actions_like_cpp(instance_id, actions);
    let mut persist_results = Vec::with_capacity(summary.maps_to_persist.len());
    for &map_id in &summary.maps_to_persist {
        if let Some(outcome) = persist_instance_script_state_like_cpp(
            map_id,
            instance_id,
            entrance_world_safe_loc_id,
            port,
        )
        .await
        {
            persist_results.push((map_id, outcome));
        }
    }
    (summary, persist_results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boss_encounters_early_5man::*;
    use crate::boss_encounters_frozen_toc5::*;
    use crate::boss_encounters_late_5man::*;
    use crate::boss_encounters_mid_5man::*;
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
        // Resolve one representative from each of the 12 encounter modules.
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
            NPC_PRINCE_KELESETH_UK_LIKE_CPP,
            NPC_HERALD_VOLAZJ_LIKE_CPP,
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

    #[tokio::test]
    async fn early_5man_mechanics_and_done_persistence_bridge_match_cpp() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use wow_persistence::{
            InstanceLockPersistenceLoadOutcomeLikeCpp, InstanceLockPersistencePlanLikeCpp,
            PersistenceFutureLikeCpp,
        };

        struct CountingPort(AtomicUsize);
        impl InstanceLockPersistencePortLikeCpp for CountingPort {
            fn load_all_like_cpp<'a>(
                &'a self,
            ) -> PersistenceFutureLikeCpp<'a, InstanceLockPersistenceLoadOutcomeLikeCpp>
            {
                Box::pin(async {
                    InstanceLockPersistenceLoadOutcomeLikeCpp::Loaded {
                        shared_rows: Vec::new(),
                        character_rows: Vec::new(),
                    }
                })
            }
            fn commit_plan_like_cpp<'a>(
                &'a self,
                _plan: InstanceLockPersistencePlanLikeCpp,
            ) -> PersistenceFutureLikeCpp<'a, InstanceLockPersistenceOutcomeLikeCpp> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { InstanceLockPersistenceOutcomeLikeCpp::Committed })
            }
        }

        // Telestra Heroic splits twice (<65% and <35%); Normal splits once (<50%).
        let mut tel_n = WotlkEarly5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_MAGUS_TELESTRA_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = tel_n.on_engage_like_cpp();
        assert!(!tel_n.tick_like_cpp(1_000, 60).iter().any(|a| matches!(
            a,
            BossEncounterActionLikeCpp::CastSpell {
                spell_id: SPELL_TELESTRA_SUMMON_CLONES_LIKE_CPP,
                ..
            }
        )));
        assert!(has_spell(
            &tel_n.tick_like_cpp(1_000, 49),
            SPELL_TELESTRA_SUMMON_CLONES_LIKE_CPP
        ));
        assert!(tel_n.is_shielded_or_split_like_cpp());
        assert!(has_spell(
            &tel_n.on_telestra_clones_cleared_like_cpp(),
            SPELL_TELESTRA_SPAWN_BACK_IN_LIKE_CPP
        ));
        assert!(!tel_n.is_shielded_or_split_like_cpp());

        let mut tel_h = WotlkEarly5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_MAGUS_TELESTRA_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let _ = tel_h.on_engage_like_cpp();
        assert!(has_spell(
            &tel_h.tick_like_cpp(1_000, 64),
            SPELL_TELESTRA_SUMMON_CLONES_LIKE_CPP
        ));
        let _ = tel_h.on_telestra_clones_cleared_like_cpp();
        assert!(has_spell(
            &tel_h.tick_like_cpp(1_000, 34),
            SPELL_TELESTRA_SUMMON_CLONES_LIKE_CPP
        ));

        // Skadi dismounts after 3 harpoon hits.
        let mut skadi = WotlkEarly5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_SKADI_THE_RUTHLESS_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let _ = skadi.on_engage_like_cpp();
        assert!(skadi.on_skadi_harpoon_hit_like_cpp().is_empty());
        assert!(skadi.on_skadi_harpoon_hit_like_cpp().is_empty());
        assert!(!skadi.on_skadi_harpoon_hit_like_cpp().is_empty());
        assert_eq!(skadi.phase, 2);
        assert!(has_spell(
            &skadi.tick_like_cpp(8_000, 80),
            SPELL_SKADI_CRUSH_LIKE_CPP
        ));

        // Every other early 5-man boss resolves via the unified factory and triggers key mechanics.
        for npc in [
            NPC_SKARVALD_LIKE_CPP,
            NPC_DALRONN_LIKE_CPP,
            NPC_SVALA_SORROWGRAVE_LIKE_CPP,
            NPC_GORTOK_PALEHOOF_LIKE_CPP,
            NPC_COMMANDER_STOUTBEARD_LIKE_CPP,
            NPC_COMMANDER_KOLURG_LIKE_CPP,
            NPC_ANOMALUS_LIKE_CPP,
            NPC_ORMOROK_LIKE_CPP,
            NPC_KRIKTHIR_LIKE_CPP,
            NPC_HADRONOX_LIKE_CPP,
        ] {
            assert!(
                WotlkAnyBossEncounterLikeCpp::for_npc_entry_like_cpp(
                    npc,
                    RaidDifficultyLikeCpp::Heroic10,
                )
                .is_some()
            );
        }
        let mut anom = WotlkEarly5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_ANOMALUS_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let _ = anom.on_engage_like_cpp();
        assert!(has_spell(
            &anom.tick_like_cpp(1_000, 49),
            SPELL_ANOMALUS_RIFT_SHIELD_LIKE_CPP
        ));
        assert!(anom.is_shielded_or_split_like_cpp());
        anom.on_anomalus_rift_destroyed_like_cpp();
        assert!(!anom.is_shielded_or_split_like_cpp());
        let mut skar = WotlkEarly5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_SKARVALD_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = skar.on_engage_like_cpp();
        assert!(has_spell(
            &skar.on_skarvald_partner_died_like_cpp(true),
            SPELL_SKARVALD_SUMMON_GHOST_LIKE_CPP
        ));
        assert!(skar.on_skarvald_partner_died_like_cpp(false).is_empty());

        // Persistence bridge: InProgress does NOT persist; Done persists once; duplicate Done is a no-op.
        let map_id = INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP;
        let instance_id = 57_491;
        instance_script_clear_like_cpp(map_id, instance_id);
        assert!(instance_script_register_for_map_like_cpp(
            map_id,
            instance_id
        ));
        let port = CountingPort(AtomicUsize::new(0));
        let mut kele = WotlkAnyBossEncounterLikeCpp::for_npc_entry_like_cpp(
            NPC_PRINCE_KELESETH_UK_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();

        let engage_actions = kele.on_engage_like_cpp();
        let (s1, p1) = apply_and_persist_boss_encounter_actions_like_cpp(
            instance_id,
            0,
            engage_actions,
            &port,
        )
        .await;
        assert!(s1.maps_to_persist.is_empty() && p1.is_empty() && !s1.remaining_actions.is_empty());
        assert_eq!(port.0.load(Ordering::SeqCst), 0);

        let death_actions = kele.on_death_like_cpp();
        let (s2, p2) = apply_and_persist_boss_encounter_actions_like_cpp(
            instance_id,
            0,
            death_actions.clone(),
            &port,
        )
        .await;
        assert_eq!(s2.maps_to_persist, vec![map_id]);
        assert_eq!(p2.len(), 1);
        assert_eq!(port.0.load(Ordering::SeqCst), 1);

        let (s3, p3) =
            apply_and_persist_boss_encounter_actions_like_cpp(instance_id, 0, death_actions, &port)
                .await;
        assert!(s3.maps_to_persist.is_empty() && p3.is_empty());
        assert_eq!(port.0.load(Ordering::SeqCst), 1);
        instance_script_clear_like_cpp(map_id, instance_id);
    }

    #[test]
    fn mid_5man_all_17_bosses_resolve_and_key_phases_match_cpp() {
        for npc in [
            NPC_ELDER_NADOX_LIKE_CPP,
            NPC_PRINCE_TALDARAM_AK_LIKE_CPP,
            NPC_JEDOGA_SHADOWSEEKER_LIKE_CPP,
            NPC_AMANITAR_LIKE_CPP,
            NPC_HERALD_VOLAZJ_LIKE_CPP,
            NPC_DRAKOS_LIKE_CPP,
            NPC_VAROS_LIKE_CPP,
            NPC_UROM_LIKE_CPP,
            NPC_EREGOS_LIKE_CPP,
            NPC_TROLLGORE_LIKE_CPP,
            NPC_NOVOS_LIKE_CPP,
            NPC_KING_DRED_LIKE_CPP,
            NPC_THARON_JA_LIKE_CPP,
            NPC_MEATHOOK_LIKE_CPP,
            NPC_SALRAMM_LIKE_CPP,
            NPC_CHRONO_LORD_EPOCH_LIKE_CPP,
            NPC_INFINITE_CORRUPTOR_LIKE_CPP,
        ] {
            let mut enc = WotlkAnyBossEncounterLikeCpp::for_npc_entry_like_cpp(
                npc,
                RaidDifficultyLikeCpp::Heroic10,
            )
            .expect("mid 5-man boss should resolve");
            assert!(!enc.on_engage_like_cpp().is_empty());
            assert!(has_done(&enc.on_death_like_cpp()));
        }

        // Volazj Insanity at <66% and <33%.
        let mut vol = WotlkMid5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_HERALD_VOLAZJ_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let _ = vol.on_engage_like_cpp();
        assert!(has_spell(
            &vol.tick_like_cpp(1_000, 65),
            SPELL_VOLAZJ_INSANITY_LIKE_CPP
        ));
        assert!(has_spell(
            &vol.tick_like_cpp(1_000, 32),
            SPELL_VOLAZJ_INSANITY_LIKE_CPP
        ));

        // Eregos Planar Shift at <60% and <20%.
        let mut ere = WotlkMid5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_EREGOS_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let _ = ere.on_engage_like_cpp();
        assert!(has_spell(
            &ere.tick_like_cpp(1_000, 59),
            SPELL_EREGOS_PLANAR_SHIFT_LIKE_CPP
        ));
        assert!(ere.is_shielded_like_cpp());
        ere.on_eregos_planar_shift_ended_like_cpp();
        assert!(has_spell(
            &ere.tick_like_cpp(1_000, 19),
            SPELL_EREGOS_PLANAR_SHIFT_LIKE_CPP
        ));

        // Novos drops Arcane Field after 4 Crystal Handlers die.
        let mut nov = WotlkMid5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_NOVOS_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        assert!(has_spell(
            &nov.on_engage_like_cpp(),
            SPELL_NOVOS_ARCANE_FIELD_LIKE_CPP
        ));
        assert!(nov.is_shielded_like_cpp());
        for _ in 0..3 {
            assert!(nov.on_novos_crystal_handler_died_like_cpp().is_empty());
        }
        assert!(!nov.on_novos_crystal_handler_died_like_cpp().is_empty());
        assert!(!nov.is_shielded_like_cpp());
        assert_eq!(nov.phase, 2);

        // Tharon'ja alternates Skeleton <-> Flesh phases every 20s.
        let mut tha = WotlkMid5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_THARON_JA_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = tha.on_engage_like_cpp();
        assert!(has_spell(
            &tha.tick_like_cpp(20_000, 80),
            SPELL_THARON_DECAY_FLESH_LIKE_CPP
        ));
        assert_eq!(tha.phase, 2);
        assert!(has_spell(
            &tha.tick_like_cpp(20_000, 50),
            SPELL_THARON_RETURN_FLESH_LIKE_CPP
        ));
        assert_eq!(tha.phase, 1);
    }

    #[test]
    fn late_5man_all_20_bosses_resolve_and_key_phases_match_cpp() {
        for (npc, expect_done_on_death) in [
            (NPC_SLAD_RAN_LIKE_CPP, true),
            (NPC_DRAKKARI_COLOSSUS_LIKE_CPP, true),
            (NPC_MOORABI_LIKE_CPP, true),
            (NPC_GAL_DARAH_LIKE_CPP, true),
            (NPC_ECK_THE_FEROCIOUS_LIKE_CPP, true),
            (NPC_MORAGG_LIKE_CPP, true),
            (NPC_EREKEM_LIKE_CPP, true),
            (NPC_ICHORON_LIKE_CPP, true),
            (NPC_LAVANTHOR_LIKE_CPP, true),
            (NPC_XEVOZZ_LIKE_CPP, true),
            (NPC_ZURAMAT_LIKE_CPP, true),
            (NPC_CYANIGOSA_LIKE_CPP, true),
            (NPC_KRYSTALLUS_LIKE_CPP, true),
            (NPC_MAIDEN_OF_GRIEF_LIKE_CPP, true),
            (NPC_HOS_BRANN_TRIBUNAL_LIKE_CPP, false),
            (NPC_SJONNIR_LIKE_CPP, true),
            (NPC_GENERAL_BJARNGRIM_LIKE_CPP, true),
            (NPC_VOLKHAN_LIKE_CPP, true),
            (NPC_IONAR_LIKE_CPP, true),
            (NPC_LOKEN_LIKE_CPP, true),
        ] {
            let mut enc = WotlkAnyBossEncounterLikeCpp::for_npc_entry_like_cpp(
                npc,
                RaidDifficultyLikeCpp::Heroic10,
            )
            .expect("late 5-man boss should resolve");
            assert!(!enc.on_engage_like_cpp().is_empty());
            assert_eq!(has_done(&enc.on_death_like_cpp()), expect_done_on_death);
        }

        // Tribunal of Ages completes via Brann's survival completion hook (`halls_of_stone.cpp:556`).
        let mut trib = WotlkLate5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_HOS_BRANN_TRIBUNAL_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = trib.on_engage_like_cpp();
        let done = trib.on_tribunal_completed_like_cpp();
        assert!(has_spell(&done, SPELL_TRIBUNAL_REWARD_ACHIEVEMENT_LIKE_CPP));
        assert!(has_done(&done));

        // Violet Hold blueprint exposes all 9 boss slots (`violet_hold.h:28`, `EncounterCount = 3 + 6`).
        let vh_map = INSTANCE_MAP_VIOLET_HOLD_LIKE_CPP;
        let vh_inst = 57_492;
        instance_script_clear_like_cpp(vh_map, vh_inst);
        assert!(instance_script_register_for_map_like_cpp(vh_map, vh_inst));
        let mut zur = WotlkAnyBossEncounterLikeCpp::for_npc_entry_like_cpp(
            NPC_ZURAMAT_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let summary = apply_boss_encounter_state_actions_like_cpp(vh_inst, zur.on_death_like_cpp());
        assert_eq!(summary.maps_to_persist, vec![vh_map]);
        instance_script_clear_like_cpp(vh_map, vh_inst);

        // Drakkari Colossus splits at <50% and merges back via hook; <5% splits again.
        let mut col = WotlkLate5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_DRAKKARI_COLOSSUS_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = col.on_engage_like_cpp();
        assert!(has_spell(
            &col.tick_like_cpp(1_000, 49),
            SPELL_COLOSSUS_EMERGE_LIKE_CPP
        ));
        assert!(col.is_shielded_like_cpp());
        assert!(has_spell(
            &col.on_drakkari_elemental_merged_like_cpp(),
            SPELL_COLOSSUS_MERGE_LIKE_CPP
        ));
        assert!(!col.is_shielded_like_cpp());

        // Ichoron frenzy is suppressed while Drained (`boss_ichoron.cpp:189`).
        let mut ich = WotlkLate5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_ICHORON_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = ich.on_engage_like_cpp();
        assert!(has_spell(
            &ich.on_ichoron_bubble_broken_like_cpp(),
            SPELL_ICHORON_DRAINED_LIKE_CPP
        ));
        assert!(!has_spell(
            &ich.tick_like_cpp(1_000, 20),
            SPELL_ICHORON_FRENZY_LIKE_CPP
        ));
        let _ = ich.on_ichoron_reformed_like_cpp();
        assert!(has_spell(
            &ich.tick_like_cpp(1_000, 20),
            SPELL_ICHORON_FRENZY_LIKE_CPP
        ));

        // Cyanigosa Mana Destruction is heroic-only (`boss_cyanigosa.cpp:105`).
        let mut cya_n = WotlkLate5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_CYANIGOSA_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = cya_n.on_engage_like_cpp();
        assert!(!has_spell(
            &cya_n.tick_like_cpp(30_000, 90),
            SPELL_CYANIGOSA_MANA_DESTRUCTION_LIKE_CPP
        ));

        // Krystallus schedules Shatter 10s after Ground Slam.
        let mut kry = WotlkLate5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_KRYSTALLUS_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = kry.on_engage_like_cpp();
        assert!(has_spell(
            &kry.tick_like_cpp(16_000, 90),
            SPELL_KRYSTALLUS_GROUND_SLAM_LIKE_CPP
        ));
        assert!(has_spell(
            &kry.tick_like_cpp(10_000, 80),
            SPELL_KRYSTALLUS_SHATTER_LIKE_CPP
        ));

        // Volkhan tempers at 80/60/40% and shatters below 25% after 3 cycles.
        let mut vol = WotlkLate5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_VOLKHAN_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = vol.on_engage_like_cpp();
        assert!(has_spell(
            &vol.tick_like_cpp(1_000, 24),
            SPELL_VOLKHAN_SHATTERING_STOMP_LIKE_CPP
        ));

        // General Bjarngrim rotates Battle (1) -> Defensive (2) -> Berserker (3) every 20s.
        let mut bja = WotlkLate5ManBossLikeCpp::for_npc_entry_like_cpp(
            NPC_GENERAL_BJARNGRIM_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        )
        .unwrap();
        let _ = bja.on_engage_like_cpp();
        assert!(has_spell(
            &bja.tick_like_cpp(20_000, 90),
            SPELL_BJARNGRIM_DEFENSIVE_STANCE_LIKE_CPP
        ));
        assert_eq!(bja.phase, 2);
        assert!(has_spell(
            &bja.tick_like_cpp(20_000, 80),
            SPELL_BJARNGRIM_BERSERKER_STANCE_LIKE_CPP
        ));
        assert_eq!(bja.phase, 3);
    }
}
