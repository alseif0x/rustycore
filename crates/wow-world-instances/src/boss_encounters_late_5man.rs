// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.73 concrete WotLK 3.4.3 5-man dungeon boss encounter scripts completing the
//! final 4 WotLK 5-man dungeons (`L15` / `#48`, verified against `woltk-trinity-legacy`):
//! - Gundrak (`604`, 5/5): Slad'ran, Drakkari Colossus, Moorabi, Gal'darah, Eck the Ferocious
//! - The Violet Hold (`608`, 7/7): Moragg, Erekem, Ichoron, Lavanthor, Xevozz, Zuramat, Cyanigosa
//! - Halls of Stone (`599`, 4/4): Krystallus, Maiden of Grief, Tribunal of Ages (Brann), Sjonnir
//! - Halls of Lightning (`602`, 4/4): General Bjarngrim, Volkhan, Ionar, Loken

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
};
use crate::instance_blueprints_more::{
    INSTANCE_MAP_GUNDRAK_LIKE_CPP, INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP,
    INSTANCE_MAP_HALLS_OF_STONE_LIKE_CPP, INSTANCE_MAP_VIOLET_HOLD_LIKE_CPP,
};
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 NPC Entries & Instance Boss Indices ────────────────

pub const NPC_SLAD_RAN_LIKE_CPP: u32 = 29_304;
pub const BOSS_ID_SLAD_RAN_LIKE_CPP: u32 = 0;

pub const NPC_DRAKKARI_COLOSSUS_LIKE_CPP: u32 = 29_307;
pub const BOSS_ID_DRAKKARI_COLOSSUS_LIKE_CPP: u32 = 1;

pub const NPC_MOORABI_LIKE_CPP: u32 = 29_305;
pub const BOSS_ID_MOORABI_LIKE_CPP: u32 = 2;

pub const NPC_GAL_DARAH_LIKE_CPP: u32 = 29_306;
pub const BOSS_ID_GAL_DARAH_LIKE_CPP: u32 = 3;

pub const NPC_ECK_THE_FEROCIOUS_LIKE_CPP: u32 = 29_932;
pub const BOSS_ID_ECK_THE_FEROCIOUS_LIKE_CPP: u32 = 4;

pub const NPC_CYANIGOSA_LIKE_CPP: u32 = 31_134;
pub const BOSS_ID_CYANIGOSA_LIKE_CPP: u32 = 2;

pub const NPC_MORAGG_LIKE_CPP: u32 = 29_316;
pub const BOSS_ID_MORAGG_LIKE_CPP: u32 = 3;

pub const NPC_EREKEM_LIKE_CPP: u32 = 29_315;
pub const BOSS_ID_EREKEM_LIKE_CPP: u32 = 4;

pub const NPC_ICHORON_LIKE_CPP: u32 = 29_313;
pub const BOSS_ID_ICHORON_LIKE_CPP: u32 = 5;

pub const NPC_LAVANTHOR_LIKE_CPP: u32 = 29_312;
pub const BOSS_ID_LAVANTHOR_LIKE_CPP: u32 = 6;

pub const NPC_XEVOZZ_LIKE_CPP: u32 = 29_266;
pub const BOSS_ID_XEVOZZ_LIKE_CPP: u32 = 7;

pub const NPC_ZURAMAT_LIKE_CPP: u32 = 29_314;
pub const BOSS_ID_ZURAMAT_LIKE_CPP: u32 = 8;

pub const NPC_KRYSTALLUS_LIKE_CPP: u32 = 27_977;
pub const BOSS_ID_KRYSTALLUS_LIKE_CPP: u32 = 0;

pub const NPC_MAIDEN_OF_GRIEF_LIKE_CPP: u32 = 27_975;
pub const BOSS_ID_MAIDEN_OF_GRIEF_LIKE_CPP: u32 = 1;

/// Brann Bronzebeard event controller in Halls of Stone (`halls_of_stone.h:57`).
pub const NPC_HOS_BRANN_TRIBUNAL_LIKE_CPP: u32 = 28_070;
pub const BOSS_ID_TRIBUNAL_OF_AGES_LIKE_CPP: u32 = 2;

pub const NPC_SJONNIR_LIKE_CPP: u32 = 27_978;
pub const BOSS_ID_SJONNIR_LIKE_CPP: u32 = 3;

pub const NPC_GENERAL_BJARNGRIM_LIKE_CPP: u32 = 28_586;
pub const BOSS_ID_GENERAL_BJARNGRIM_LIKE_CPP: u32 = 0;

pub const NPC_VOLKHAN_LIKE_CPP: u32 = 28_587;
pub const BOSS_ID_VOLKHAN_LIKE_CPP: u32 = 1;

pub const NPC_IONAR_LIKE_CPP: u32 = 28_546;
pub const BOSS_ID_IONAR_LIKE_CPP: u32 = 2;

pub const NPC_LOKEN_LIKE_CPP: u32 = 28_923;
pub const BOSS_ID_LOKEN_LIKE_CPP: u32 = 3;

// ── Verified C++ 3.4.3 Spell IDs ─────────────────────────────────────────────

pub(crate) const SPELL_SLAD_RAN_POISON_NOVA_LIKE_CPP: u32 = 55_081;
pub(crate) const SPELL_SLAD_RAN_POWERFUL_BITE_LIKE_CPP: u32 = 48_287;
pub(crate) const SPELL_SLAD_RAN_VENOM_BOLT_LIKE_CPP: u32 = 54_970;
pub(crate) const SPELL_SLAD_RAN_SUMMON_SNAKES_LIKE_CPP: u32 = 55_060;
pub(crate) const SPELL_SLAD_RAN_SUMMON_CONSTRICTORS_LIKE_CPP: u32 = 54_969;

pub(crate) const SPELL_COLOSSUS_MORTAL_STRIKES_LIKE_CPP: u32 = 54_715;
pub(crate) const SPELL_COLOSSUS_MORTAL_STRIKES_H_LIKE_CPP: u32 = 59_454;
pub(crate) const SPELL_COLOSSUS_MIGHTY_BLOW_LIKE_CPP: u32 = 54_719;
pub(crate) const SPELL_COLOSSUS_EMERGE_LIKE_CPP: u32 = 54_850;
pub(crate) const SPELL_COLOSSUS_FREEZE_ANIM_LIKE_CPP: u32 = 16_245;
pub(crate) const SPELL_COLOSSUS_MERGE_LIKE_CPP: u32 = 54_878;
pub(crate) const SPELL_COLOSSUS_SURGE_LIKE_CPP: u32 = 54_801;
pub(crate) const SPELL_COLOSSUS_MOJO_PUDDLE_LIKE_CPP: u32 = 55_627;
pub(crate) const SPELL_COLOSSUS_MOJO_WAVE_LIKE_CPP: u32 = 55_626;

pub(crate) const SPELL_MOORABI_MOJO_FRENZY_LIKE_CPP: u32 = 55_163;
pub(crate) const SPELL_MOORABI_GROUND_TREMOR_LIKE_CPP: u32 = 55_142;
pub(crate) const SPELL_MOORABI_QUAKE_LIKE_CPP: u32 = 55_101;
pub(crate) const SPELL_MOORABI_NUMBING_SHOUT_LIKE_CPP: u32 = 55_106;
pub(crate) const SPELL_MOORABI_NUMBING_ROAR_LIKE_CPP: u32 = 55_100;
pub(crate) const SPELL_MOORABI_DETERMINED_STAB_LIKE_CPP: u32 = 55_104;
pub(crate) const SPELL_MOORABI_DETERMINED_GORE_LIKE_CPP: u32 = 55_102;
pub(crate) const SPELL_MOORABI_TRANSFORMATION_LIKE_CPP: u32 = 55_098;

pub(crate) const SPELL_GAL_DARAH_STAMPEDE_LIKE_CPP: u32 = 55_218;
pub(crate) const SPELL_GAL_DARAH_WHIRLING_SLASH_LIKE_CPP: u32 = 55_250;
pub(crate) const SPELL_GAL_DARAH_STOMP_LIKE_CPP: u32 = 55_292;
pub(crate) const SPELL_GAL_DARAH_IMPALING_CHARGE_LIKE_CPP: u32 = 54_956;
pub(crate) const SPELL_GAL_DARAH_ENRAGE_LIKE_CPP: u32 = 55_285;
pub(crate) const SPELL_GAL_DARAH_PUNCTURE_LIKE_CPP: u32 = 55_276;
pub(crate) const SPELL_GAL_DARAH_PUNCTURE_H_LIKE_CPP: u32 = 59_826;
pub(crate) const SPELL_GAL_DARAH_TRANSFORM_RHINO_LIKE_CPP: u32 = 55_297;
pub(crate) const SPELL_GAL_DARAH_TRANSFORM_BACK_LIKE_CPP: u32 = 55_299;

pub(crate) const SPELL_ECK_BITE_LIKE_CPP: u32 = 55_813;
pub(crate) const SPELL_ECK_SPIT_LIKE_CPP: u32 = 55_814;
pub(crate) const SPELL_ECK_SPRING_1_LIKE_CPP: u32 = 55_815;
pub(crate) const SPELL_ECK_BERSERK_LIKE_CPP: u32 = 55_816;

pub(crate) const SPELL_MORAGG_RAY_OF_PAIN_LIKE_CPP: u32 = 54_438;
pub(crate) const SPELL_MORAGG_RAY_OF_PAIN_H_LIKE_CPP: u32 = 59_523;
pub(crate) const SPELL_MORAGG_RAY_OF_SUFFERING_LIKE_CPP: u32 = 54_442;
pub(crate) const SPELL_MORAGG_RAY_OF_SUFFERING_H_LIKE_CPP: u32 = 59_524;
pub(crate) const SPELL_MORAGG_OPTIC_LINK_LIKE_CPP: u32 = 54_396;
pub(crate) const SPELL_MORAGG_CORROSIVE_SALIVA_LIKE_CPP: u32 = 54_527;

pub(crate) const SPELL_EREKEM_EARTH_SHIELD_LIKE_CPP: u32 = 54_479;
pub(crate) const SPELL_EREKEM_BLOODLUST_LIKE_CPP: u32 = 54_516;
pub(crate) const SPELL_EREKEM_LIGHTNING_BOLT_LIKE_CPP: u32 = 53_044;
pub(crate) const SPELL_EREKEM_CHAIN_HEAL_LIKE_CPP: u32 = 54_481;
pub(crate) const SPELL_EREKEM_EARTH_SHOCK_LIKE_CPP: u32 = 54_511;
pub(crate) const SPELL_EREKEM_WINDFURY_LIKE_CPP: u32 = 54_493;

pub(crate) const SPELL_ICHORON_THREAT_PROC_LIKE_CPP: u32 = 61_732;
pub(crate) const SPELL_ICHORON_PROTECTIVE_BUBBLE_LIKE_CPP: u32 = 54_306;
pub(crate) const SPELL_ICHORON_WATER_BLAST_LIKE_CPP: u32 = 54_237;
pub(crate) const SPELL_ICHORON_WATER_BOLT_VOLLEY_LIKE_CPP: u32 = 54_241;
pub(crate) const SPELL_ICHORON_BURST_LIKE_CPP: u32 = 54_379;
pub(crate) const SPELL_ICHORON_DRAINED_LIKE_CPP: u32 = 59_820;
pub(crate) const SPELL_ICHORON_FRENZY_LIKE_CPP: u32 = 54_312;

pub(crate) const SPELL_LAVANTHOR_FIREBOLT_LIKE_CPP: u32 = 54_235;
pub(crate) const SPELL_LAVANTHOR_FLAME_BREATH_LIKE_CPP: u32 = 54_282;
pub(crate) const SPELL_LAVANTHOR_LAVA_BURN_LIKE_CPP: u32 = 54_249;
pub(crate) const SPELL_LAVANTHOR_CAUTERIZING_FLAMES_LIKE_CPP: u32 = 59_466;

pub(crate) const SPELL_XEVOZZ_ARCANE_BARRAGE_VOLLEY_LIKE_CPP: u32 = 54_202;
pub(crate) const SPELL_XEVOZZ_ARCANE_BUFFET_LIKE_CPP: u32 = 54_226;
pub(crate) const SPELL_XEVOZZ_SUMMON_SPHERES_LIKE_CPP: [u32; 3] = [54_102, 54_137, 54_138];

pub(crate) const SPELL_ZURAMAT_SUMMON_VOID_SENTRY_LIKE_CPP: u32 = 54_369;
pub(crate) const SPELL_ZURAMAT_VOID_SHIFT_LIKE_CPP: u32 = 54_361;
pub(crate) const SPELL_ZURAMAT_SHROUD_OF_DARKNESS_LIKE_CPP: u32 = 54_524;

pub(crate) const SPELL_CYANIGOSA_ARCANE_VACUUM_LIKE_CPP: u32 = 58_694;
pub(crate) const SPELL_CYANIGOSA_BLIZZARD_LIKE_CPP: u32 = 58_693;
pub(crate) const SPELL_CYANIGOSA_TAIL_SWEEP_LIKE_CPP: u32 = 58_690;
pub(crate) const SPELL_CYANIGOSA_UNCONTROLLABLE_ENERGY_LIKE_CPP: u32 = 58_688;
pub(crate) const SPELL_CYANIGOSA_MANA_DESTRUCTION_LIKE_CPP: u32 = 59_374;

pub(crate) const SPELL_KRYSTALLUS_BOULDER_TOSS_LIKE_CPP: u32 = 50_843;
pub(crate) const SPELL_KRYSTALLUS_GROUND_SLAM_LIKE_CPP: u32 = 50_827;
pub(crate) const SPELL_KRYSTALLUS_SHATTER_LIKE_CPP: u32 = 50_810;
pub(crate) const SPELL_KRYSTALLUS_STOMP_LIKE_CPP: u32 = 48_131;
pub(crate) const SPELL_KRYSTALLUS_GROUND_SPIKE_LIKE_CPP: u32 = 59_750;

pub(crate) const SPELL_MAIDEN_STORM_OF_GRIEF_LIKE_CPP: u32 = 50_752;
pub(crate) const SPELL_MAIDEN_STORM_OF_GRIEF_H_LIKE_CPP: u32 = 59_772;
pub(crate) const SPELL_MAIDEN_SHOCK_OF_SORROW_LIKE_CPP: u32 = 50_760;
pub(crate) const SPELL_MAIDEN_SHOCK_OF_SORROW_H_LIKE_CPP: u32 = 59_726;
pub(crate) const SPELL_MAIDEN_PILLAR_OF_WOE_LIKE_CPP: u32 = 50_761;
pub(crate) const SPELL_MAIDEN_PILLAR_OF_WOE_H_LIKE_CPP: u32 = 59_727;
pub(crate) const SPELL_MAIDEN_PARTING_SORROW_LIKE_CPP: u32 = 59_723;

pub(crate) const SPELL_TRIBUNAL_GLARE_LIKE_CPP: u32 = 50_988;
pub(crate) const SPELL_TRIBUNAL_DARK_MATTER_LIKE_CPP: u32 = 51_012;
pub(crate) const SPELL_TRIBUNAL_SEARING_GAZE_LIKE_CPP: u32 = 51_136;
pub(crate) const SPELL_TRIBUNAL_REWARD_ACHIEVEMENT_LIKE_CPP: u32 = 59_046;

pub(crate) const SPELL_SJONNIR_SUMMON_IRON_DWARF_LIKE_CPP: u32 = 50_789;
pub(crate) const SPELL_SJONNIR_SUMMON_TROGG_LIKE_CPP: u32 = 50_792;
pub(crate) const SPELL_SJONNIR_SUMMON_TROGG_H_LIKE_CPP: u32 = 59_859;
pub(crate) const SPELL_SJONNIR_SUMMON_OOZE_LIKE_CPP: u32 = 50_801;
pub(crate) const SPELL_SJONNIR_SUMMON_OOZE_H_LIKE_CPP: u32 = 59_858;
pub(crate) const SPELL_SJONNIR_SUMMON_EARTHEN_LIKE_CPP: u32 = 50_824;
pub(crate) const SPELL_SJONNIR_CHAIN_LIGHTNING_LIKE_CPP: u32 = 50_830;
pub(crate) const SPELL_SJONNIR_CHAIN_LIGHTNING_H_LIKE_CPP: u32 = 59_844;
pub(crate) const SPELL_SJONNIR_STATIC_CHARGE_LIKE_CPP: u32 = 50_834;
/// Matches literal C++ 3.4.3 `boss_sjonnir.cpp:60-61` (`59861` on both heroic defines).
pub(crate) const SPELL_SJONNIR_STATIC_CHARGE_H_LIKE_CPP: u32 = 59_861;
pub(crate) const SPELL_SJONNIR_LIGHTNING_RING_1_LIKE_CPP: u32 = 50_840;
pub(crate) const SPELL_SJONNIR_LIGHTNING_RING_1_H_LIKE_CPP: u32 = 59_848;
pub(crate) const SPELL_SJONNIR_LIGHTNING_RING_2_LIKE_CPP: u32 = 51_849;
pub(crate) const SPELL_SJONNIR_LIGHTNING_RING_2_H_LIKE_CPP: u32 = 59_861;
pub(crate) const SPELL_SJONNIR_LIGHTNING_SHIELD_LIKE_CPP: u32 = 50_831;
pub(crate) const SPELL_SJONNIR_LIGHTNING_SHIELD_H_LIKE_CPP: u32 = 59_845;
pub(crate) const SPELL_SJONNIR_FRENZY_LIKE_CPP: u32 = 28_747;

pub(crate) const SPELL_BJARNGRIM_STANCE_COOLDOWN_LIKE_CPP: u32 = 41_102;
pub(crate) const SPELL_BJARNGRIM_BATTLE_STANCE_LIKE_CPP: u32 = 53_792;
pub(crate) const SPELL_BJARNGRIM_BATTLE_AURA_LIKE_CPP: u32 = 41_106;
pub(crate) const SPELL_BJARNGRIM_DEFENSIVE_STANCE_LIKE_CPP: u32 = 53_790;
pub(crate) const SPELL_BJARNGRIM_DEFENSIVE_AURA_LIKE_CPP: u32 = 41_105;
pub(crate) const SPELL_BJARNGRIM_BERSERKER_STANCE_LIKE_CPP: u32 = 53_791;
pub(crate) const SPELL_BJARNGRIM_BERSERKER_AURA_LIKE_CPP: u32 = 41_107;
pub(crate) const SPELL_BJARNGRIM_MORTAL_STRIKE_LIKE_CPP: u32 = 16_856;
pub(crate) const SPELL_BJARNGRIM_SLAM_LIKE_CPP: u32 = 52_026;
pub(crate) const SPELL_BJARNGRIM_KNOCK_AWAY_LIKE_CPP: u32 = 52_029;
pub(crate) const SPELL_BJARNGRIM_SPELL_REFLECTION_LIKE_CPP: u32 = 36_096;
pub(crate) const SPELL_BJARNGRIM_WHIRLWIND_LIKE_CPP: u32 = 52_027;
pub(crate) const SPELL_BJARNGRIM_INTERCEPT_LIKE_CPP: u32 = 58_769;
pub(crate) const SPELL_BJARNGRIM_CLEAVE_LIKE_CPP: u32 = 15_284;

pub(crate) const SPELL_VOLKHAN_HEAT_LIKE_CPP: u32 = 52_387;
pub(crate) const SPELL_VOLKHAN_TEMPER_COMBAT_LIKE_CPP: u32 = 52_238;
pub(crate) const SPELL_VOLKHAN_SUMMON_GOLEM_LIKE_CPP: u32 = 52_405;
pub(crate) const SPELL_VOLKHAN_SHATTERING_STOMP_LIKE_CPP: u32 = 52_237;

pub(crate) const SPELL_IONAR_STATIC_OVERLOAD_LIKE_CPP: u32 = 52_658;
pub(crate) const SPELL_IONAR_BALL_LIGHTNING_LIKE_CPP: u32 = 52_780;
pub(crate) const SPELL_IONAR_DISPERSE_LIKE_CPP: u32 = 52_770;
pub(crate) const SPELL_IONAR_SPARK_DESPAWN_LIKE_CPP: u32 = 52_776;

pub(crate) const SPELL_LOKEN_PULSING_SHOCKWAVE_AURA_LIKE_CPP: u32 = 59_414;
pub(crate) const SPELL_LOKEN_PULSING_SHOCKWAVE_LIKE_CPP: u32 = 52_961;
pub(crate) const SPELL_LOKEN_PULSING_SHOCKWAVE_H_LIKE_CPP: u32 = 59_836;
pub(crate) const SPELL_LOKEN_ARC_LIGHTNING_LIKE_CPP: u32 = 52_921;
pub(crate) const SPELL_LOKEN_LIGHTNING_NOVA_LIKE_CPP: u32 = 52_960;

/// Which of the 20 Wave P2.73 final WotLK 5-man boss encounters this state machine drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Late5ManBossKindLikeCpp {
    SladRan,
    DrakkariColossus,
    Moorabi,
    GalDarah,
    EckTheFerocious,
    Moragg,
    Erekem,
    Ichoron,
    Lavanthor,
    Xevozz,
    Zuramat,
    Cyanigosa,
    Krystallus,
    MaidenOfGrief,
    TribunalOfAges,
    Sjonnir,
    GeneralBjarngrim,
    Volkhan,
    Ionar,
    Loken,
}

/// Concrete state machine for one Wave P2.73 WotLK 5-man dungeon boss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WotlkLate5ManBossLikeCpp {
    pub kind: Late5ManBossKindLikeCpp,
    pub heroic: bool,
    pub engaged: bool,
    pub phase: u8,
    timers: [u32; 5],
    flag_a: bool,
    flag_b: bool,
    counter: u8,
    shielded: bool,
}

impl WotlkLate5ManBossLikeCpp {
    #[must_use]
    pub fn for_npc_entry_like_cpp(
        npc_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        let kind = match npc_entry {
            NPC_SLAD_RAN_LIKE_CPP => Late5ManBossKindLikeCpp::SladRan,
            NPC_DRAKKARI_COLOSSUS_LIKE_CPP => Late5ManBossKindLikeCpp::DrakkariColossus,
            NPC_MOORABI_LIKE_CPP => Late5ManBossKindLikeCpp::Moorabi,
            NPC_GAL_DARAH_LIKE_CPP => Late5ManBossKindLikeCpp::GalDarah,
            NPC_ECK_THE_FEROCIOUS_LIKE_CPP => Late5ManBossKindLikeCpp::EckTheFerocious,
            NPC_MORAGG_LIKE_CPP => Late5ManBossKindLikeCpp::Moragg,
            NPC_EREKEM_LIKE_CPP => Late5ManBossKindLikeCpp::Erekem,
            NPC_ICHORON_LIKE_CPP => Late5ManBossKindLikeCpp::Ichoron,
            NPC_LAVANTHOR_LIKE_CPP => Late5ManBossKindLikeCpp::Lavanthor,
            NPC_XEVOZZ_LIKE_CPP => Late5ManBossKindLikeCpp::Xevozz,
            NPC_ZURAMAT_LIKE_CPP => Late5ManBossKindLikeCpp::Zuramat,
            NPC_CYANIGOSA_LIKE_CPP => Late5ManBossKindLikeCpp::Cyanigosa,
            NPC_KRYSTALLUS_LIKE_CPP => Late5ManBossKindLikeCpp::Krystallus,
            NPC_MAIDEN_OF_GRIEF_LIKE_CPP => Late5ManBossKindLikeCpp::MaidenOfGrief,
            NPC_HOS_BRANN_TRIBUNAL_LIKE_CPP => Late5ManBossKindLikeCpp::TribunalOfAges,
            NPC_SJONNIR_LIKE_CPP => Late5ManBossKindLikeCpp::Sjonnir,
            NPC_GENERAL_BJARNGRIM_LIKE_CPP => Late5ManBossKindLikeCpp::GeneralBjarngrim,
            NPC_VOLKHAN_LIKE_CPP => Late5ManBossKindLikeCpp::Volkhan,
            NPC_IONAR_LIKE_CPP => Late5ManBossKindLikeCpp::Ionar,
            NPC_LOKEN_LIKE_CPP => Late5ManBossKindLikeCpp::Loken,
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
            Late5ManBossKindLikeCpp::SladRan
            | Late5ManBossKindLikeCpp::DrakkariColossus
            | Late5ManBossKindLikeCpp::Moorabi
            | Late5ManBossKindLikeCpp::GalDarah
            | Late5ManBossKindLikeCpp::EckTheFerocious => INSTANCE_MAP_GUNDRAK_LIKE_CPP,
            Late5ManBossKindLikeCpp::Moragg
            | Late5ManBossKindLikeCpp::Erekem
            | Late5ManBossKindLikeCpp::Ichoron
            | Late5ManBossKindLikeCpp::Lavanthor
            | Late5ManBossKindLikeCpp::Xevozz
            | Late5ManBossKindLikeCpp::Zuramat
            | Late5ManBossKindLikeCpp::Cyanigosa => INSTANCE_MAP_VIOLET_HOLD_LIKE_CPP,
            Late5ManBossKindLikeCpp::Krystallus
            | Late5ManBossKindLikeCpp::MaidenOfGrief
            | Late5ManBossKindLikeCpp::TribunalOfAges
            | Late5ManBossKindLikeCpp::Sjonnir => INSTANCE_MAP_HALLS_OF_STONE_LIKE_CPP,
            Late5ManBossKindLikeCpp::GeneralBjarngrim
            | Late5ManBossKindLikeCpp::Volkhan
            | Late5ManBossKindLikeCpp::Ionar
            | Late5ManBossKindLikeCpp::Loken => INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP,
        }
    }

    #[must_use]
    pub const fn boss_id_like_cpp(&self) -> u32 {
        match self.kind {
            Late5ManBossKindLikeCpp::SladRan => BOSS_ID_SLAD_RAN_LIKE_CPP,
            Late5ManBossKindLikeCpp::DrakkariColossus => BOSS_ID_DRAKKARI_COLOSSUS_LIKE_CPP,
            Late5ManBossKindLikeCpp::Moorabi => BOSS_ID_MOORABI_LIKE_CPP,
            Late5ManBossKindLikeCpp::GalDarah => BOSS_ID_GAL_DARAH_LIKE_CPP,
            Late5ManBossKindLikeCpp::EckTheFerocious => BOSS_ID_ECK_THE_FEROCIOUS_LIKE_CPP,
            Late5ManBossKindLikeCpp::Moragg => BOSS_ID_MORAGG_LIKE_CPP,
            Late5ManBossKindLikeCpp::Erekem => BOSS_ID_EREKEM_LIKE_CPP,
            Late5ManBossKindLikeCpp::Ichoron => BOSS_ID_ICHORON_LIKE_CPP,
            Late5ManBossKindLikeCpp::Lavanthor => BOSS_ID_LAVANTHOR_LIKE_CPP,
            Late5ManBossKindLikeCpp::Xevozz => BOSS_ID_XEVOZZ_LIKE_CPP,
            Late5ManBossKindLikeCpp::Zuramat => BOSS_ID_ZURAMAT_LIKE_CPP,
            Late5ManBossKindLikeCpp::Cyanigosa => BOSS_ID_CYANIGOSA_LIKE_CPP,
            Late5ManBossKindLikeCpp::Krystallus => BOSS_ID_KRYSTALLUS_LIKE_CPP,
            Late5ManBossKindLikeCpp::MaidenOfGrief => BOSS_ID_MAIDEN_OF_GRIEF_LIKE_CPP,
            Late5ManBossKindLikeCpp::TribunalOfAges => BOSS_ID_TRIBUNAL_OF_AGES_LIKE_CPP,
            Late5ManBossKindLikeCpp::Sjonnir => BOSS_ID_SJONNIR_LIKE_CPP,
            Late5ManBossKindLikeCpp::GeneralBjarngrim => BOSS_ID_GENERAL_BJARNGRIM_LIKE_CPP,
            Late5ManBossKindLikeCpp::Volkhan => BOSS_ID_VOLKHAN_LIKE_CPP,
            Late5ManBossKindLikeCpp::Ionar => BOSS_ID_IONAR_LIKE_CPP,
            Late5ManBossKindLikeCpp::Loken => BOSS_ID_LOKEN_LIKE_CPP,
        }
    }

    /// Returns whether Drakkari Colossus (frozen), Ichoron (bubbled), or Ionar (dispersed) is shielded.
    #[must_use]
    pub const fn is_shielded_like_cpp(&self) -> bool {
        self.shielded
    }

    /// Record the Drakkari Elemental merging back into the Colossus (`boss_drakkari_colossus.cpp`).
    pub fn on_drakkari_elemental_merged_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != Late5ManBossKindLikeCpp::DrakkariColossus || !self.engaged || !self.shielded
        {
            return Vec::new();
        }
        self.shielded = false;
        self.phase = 3;
        vec![
            cast(
                SPELL_COLOSSUS_MERGE_LIKE_CPP,
                BossSpellTargetLikeCpp::SelfUnit,
                true,
            ),
            BossEncounterActionLikeCpp::EnterPhase { phase: 3 },
        ]
    }

    /// Record Moorabi finishing his mammoth transformation cast (`boss_moorabi.cpp:125`).
    pub fn on_moorabi_transformed_like_cpp(&mut self) {
        if self.kind == Late5ManBossKindLikeCpp::Moorabi && self.engaged {
            self.flag_a = true;
            self.phase = 2;
        }
    }

    /// Record one of Erekem's guards dying (`boss_erekem.cpp:168`).
    pub fn on_erekem_guard_died_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != Late5ManBossKindLikeCpp::Erekem || !self.engaged {
            return Vec::new();
        }
        vec![cast(
            SPELL_EREKEM_WINDFURY_LIKE_CPP,
            BossSpellTargetLikeCpp::SelfUnit,
            true,
        )]
    }

    /// Record Ichoron's Protective Bubble breaking (`boss_ichoron.cpp:127-128`).
    pub fn on_ichoron_bubble_broken_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != Late5ManBossKindLikeCpp::Ichoron || !self.engaged || !self.shielded {
            return Vec::new();
        }
        self.shielded = false;
        self.flag_b = true; // Drained
        vec![
            cast(
                SPELL_ICHORON_BURST_LIKE_CPP,
                BossSpellTargetLikeCpp::SelfUnit,
                true,
            ),
            cast(
                SPELL_ICHORON_DRAINED_LIKE_CPP,
                BossSpellTargetLikeCpp::SelfUnit,
                true,
            ),
        ]
    }

    /// Record Ichoron reforming after the globule phase (`boss_ichoron.cpp:141,181`).
    pub fn on_ichoron_reformed_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != Late5ManBossKindLikeCpp::Ichoron || !self.engaged || !self.flag_b {
            return Vec::new();
        }
        self.flag_b = false;
        self.shielded = true;
        vec![cast(
            SPELL_ICHORON_PROTECTIVE_BUBBLE_LIKE_CPP,
            BossSpellTargetLikeCpp::SelfUnit,
            true,
        )]
    }

    /// Record completion of Brann's Tribunal of Ages survival event (`halls_of_stone.cpp:556-557`).
    pub fn on_tribunal_completed_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != Late5ManBossKindLikeCpp::TribunalOfAges || !self.engaged {
            return Vec::new();
        }
        self.engaged = false;
        vec![
            cast(
                SPELL_TRIBUNAL_REWARD_ACHIEVEMENT_LIKE_CPP,
                BossSpellTargetLikeCpp::SelfUnit,
                true,
            ),
            BossEncounterActionLikeCpp::SetInstanceBossState {
                map_id: INSTANCE_MAP_HALLS_OF_STONE_LIKE_CPP,
                boss_id: BOSS_ID_TRIBUNAL_OF_AGES_LIKE_CPP,
                state: EncounterStateLikeCpp::Done,
            },
        ]
    }

    /// Record Ionar reforming from his dispersed Sparks (`boss_ionar.cpp`).
    pub fn on_ionar_reformed_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != Late5ManBossKindLikeCpp::Ionar || !self.engaged || !self.shielded {
            return Vec::new();
        }
        self.shielded = false;
        self.phase = 1;
        vec![
            cast(
                SPELL_IONAR_SPARK_DESPAWN_LIKE_CPP,
                BossSpellTargetLikeCpp::SelfUnit,
                false,
            ),
            BossEncounterActionLikeCpp::EnterPhase { phase: 1 },
        ]
    }

    fn reset_internal(&mut self) {
        self.engaged = false;
        self.phase = 1;
        self.flag_a = false;
        self.flag_b = false;
        self.counter = 0;
        self.shielded = false;
        self.timers = match self.kind {
            Late5ManBossKindLikeCpp::SladRan => [10_000, 3_000, 15_000, 5_000, 0],
            Late5ManBossKindLikeCpp::DrakkariColossus => [10_000, 5_000, 7_000, 2_000, 0],
            Late5ManBossKindLikeCpp::Moorabi => [18_000, 10_000, 20_000, 12_000, 0],
            Late5ManBossKindLikeCpp::GalDarah => [10_000, 21_000, 25_000, 15_000, 0],
            Late5ManBossKindLikeCpp::EckTheFerocious => [5_000, 10_000, 8_000, 75_000, 0],
            Late5ManBossKindLikeCpp::Moragg => [15_000, 5_000, 0, 0, 0],
            Late5ManBossKindLikeCpp::Erekem => [20_000, 2_000, 2_000, 10_000, 5_000],
            Late5ManBossKindLikeCpp::Ichoron => [6_000, 10_000, 0, 0, 0],
            Late5ManBossKindLikeCpp::Lavanthor => [1_000, 5_000, 10_000, 3_000, 0],
            Late5ManBossKindLikeCpp::Xevozz => [8_000, 10_000, 5_000, 0, 0],
            Late5ManBossKindLikeCpp::Zuramat => [4_000, 9_000, 18_000, 0, 0],
            Late5ManBossKindLikeCpp::Cyanigosa => [10_000, 15_000, 20_000, 25_000, 30_000],
            Late5ManBossKindLikeCpp::Krystallus => [6_000, 16_000, 24_000, 11_000, 0],
            Late5ManBossKindLikeCpp::MaidenOfGrief => [8_000, 20_000, 10_000, 27_000, 0],
            Late5ManBossKindLikeCpp::TribunalOfAges => [2_500, 15_000, 10_000, 60_000, 0],
            Late5ManBossKindLikeCpp::Sjonnir => [12_000, 17_000, 30_000, 10_000, 0],
            Late5ManBossKindLikeCpp::GeneralBjarngrim => [5_000, 9_000, 19_500, 20_000, 0],
            Late5ManBossKindLikeCpp::Volkhan => [8_500, 0, 0, 0, 0],
            Late5ManBossKindLikeCpp::Ionar => [5_500, 10_500, 0, 0, 0],
            Late5ManBossKindLikeCpp::Loken => [15_000, 20_000, 0, 0, 0],
        };
    }

    pub fn on_engage_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        self.reset_internal();
        self.engaged = true;
        let h = self.heroic;
        let s = BossSpellTargetLikeCpp::SelfUnit;
        let mut out = vec![
            BossEncounterActionLikeCpp::Talk { text_id: 0 },
            BossEncounterActionLikeCpp::SetInstanceBossState {
                map_id: self.map_id_like_cpp(),
                boss_id: self.boss_id_like_cpp(),
                state: EncounterStateLikeCpp::InProgress,
            },
        ];
        match self.kind {
            Late5ManBossKindLikeCpp::DrakkariColossus => {
                out.push(cast(
                    if h {
                        SPELL_COLOSSUS_MORTAL_STRIKES_H_LIKE_CPP
                    } else {
                        SPELL_COLOSSUS_MORTAL_STRIKES_LIKE_CPP
                    },
                    s,
                    true,
                ));
            }
            Late5ManBossKindLikeCpp::Moorabi => {
                out.push(cast(SPELL_MOORABI_MOJO_FRENZY_LIKE_CPP, s, true));
            }
            Late5ManBossKindLikeCpp::Moragg => {
                out.push(cast(
                    if h {
                        SPELL_MORAGG_RAY_OF_PAIN_H_LIKE_CPP
                    } else {
                        SPELL_MORAGG_RAY_OF_PAIN_LIKE_CPP
                    },
                    s,
                    false,
                ));
                out.push(cast(
                    if h {
                        SPELL_MORAGG_RAY_OF_SUFFERING_H_LIKE_CPP
                    } else {
                        SPELL_MORAGG_RAY_OF_SUFFERING_LIKE_CPP
                    },
                    s,
                    false,
                ));
            }
            Late5ManBossKindLikeCpp::Erekem => {
                out.push(cast(SPELL_EREKEM_EARTH_SHIELD_LIKE_CPP, s, false));
            }
            Late5ManBossKindLikeCpp::Ichoron => {
                self.shielded = true;
                out.push(cast(SPELL_ICHORON_THREAT_PROC_LIKE_CPP, s, true));
                out.push(cast(SPELL_ICHORON_PROTECTIVE_BUBBLE_LIKE_CPP, s, true));
            }
            Late5ManBossKindLikeCpp::Sjonnir => {
                out.push(cast(SPELL_SJONNIR_SUMMON_IRON_DWARF_LIKE_CPP, s, false));
            }
            Late5ManBossKindLikeCpp::GeneralBjarngrim => {
                out.push(cast(SPELL_BJARNGRIM_BATTLE_STANCE_LIKE_CPP, s, true));
                out.push(cast(SPELL_BJARNGRIM_BATTLE_AURA_LIKE_CPP, s, true));
                out.push(cast(SPELL_BJARNGRIM_STANCE_COOLDOWN_LIKE_CPP, s, true));
            }
            Late5ManBossKindLikeCpp::Loken => {
                out.push(cast(SPELL_LOKEN_PULSING_SHOCKWAVE_AURA_LIKE_CPP, s, true));
                out.push(cast(
                    if h {
                        SPELL_LOKEN_PULSING_SHOCKWAVE_H_LIKE_CPP
                    } else {
                        SPELL_LOKEN_PULSING_SHOCKWAVE_LIKE_CPP
                    },
                    s,
                    true,
                ));
            }
            _ => {}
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
        // Brann dying fails the Tribunal of Ages event (`halls_of_stone.cpp`); completion uses
        // `on_tribunal_completed_like_cpp`.
        let state = if self.kind == Late5ManBossKindLikeCpp::TribunalOfAges {
            EncounterStateLikeCpp::Fail
        } else {
            EncounterStateLikeCpp::Done
        };
        vec![
            BossEncounterActionLikeCpp::Talk { text_id: 1 },
            BossEncounterActionLikeCpp::SetInstanceBossState {
                map_id: self.map_id_like_cpp(),
                boss_id: self.boss_id_like_cpp(),
                state,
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
            Late5ManBossKindLikeCpp::SladRan => {
                if self.phase == 1 && hp_pct < 30 {
                    self.phase = 2;
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                }
                if self.phase == 2 && hp_pct < 25 {
                    self.phase = 3;
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 3 });
                }
                if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                    out.push(cast(SPELL_SLAD_RAN_POISON_NOVA_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 10_000) {
                    out.push(cast(SPELL_SLAD_RAN_POWERFUL_BITE_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 10_000) {
                    out.push(cast(SPELL_SLAD_RAN_VENOM_BOLT_LIKE_CPP, R, false));
                }
                if self.phase >= 2 && tick_timer(&mut self.timers[3], diff_ms, 5_000) {
                    out.push(cast(SPELL_SLAD_RAN_SUMMON_SNAKES_LIKE_CPP, S, true));
                    if self.phase >= 3 {
                        out.push(cast(SPELL_SLAD_RAN_SUMMON_CONSTRICTORS_LIKE_CPP, S, true));
                    }
                }
            }
            Late5ManBossKindLikeCpp::DrakkariColossus => {
                if !self.shielded {
                    let should_split = (!self.flag_a && hp_pct < 50)
                        || (self.flag_a && !self.flag_b && hp_pct < 5);
                    if should_split {
                        if !self.flag_a {
                            self.flag_a = true;
                        } else {
                            self.flag_b = true;
                        }
                        self.shielded = true;
                        self.phase = 2;
                        out.push(cast(SPELL_COLOSSUS_EMERGE_LIKE_CPP, S, false));
                        out.push(cast(SPELL_COLOSSUS_FREEZE_ANIM_LIKE_CPP, S, true));
                        out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    } else if tick_timer(&mut self.timers[0], diff_ms, 10_000) {
                        out.push(cast(SPELL_COLOSSUS_MIGHTY_BLOW_LIKE_CPP, V, false));
                    }
                } else {
                    if tick_timer(&mut self.timers[1], diff_ms, 10_000) {
                        out.push(cast(SPELL_COLOSSUS_SURGE_LIKE_CPP, R, false));
                    }
                    if tick_timer(&mut self.timers[2], diff_ms, 18_000) {
                        out.push(cast(SPELL_COLOSSUS_MOJO_PUDDLE_LIKE_CPP, R, false));
                    }
                    if tick_timer(&mut self.timers[3], diff_ms, 15_000) {
                        out.push(cast(SPELL_COLOSSUS_MOJO_WAVE_LIKE_CPP, S, false));
                    }
                }
            }
            Late5ManBossKindLikeCpp::Moorabi => {
                let mammoth = self.flag_a;
                if tick_timer(&mut self.timers[0], diff_ms, 10_000) {
                    out.push(cast(
                        if mammoth {
                            SPELL_MOORABI_QUAKE_LIKE_CPP
                        } else {
                            SPELL_MOORABI_GROUND_TREMOR_LIKE_CPP
                        },
                        S,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 10_000) {
                    out.push(cast(
                        if mammoth {
                            SPELL_MOORABI_NUMBING_ROAR_LIKE_CPP
                        } else {
                            SPELL_MOORABI_NUMBING_SHOUT_LIKE_CPP
                        },
                        S,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 8_000) {
                    out.push(cast(
                        if mammoth {
                            SPELL_MOORABI_DETERMINED_GORE_LIKE_CPP
                        } else {
                            SPELL_MOORABI_DETERMINED_STAB_LIKE_CPP
                        },
                        V,
                        false,
                    ));
                }
                if !mammoth && tick_timer(&mut self.timers[3], diff_ms, 10_000) {
                    out.push(cast(SPELL_MOORABI_TRANSFORMATION_LIKE_CPP, S, false));
                }
            }
            Late5ManBossKindLikeCpp::GalDarah => {
                if self.flag_a && tick_timer(&mut self.timers[4], diff_ms, 0) {
                    self.flag_a = false;
                    self.counter = 0;
                    if self.phase == 1 {
                        self.phase = 2;
                        out.push(cast(SPELL_GAL_DARAH_TRANSFORM_RHINO_LIKE_CPP, S, false));
                        out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    } else {
                        self.phase = 1;
                        out.push(cast(SPELL_GAL_DARAH_TRANSFORM_BACK_LIKE_CPP, S, false));
                        out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 1 });
                    }
                    return out;
                }
                if self.phase == 1 {
                    if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                        out.push(cast(SPELL_GAL_DARAH_STAMPEDE_LIKE_CPP, S, false));
                    }
                    if tick_timer(&mut self.timers[1], diff_ms, 21_000) {
                        out.push(cast(SPELL_GAL_DARAH_WHIRLING_SLASH_LIKE_CPP, V, false));
                        self.counter = self.counter.saturating_add(1);
                        if self.counter >= 2 && !self.flag_a {
                            self.flag_a = true;
                            self.timers[4] = 5_000;
                        }
                    }
                } else {
                    if tick_timer(&mut self.timers[0], diff_ms, 8_000) {
                        out.push(cast(
                            if h {
                                SPELL_GAL_DARAH_PUNCTURE_H_LIKE_CPP
                            } else {
                                SPELL_GAL_DARAH_PUNCTURE_LIKE_CPP
                            },
                            V,
                            false,
                        ));
                    }
                    if tick_timer(&mut self.timers[1], diff_ms, 31_000) {
                        out.push(cast(SPELL_GAL_DARAH_IMPALING_CHARGE_LIKE_CPP, R, false));
                        self.counter = self.counter.saturating_add(1);
                        if self.counter >= 2 && !self.flag_a {
                            self.flag_a = true;
                            self.timers[4] = 5_000;
                        }
                    }
                    if tick_timer(&mut self.timers[2], diff_ms, 20_000) {
                        out.push(cast(SPELL_GAL_DARAH_STOMP_LIKE_CPP, S, false));
                    }
                    if tick_timer(&mut self.timers[3], diff_ms, 20_000) {
                        out.push(cast(SPELL_GAL_DARAH_ENRAGE_LIKE_CPP, S, false));
                    }
                }
            }
            Late5ManBossKindLikeCpp::EckTheFerocious => {
                if !self.flag_a && (hp_pct < 20 || tick_timer(&mut self.timers[3], diff_ms, 0)) {
                    self.flag_a = true;
                    out.push(cast(SPELL_ECK_BERSERK_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[0], diff_ms, 10_000) {
                    out.push(cast(SPELL_ECK_BITE_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 10_000) {
                    out.push(cast(SPELL_ECK_SPIT_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 8_000) {
                    out.push(cast(SPELL_ECK_SPRING_1_LIKE_CPP, R, false));
                }
            }
            Late5ManBossKindLikeCpp::Moragg => {
                if tick_timer(&mut self.timers[0], diff_ms, 25_000) {
                    out.push(cast(SPELL_MORAGG_OPTIC_LINK_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 10_000) {
                    out.push(cast(SPELL_MORAGG_CORROSIVE_SALIVA_LIKE_CPP, V, false));
                }
            }
            Late5ManBossKindLikeCpp::Erekem => {
                if tick_timer(&mut self.timers[0], diff_ms, 20_000) {
                    out.push(cast(SPELL_EREKEM_EARTH_SHIELD_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 40_000) {
                    out.push(cast(SPELL_EREKEM_BLOODLUST_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 2_500) {
                    out.push(cast(SPELL_EREKEM_LIGHTNING_BOLT_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[3], diff_ms, 10_000) {
                    out.push(cast(SPELL_EREKEM_CHAIN_HEAL_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[4], diff_ms, 10_000) {
                    out.push(cast(SPELL_EREKEM_EARTH_SHOCK_LIKE_CPP, V, false));
                }
            }
            Late5ManBossKindLikeCpp::Ichoron => {
                if !self.flag_a && !self.flag_b && hp_pct < 25 {
                    self.flag_a = true;
                    out.push(cast(SPELL_ICHORON_FRENZY_LIKE_CPP, S, true));
                }
                if !self.flag_b {
                    if tick_timer(&mut self.timers[0], diff_ms, 8_000) {
                        out.push(cast(SPELL_ICHORON_WATER_BLAST_LIKE_CPP, R, false));
                    }
                    if tick_timer(&mut self.timers[1], diff_ms, 12_000) {
                        out.push(cast(SPELL_ICHORON_WATER_BOLT_VOLLEY_LIKE_CPP, S, false));
                    }
                }
            }
            Late5ManBossKindLikeCpp::Lavanthor => {
                if tick_timer(&mut self.timers[0], diff_ms, 8_000) {
                    out.push(cast(SPELL_LAVANTHOR_FIREBOLT_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 12_000) {
                    out.push(cast(SPELL_LAVANTHOR_FLAME_BREATH_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 18_000) {
                    out.push(cast(SPELL_LAVANTHOR_LAVA_BURN_LIKE_CPP, R, false));
                }
                if h && tick_timer(&mut self.timers[3], diff_ms, 13_000) {
                    out.push(cast(SPELL_LAVANTHOR_CAUTERIZING_FLAMES_LIKE_CPP, S, false));
                }
            }
            Late5ManBossKindLikeCpp::Xevozz => {
                if tick_timer(&mut self.timers[0], diff_ms, 9_000) {
                    out.push(cast(SPELL_XEVOZZ_ARCANE_BARRAGE_VOLLEY_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 17_000) {
                    out.push(cast(SPELL_XEVOZZ_ARCANE_BUFFET_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 45_000) {
                    let spell = SPELL_XEVOZZ_SUMMON_SPHERES_LIKE_CPP[(self.counter as usize) % 3];
                    self.counter = self.counter.wrapping_add(1);
                    out.push(cast(spell, S, false));
                }
            }
            Late5ManBossKindLikeCpp::Zuramat => {
                if tick_timer(&mut self.timers[0], diff_ms, 8_000) {
                    out.push(cast(SPELL_ZURAMAT_SUMMON_VOID_SENTRY_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 15_000) {
                    out.push(cast(SPELL_ZURAMAT_VOID_SHIFT_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 19_000) {
                    out.push(cast(SPELL_ZURAMAT_SHROUD_OF_DARKNESS_LIKE_CPP, S, false));
                }
            }
            Late5ManBossKindLikeCpp::Cyanigosa => {
                if tick_timer(&mut self.timers[0], diff_ms, 10_000) {
                    out.push(cast(SPELL_CYANIGOSA_ARCANE_VACUUM_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 15_000) {
                    out.push(cast(SPELL_CYANIGOSA_BLIZZARD_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 20_000) {
                    out.push(cast(SPELL_CYANIGOSA_TAIL_SWEEP_LIKE_CPP, V, false));
                }
                if tick_timer(&mut self.timers[3], diff_ms, 25_000) {
                    out.push(cast(
                        SPELL_CYANIGOSA_UNCONTROLLABLE_ENERGY_LIKE_CPP,
                        V,
                        false,
                    ));
                }
                if h && tick_timer(&mut self.timers[4], diff_ms, 30_000) {
                    out.push(cast(SPELL_CYANIGOSA_MANA_DESTRUCTION_LIKE_CPP, R, false));
                }
            }
            Late5ManBossKindLikeCpp::Krystallus => {
                if self.flag_a && tick_timer(&mut self.timers[4], diff_ms, 0) {
                    self.flag_a = false;
                    out.push(cast(SPELL_KRYSTALLUS_SHATTER_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[0], diff_ms, 12_000) {
                    out.push(cast(SPELL_KRYSTALLUS_BOULDER_TOSS_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 16_000) {
                    out.push(cast(SPELL_KRYSTALLUS_GROUND_SLAM_LIKE_CPP, S, false));
                    self.flag_a = true;
                    self.timers[4] = 10_000;
                }
                if tick_timer(&mut self.timers[2], diff_ms, 24_000) {
                    out.push(cast(SPELL_KRYSTALLUS_STOMP_LIKE_CPP, S, false));
                }
                if h && tick_timer(&mut self.timers[3], diff_ms, 14_000) {
                    out.push(cast(SPELL_KRYSTALLUS_GROUND_SPIKE_LIKE_CPP, R, false));
                }
            }
            Late5ManBossKindLikeCpp::MaidenOfGrief => {
                if tick_timer(&mut self.timers[0], diff_ms, 17_000) {
                    out.push(cast(
                        if h {
                            SPELL_MAIDEN_STORM_OF_GRIEF_H_LIKE_CPP
                        } else {
                            SPELL_MAIDEN_STORM_OF_GRIEF_LIKE_CPP
                        },
                        R,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 27_000) {
                    out.push(cast(
                        if h {
                            SPELL_MAIDEN_SHOCK_OF_SORROW_H_LIKE_CPP
                        } else {
                            SPELL_MAIDEN_SHOCK_OF_SORROW_LIKE_CPP
                        },
                        S,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 15_000) {
                    out.push(cast(
                        if h {
                            SPELL_MAIDEN_PILLAR_OF_WOE_H_LIKE_CPP
                        } else {
                            SPELL_MAIDEN_PILLAR_OF_WOE_LIKE_CPP
                        },
                        R,
                        false,
                    ));
                }
                if h && tick_timer(&mut self.timers[3], diff_ms, 35_000) {
                    out.push(cast(SPELL_MAIDEN_PARTING_SORROW_LIKE_CPP, R, false));
                }
            }
            Late5ManBossKindLikeCpp::TribunalOfAges => {
                if self.phase < 3 && tick_timer(&mut self.timers[3], diff_ms, 60_000) {
                    self.phase += 1;
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: self.phase });
                }
                if tick_timer(&mut self.timers[0], diff_ms, 2_500) {
                    out.push(cast(SPELL_TRIBUNAL_GLARE_LIKE_CPP, R, true));
                }
                if self.phase >= 2 && tick_timer(&mut self.timers[1], diff_ms, 15_000) {
                    out.push(cast(SPELL_TRIBUNAL_DARK_MATTER_LIKE_CPP, R, true));
                }
                if self.phase >= 3 && tick_timer(&mut self.timers[2], diff_ms, 10_000) {
                    out.push(cast(SPELL_TRIBUNAL_SEARING_GAZE_LIKE_CPP, R, true));
                }
            }
            Late5ManBossKindLikeCpp::Sjonnir => {
                if self.counter < 1 && hp_pct < 75 {
                    self.counter = 1;
                    out.push(cast(
                        if h {
                            SPELL_SJONNIR_SUMMON_TROGG_H_LIKE_CPP
                        } else {
                            SPELL_SJONNIR_SUMMON_TROGG_LIKE_CPP
                        },
                        S,
                        true,
                    ));
                }
                if self.counter < 2 && hp_pct < 50 {
                    self.counter = 2;
                    out.push(cast(
                        if h {
                            SPELL_SJONNIR_SUMMON_OOZE_H_LIKE_CPP
                        } else {
                            SPELL_SJONNIR_SUMMON_OOZE_LIKE_CPP
                        },
                        S,
                        true,
                    ));
                }
                if self.counter < 3 && hp_pct < 25 {
                    self.counter = 3;
                    out.push(cast(SPELL_SJONNIR_SUMMON_EARTHEN_LIKE_CPP, S, true));
                }
                if self.counter < 4 && hp_pct < 20 {
                    self.counter = 4;
                    out.push(cast(SPELL_SJONNIR_FRENZY_LIKE_CPP, S, false));
                    out.push(cast(
                        if h {
                            SPELL_SJONNIR_LIGHTNING_RING_2_H_LIKE_CPP
                        } else {
                            SPELL_SJONNIR_LIGHTNING_RING_2_LIKE_CPP
                        },
                        S,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[0], diff_ms, 12_000) {
                    out.push(cast(
                        if h {
                            SPELL_SJONNIR_CHAIN_LIGHTNING_H_LIKE_CPP
                        } else {
                            SPELL_SJONNIR_CHAIN_LIGHTNING_LIKE_CPP
                        },
                        R,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 23_000) {
                    out.push(cast(
                        if h {
                            SPELL_SJONNIR_STATIC_CHARGE_H_LIKE_CPP
                        } else {
                            SPELL_SJONNIR_STATIC_CHARGE_LIKE_CPP
                        },
                        R,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[2], diff_ms, 50_000) {
                    out.push(cast(
                        if h {
                            SPELL_SJONNIR_LIGHTNING_RING_1_H_LIKE_CPP
                        } else {
                            SPELL_SJONNIR_LIGHTNING_RING_1_LIKE_CPP
                        },
                        S,
                        false,
                    ));
                }
                if tick_timer(&mut self.timers[3], diff_ms, 15_000) {
                    out.push(cast(
                        if h {
                            SPELL_SJONNIR_LIGHTNING_SHIELD_H_LIKE_CPP
                        } else {
                            SPELL_SJONNIR_LIGHTNING_SHIELD_LIKE_CPP
                        },
                        S,
                        false,
                    ));
                }
            }
            Late5ManBossKindLikeCpp::GeneralBjarngrim => {
                if tick_timer(&mut self.timers[3], diff_ms, 20_000) {
                    self.phase = match self.phase {
                        1 => 2,
                        2 => 3,
                        _ => 1,
                    };
                    let (stance, aura) = match self.phase {
                        2 => (
                            SPELL_BJARNGRIM_DEFENSIVE_STANCE_LIKE_CPP,
                            SPELL_BJARNGRIM_DEFENSIVE_AURA_LIKE_CPP,
                        ),
                        3 => (
                            SPELL_BJARNGRIM_BERSERKER_STANCE_LIKE_CPP,
                            SPELL_BJARNGRIM_BERSERKER_AURA_LIKE_CPP,
                        ),
                        _ => (
                            SPELL_BJARNGRIM_BATTLE_STANCE_LIKE_CPP,
                            SPELL_BJARNGRIM_BATTLE_AURA_LIKE_CPP,
                        ),
                    };
                    out.push(cast(stance, S, true));
                    out.push(cast(aura, S, true));
                    out.push(cast(SPELL_BJARNGRIM_STANCE_COOLDOWN_LIKE_CPP, S, true));
                    out.push(BossEncounterActionLikeCpp::EnterPhase { phase: self.phase });
                }
                match self.phase {
                    1 => {
                        if tick_timer(&mut self.timers[0], diff_ms, 5_000) {
                            out.push(cast(SPELL_BJARNGRIM_MORTAL_STRIKE_LIKE_CPP, V, false));
                        }
                        if tick_timer(&mut self.timers[1], diff_ms, 8_500) {
                            out.push(cast(SPELL_BJARNGRIM_SLAM_LIKE_CPP, V, false));
                        }
                    }
                    2 => {
                        if tick_timer(&mut self.timers[0], diff_ms, 11_000) {
                            out.push(cast(SPELL_BJARNGRIM_KNOCK_AWAY_LIKE_CPP, V, false));
                        }
                        if tick_timer(&mut self.timers[1], diff_ms, 11_000) {
                            out.push(cast(SPELL_BJARNGRIM_SPELL_REFLECTION_LIKE_CPP, S, false));
                        }
                    }
                    _ => {
                        if tick_timer(&mut self.timers[0], diff_ms, 8_500) {
                            out.push(cast(SPELL_BJARNGRIM_WHIRLWIND_LIKE_CPP, S, false));
                        }
                        if tick_timer(&mut self.timers[1], diff_ms, 16_000) {
                            out.push(cast(SPELL_BJARNGRIM_INTERCEPT_LIKE_CPP, R, false));
                        }
                        if tick_timer(&mut self.timers[2], diff_ms, 11_000) {
                            out.push(cast(SPELL_BJARNGRIM_CLEAVE_LIKE_CPP, V, false));
                        }
                    }
                }
            }
            Late5ManBossKindLikeCpp::Volkhan => {
                while self.counter < 3 && hp_pct <= 100 - (20 + 20 * self.counter) {
                    self.counter += 1;
                    out.push(cast(SPELL_VOLKHAN_TEMPER_COMBAT_LIKE_CPP, S, false));
                    out.push(cast(SPELL_VOLKHAN_SUMMON_GOLEM_LIKE_CPP, S, true));
                }
                if self.counter >= 3 && !self.flag_a && hp_pct < 25 {
                    self.flag_a = true;
                    out.push(cast(SPELL_VOLKHAN_SHATTERING_STOMP_LIKE_CPP, S, false));
                }
                if tick_timer(&mut self.timers[0], diff_ms, 10_000) {
                    out.push(cast(SPELL_VOLKHAN_HEAT_LIKE_CPP, S, false));
                }
            }
            Late5ManBossKindLikeCpp::Ionar => {
                if !self.shielded {
                    if !self.flag_a && hp_pct < 50 {
                        self.flag_a = true;
                        self.shielded = true;
                        self.phase = 2;
                        out.push(cast(SPELL_IONAR_DISPERSE_LIKE_CPP, S, false));
                        out.push(BossEncounterActionLikeCpp::EnterPhase { phase: 2 });
                    } else {
                        if tick_timer(&mut self.timers[0], diff_ms, 5_500) {
                            out.push(cast(SPELL_IONAR_STATIC_OVERLOAD_LIKE_CPP, R, false));
                        }
                        if tick_timer(&mut self.timers[1], diff_ms, 10_500) {
                            out.push(cast(SPELL_IONAR_BALL_LIGHTNING_LIKE_CPP, R, false));
                        }
                    }
                }
            }
            Late5ManBossKindLikeCpp::Loken => {
                if tick_timer(&mut self.timers[0], diff_ms, 15_000) {
                    out.push(cast(SPELL_LOKEN_ARC_LIGHTNING_LIKE_CPP, R, false));
                }
                if tick_timer(&mut self.timers[1], diff_ms, 20_000) {
                    out.push(cast(SPELL_LOKEN_LIGHTNING_NOVA_LIKE_CPP, S, false));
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
