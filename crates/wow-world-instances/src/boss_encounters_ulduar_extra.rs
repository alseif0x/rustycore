// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.58 concrete WotLK 3.4.3 raid boss encounter scripts completing
//! **Ulduar (14/14)** (`map 603`, `L15` / `#48`):
//! - Ignis the Furnace Master (`BOSS_ID = 1`)
//! - Razorscale (`BOSS_ID = 2`)
//! - Assembly of Iron (`BOSS_ID = 4`, Steelbreaker-last Hard Mode + Archivum door `194556`)
//! - Kologarn (`BOSS_ID = 5`, independent left/right arm smash & 45s respawn)
//! - Auriaya (`BOSS_ID = 6`, Feral Defender 9-life Feral Essence loop)
//! - Hodir (`BOSS_ID = 7`, 3-minute Rare Cache of Winter Hard Mode + doors `194634`/`194441`/`194255`)
//! - General Vezax (`BOSS_ID = 11`, 6-vapor Saronite Animus Hard Mode + door `194750`)

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
};
use crate::instance_blueprints::INSTANCE_MAP_ULDUAR_LIKE_CPP;
use crate::instance_script::EncounterStateLikeCpp;

// ── Canonical WotLK 3.4.3 NPC Entries & Ulduar Boss Indices (`ulduar.h`) ─────

pub const NPC_IGNIS_LIKE_CPP: u32 = 33_118;
pub const NPC_IGNIS_IRON_CONSTRUCT_LIKE_CPP: u32 = 33_121;
pub const BOSS_ID_IGNIS_LIKE_CPP: u32 = 1;

pub const NPC_RAZORSCALE_LIKE_CPP: u32 = 33_186;
pub const BOSS_ID_RAZORSCALE_LIKE_CPP: u32 = 2;

pub const NPC_STEELBREAKER_LIKE_CPP: u32 = 32_867;
pub const NPC_RUNEMASTER_MOLGEIM_LIKE_CPP: u32 = 32_927;
pub const NPC_STORMCALLER_BRUNDIR_LIKE_CPP: u32 = 32_857;
pub const BOSS_ID_ASSEMBLY_OF_IRON_LIKE_CPP: u32 = 4;

pub const NPC_KOLOGARN_LIKE_CPP: u32 = 32_930;
pub const NPC_KOLOGARN_LEFT_ARM_LIKE_CPP: u32 = 32_933;
pub const NPC_KOLOGARN_RIGHT_ARM_LIKE_CPP: u32 = 32_934;
pub const BOSS_ID_KOLOGARN_LIKE_CPP: u32 = 5;

pub const NPC_AURIAYA_LIKE_CPP: u32 = 33_515;
pub const BOSS_ID_AURIAYA_LIKE_CPP: u32 = 6;

pub const NPC_HODIR_LIKE_CPP: u32 = 32_845;
pub const BOSS_ID_HODIR_LIKE_CPP: u32 = 7;

pub const NPC_GENERAL_VEZAX_LIKE_CPP: u32 = 33_271;
pub const BOSS_ID_GENERAL_VEZAX_LIKE_CPP: u32 = 11;

pub const GO_ULDUAR_ARCHIVUM_DOOR_LIKE_CPP: u32 = 194_556;
pub const GO_ULDUAR_HODIR_DOOR_LIKE_CPP: u32 = 194_634;
pub const GO_ULDUAR_HODIR_ICE_DOOR_LIKE_CPP: u32 = 194_441;
pub const GO_ULDUAR_HODIR_RARE_CACHE_10_LIKE_CPP: u32 = 194_200;
pub const GO_ULDUAR_HODIR_RARE_CACHE_25_LIKE_CPP: u32 = 194_201;
pub const GO_ULDUAR_ANCIENT_GATE_LIKE_CPP: u32 = 194_255;
pub const GO_ULDUAR_VEZAX_DOOR_LIKE_CPP: u32 = 194_750;

// ── Exact C++ 3.4.3 Spell IDs ────────────────────────────────────────────────

pub const SPELL_ULDUAR_BERSERK_LIKE_CPP: u32 = 47_008;
pub const SPELL_VEZAX_BERSERK_LIKE_CPP: u32 = 26_662;

pub const SPELL_IGNIS_FLAME_JETS_LIKE_CPP: u32 = 62_680;
pub const SPELL_IGNIS_SCORCH_LIKE_CPP: u32 = 62_546;
pub const SPELL_IGNIS_SLAG_POT_LIKE_CPP: u32 = 62_717;
pub const SPELL_IGNIS_ACTIVATE_CONSTRUCT_LIKE_CPP: u32 = 62_488;
pub const SPELL_IGNIS_STRENGTH_LIKE_CPP: u32 = 64_473;
pub const SPELL_IGNIS_SHATTER_LIKE_CPP: u32 = 62_383;

pub const SPELL_RAZORSCALE_FIREBALL_LIKE_CPP: u32 = 63_815;
pub const SPELL_RAZORSCALE_DEVOURING_FLAME_LIKE_CPP: u32 = 63_236;
pub const SPELL_RAZORSCALE_WING_BUFFET_LIKE_CPP: u32 = 62_666;
pub const SPELL_RAZORSCALE_FIREBOLT_LIKE_CPP: u32 = 62_669;
pub const SPELL_RAZORSCALE_FUSE_ARMOR_LIKE_CPP: u32 = 64_821;
pub const SPELL_RAZORSCALE_STUN_SELF_LIKE_CPP: u32 = 62_794;
pub const SPELL_RAZORSCALE_MOLE_MACHINE_LIKE_CPP: u32 = 62_899;
pub const SPELL_RAZORSCALE_FLAME_BREATH_10_LIKE_CPP: u32 = 63_317;
pub const SPELL_RAZORSCALE_FLAME_BREATH_25_LIKE_CPP: u32 = 64_021;

pub const SPELL_ASSEMBLY_SUPERCHARGE_LIKE_CPP: u32 = 61_920;
pub const SPELL_ASSEMBLY_HIGH_VOLTAGE_LIKE_CPP: u32 = 61_890;
pub const SPELL_ASSEMBLY_FUSION_PUNCH_LIKE_CPP: u32 = 61_903;
pub const SPELL_ASSEMBLY_STATIC_DISRUPTION_LIKE_CPP: u32 = 44_008;
pub const SPELL_ASSEMBLY_OVERWHELMING_POWER_LIKE_CPP: u32 = 64_637;
pub const SPELL_ASSEMBLY_RUNE_OF_POWER_LIKE_CPP: u32 = 63_513;
pub const SPELL_ASSEMBLY_RUNE_OF_DEATH_LIKE_CPP: u32 = 62_269;
pub const SPELL_ASSEMBLY_RUNE_OF_SUMMONING_LIKE_CPP: u32 = 62_273;
pub const SPELL_ASSEMBLY_CHAIN_LIGHTNING_LIKE_CPP: u32 = 61_879;
pub const SPELL_ASSEMBLY_LIGHTNING_WHIRL_LIKE_CPP: u32 = 61_915;
pub const SPELL_ASSEMBLY_LIGHTNING_TENDRILS_LIKE_CPP: u32 = 61_887;

pub const SPELL_KOLOGARN_TWO_ARM_SMASH_10_LIKE_CPP: u32 = 63_356;
pub const SPELL_KOLOGARN_TWO_ARM_SMASH_25_LIKE_CPP: u32 = 64_003;
pub const SPELL_KOLOGARN_ONE_ARM_SMASH_LIKE_CPP: u32 = 63_573;
pub const SPELL_KOLOGARN_ARM_SWEEP_LIKE_CPP: u32 = 63_766;
pub const SPELL_KOLOGARN_STONE_SHOUT_LIKE_CPP: u32 = 63_716;
pub const SPELL_KOLOGARN_STONE_GRIP_LIKE_CPP: u32 = 62_166;
pub const SPELL_KOLOGARN_SUMMON_RUBBLE_LIKE_CPP: u32 = 63_633;
pub const SPELL_KOLOGARN_FOCUSED_EYEBEAM_LIKE_CPP: u32 = 63_342;

pub const SPELL_AURIAYA_SENTINEL_BLAST_LIKE_CPP: u32 = 64_389;
pub const SPELL_AURIAYA_SONIC_SCREECH_LIKE_CPP: u32 = 64_422;
pub const SPELL_AURIAYA_TERRIFYING_SCREECH_LIKE_CPP: u32 = 64_386;
pub const SPELL_AURIAYA_SWARMING_GUARDIAN_LIKE_CPP: u32 = 64_396;
pub const SPELL_AURIAYA_ACTIVATE_DEFENDER_LIKE_CPP: u32 = 64_449;
pub const SPELL_AURIAYA_SUMMON_ESSENCE_LIKE_CPP: u32 = 64_457;

pub const SPELL_HODIR_FLASH_FREEZE_LIKE_CPP: u32 = 61_968;
pub const SPELL_HODIR_BITING_COLD_LIKE_CPP: u32 = 62_038;
pub const SPELL_HODIR_FREEZE_LIKE_CPP: u32 = 62_469;
pub const SPELL_HODIR_ICICLE_LIKE_CPP: u32 = 62_234;
pub const SPELL_HODIR_FROZEN_BLOWS_10_LIKE_CPP: u32 = 62_478;
pub const SPELL_HODIR_FROZEN_BLOWS_25_LIKE_CPP: u32 = 63_512;

pub const SPELL_VEZAX_AURA_OF_DESPAIR_LIKE_CPP: u32 = 62_692;
pub const SPELL_VEZAX_MARK_OF_THE_FACELESS_LIKE_CPP: u32 = 63_276;
pub const SPELL_VEZAX_SARONITE_BARRIER_LIKE_CPP: u32 = 63_364;
pub const SPELL_VEZAX_SEARING_FLAMES_LIKE_CPP: u32 = 62_661;
pub const SPELL_VEZAX_SHADOW_CRASH_LIKE_CPP: u32 = 62_660;
pub const SPELL_VEZAX_SURGE_OF_DARKNESS_LIKE_CPP: u32 = 62_662;
pub const SPELL_VEZAX_SUMMON_VAPORS_LIKE_CPP: u32 = 63_081;
pub const SPELL_VEZAX_SUMMON_ANIMUS_LIKE_CPP: u32 = 63_145;

/// Selector identifying which Wave P2.58 Ulduar encounter this instance drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UlduarExtraBossKindLikeCpp {
    Ignis,
    Razorscale,
    AssemblyOfIron,
    Kologarn,
    Auriaya,
    Hodir,
    GeneralVezax,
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

/// Compact state machine for the remaining 7 Ulduar bosses (completing 14/14).
#[derive(Debug, Clone)]
pub struct WotlkUlduarExtraBossLikeCpp {
    pub kind: UlduarExtraBossKindLikeCpp,
    pub difficulty: RaidDifficultyLikeCpp,
    pub engaged: bool,
    pub phase: u8,
    /// Multi-purpose counter (Ignis active constructs, Razorscale harpoons, Assembly dead count,
    /// Auriaya Feral Defender lives remaining, Vezax intact vapor count).
    pub counter: u8,
    /// Encounter-specific bitmask (Assembly dead mask, Kologarn alive arms `0x01|0x02`,
    /// Vezax `0x01` vapor-killed / `0x02` barrier-active).
    pub flags: u8,
    /// Hard-mode status (Assembly Steelbreaker-last, Hodir Rare Cache intact, Vezax Animus).
    pub hard_mode: bool,
    timers: Vec<EncTimer>,
}

impl WotlkUlduarExtraBossLikeCpp {
    #[must_use]
    pub fn for_npc_entry_like_cpp(
        npc_entry: u32,
        difficulty: RaidDifficultyLikeCpp,
    ) -> Option<Self> {
        let kind = match npc_entry {
            NPC_IGNIS_LIKE_CPP => UlduarExtraBossKindLikeCpp::Ignis,
            NPC_RAZORSCALE_LIKE_CPP => UlduarExtraBossKindLikeCpp::Razorscale,
            NPC_STEELBREAKER_LIKE_CPP
            | NPC_RUNEMASTER_MOLGEIM_LIKE_CPP
            | NPC_STORMCALLER_BRUNDIR_LIKE_CPP => UlduarExtraBossKindLikeCpp::AssemblyOfIron,
            NPC_KOLOGARN_LIKE_CPP => UlduarExtraBossKindLikeCpp::Kologarn,
            NPC_AURIAYA_LIKE_CPP => UlduarExtraBossKindLikeCpp::Auriaya,
            NPC_HODIR_LIKE_CPP => UlduarExtraBossKindLikeCpp::Hodir,
            NPC_GENERAL_VEZAX_LIKE_CPP => UlduarExtraBossKindLikeCpp::GeneralVezax,
            _ => return None,
        };
        Some(Self {
            kind,
            difficulty,
            engaged: false,
            phase: 1,
            counter: 0,
            flags: 0,
            hard_mode: false,
            timers: Vec::new(),
        })
    }

    #[must_use]
    pub const fn map_id_like_cpp(&self) -> u16 {
        INSTANCE_MAP_ULDUAR_LIKE_CPP
    }

    #[must_use]
    pub const fn boss_id_like_cpp(&self) -> u32 {
        match self.kind {
            UlduarExtraBossKindLikeCpp::Ignis => BOSS_ID_IGNIS_LIKE_CPP,
            UlduarExtraBossKindLikeCpp::Razorscale => BOSS_ID_RAZORSCALE_LIKE_CPP,
            UlduarExtraBossKindLikeCpp::AssemblyOfIron => BOSS_ID_ASSEMBLY_OF_IRON_LIKE_CPP,
            UlduarExtraBossKindLikeCpp::Kologarn => BOSS_ID_KOLOGARN_LIKE_CPP,
            UlduarExtraBossKindLikeCpp::Auriaya => BOSS_ID_AURIAYA_LIKE_CPP,
            UlduarExtraBossKindLikeCpp::Hodir => BOSS_ID_HODIR_LIKE_CPP,
            UlduarExtraBossKindLikeCpp::GeneralVezax => BOSS_ID_GENERAL_VEZAX_LIKE_CPP,
        }
    }

    fn boss_state(&self, state: EncounterStateLikeCpp) -> BossEncounterActionLikeCpp {
        BossEncounterActionLikeCpp::SetInstanceBossState {
            map_id: INSTANCE_MAP_ULDUAR_LIKE_CPP,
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
        self.flags = 0;
        self.hard_mode = false;
        let mut out = vec![self.boss_state(EncounterStateLikeCpp::InProgress)];
        self.timers = match self.kind {
            UlduarExtraBossKindLikeCpp::Ignis => {
                let construct_cd = if self.difficulty.is_25_man() {
                    30_000
                } else {
                    40_000
                };
                vec![
                    tm(1, 20_000, Some(25_000), 0xFF),
                    tm(2, 12_000, Some(25_000), 0xFF),
                    tm(3, 22_000, Some(25_000), 0xFF),
                    tm(4, construct_cd, Some(construct_cd), 0xFF),
                    tm(5, 600_000, None, 0xFF),
                ]
            }
            UlduarExtraBossKindLikeCpp::Razorscale => vec![
                tm(1, 10_000, Some(10_000), 0x01), // Fireball (air)
                tm(2, 18_000, Some(18_000), 0x01), // Devouring Flame (air)
                tm(3, 15_000, Some(40_000), 0x01), // Mole Machine adds
                tm(9, 600_000, None, 0xFF),        // Berserk Firebolt
            ],
            UlduarExtraBossKindLikeCpp::AssemblyOfIron => {
                out.push(trig(SPELL_ASSEMBLY_HIGH_VOLTAGE_LIKE_CPP, SelfUnit));
                vec![
                    tm(1, 15_000, Some(15_000), 0xFF), // Steelbreaker primary
                    tm(2, 20_000, Some(30_000), 0xFF), // Molgeim primary
                    tm(3, 10_000, Some(12_000), 0xFF), // Brundir primary
                    tm(4, 900_000, None, 0xFF),        // 15m Berserk
                ]
            }
            UlduarExtraBossKindLikeCpp::Kologarn => {
                self.flags = 0x03; // both arms alive
                vec![
                    tm(1, 5_000, Some(15_000), 0xFF),  // Smash / Stone Shout
                    tm(2, 10_000, Some(25_000), 0xFF), // Stone Grip (right arm)
                    tm(3, 11_000, Some(20_000), 0xFF), // Focused Eyebeam
                    tm(4, 15_000, Some(20_000), 0xFF), // Arm Sweep (left arm)
                    tm(5, 600_000, None, 0xFF),        // Berserk
                ]
            }
            UlduarExtraBossKindLikeCpp::Auriaya => vec![
                tm(1, 32_000, Some(35_000), 0xFF), // Terrifying Screech
                tm(2, 45_000, Some(30_000), 0xFF), // Sonic Screech
                tm(3, 37_000, Some(35_000), 0xFF), // Sentinel Blast
                tm(4, 50_000, Some(35_000), 0xFF), // Swarming Guardian
                tm(5, 60_000, None, 0xFF),         // Activate Feral Defender
                tm(6, 600_000, None, 0xFF),        // Berserk
            ],
            UlduarExtraBossKindLikeCpp::Hodir => {
                self.hard_mode = true; // Rare Cache intact for first 3 minutes (`boss_hodir.cpp:386`)
                out.push(trig(SPELL_HODIR_BITING_COLD_LIKE_CPP, SelfUnit));
                vec![
                    tm(1, 45_000, Some(45_000), 0xFF), // Flash Freeze
                    tm(2, 25_000, Some(30_000), 0xFF), // Freeze
                    tm(3, 2_000, Some(5_000), 0xFF),   // Icicle
                    tm(4, 60_000, Some(60_000), 0xFF), // Frozen Blows
                    tm(5, 180_000, None, 0xFF),        // Rare Cache shattered (3 min)
                    tm(6, 480_000, None, 0xFF),        // 8m Berserk
                ]
            }
            UlduarExtraBossKindLikeCpp::GeneralVezax => {
                out.push(trig(SPELL_VEZAX_AURA_OF_DESPAIR_LIKE_CPP, SelfUnit));
                vec![
                    tm(1, 8_000, Some(10_000), 0xFF),  // Shadow Crash
                    tm(2, 15_000, Some(35_000), 0xFF), // Mark of the Faceless
                    tm(3, 10_000, Some(15_000), 0xFF), // Searing Flames
                    tm(4, 60_000, Some(60_000), 0xFF), // Surge of Darkness
                    tm(5, 30_000, Some(30_000), 0xFF), // Summon Saronite Vapors
                    tm(6, 600_000, None, 0xFF),        // 10m Berserk
                ]
            }
        };
        out
    }

    /// Notify Ignis that a molten-then-chilled Iron Construct shattered.
    pub fn on_ignis_construct_shattered_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != UlduarExtraBossKindLikeCpp::Ignis || !self.engaged {
            return Vec::new();
        }
        self.counter = self.counter.saturating_sub(1);
        vec![trig(
            SPELL_IGNIS_SHATTER_LIKE_CPP,
            BossSpellTargetLikeCpp::SelfUnit,
        )]
    }

    /// Fire a repaired harpoon turret at Razorscale (2 chains in 10m, 4 in 25m -> Phase 2 ground).
    pub fn on_razorscale_harpoon_fired_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != UlduarExtraBossKindLikeCpp::Razorscale || !self.engaged || self.phase != 1 {
            return Vec::new();
        }
        self.counter = self.counter.saturating_add(1);
        let needed = if self.difficulty.is_25_man() { 4 } else { 2 };
        if self.counter < needed {
            return Vec::new();
        }
        self.phase = 2;
        self.counter = 0;
        self.timers.retain(|t| t.id != 4);
        self.timers.push(tm(4, 30_000, None, 0x02)); // Flame Breath + Wing Buffet takeoff
        vec![trig(
            SPELL_RAZORSCALE_STUN_SELF_LIKE_CPP,
            BossSpellTargetLikeCpp::SelfUnit,
        )]
    }

    /// Notify Assembly of Iron that one of the three council members died.
    /// Hard Mode triggers when Steelbreaker is killed last.
    pub fn on_assembly_member_died_like_cpp(
        &mut self,
        npc_entry: u32,
    ) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != UlduarExtraBossKindLikeCpp::AssemblyOfIron || !self.engaged {
            return Vec::new();
        }
        let bit = match npc_entry {
            NPC_STEELBREAKER_LIKE_CPP => 0x01,
            NPC_RUNEMASTER_MOLGEIM_LIKE_CPP => 0x02,
            NPC_STORMCALLER_BRUNDIR_LIKE_CPP => 0x04,
            _ => return Vec::new(),
        };
        if (self.flags & bit) != 0 {
            return Vec::new();
        }
        self.flags |= bit;
        self.counter = self.counter.saturating_add(1);
        if self.counter >= 3 {
            self.hard_mode = npc_entry == NPC_STEELBREAKER_LIKE_CPP;
            return self.on_death_like_cpp();
        }
        self.phase = self.counter + 1;
        vec![trig(
            SPELL_ASSEMBLY_SUPERCHARGE_LIKE_CPP,
            BossSpellTargetLikeCpp::SelfUnit,
        )]
    }

    /// Notify Kologarn that his left (`32933`) or right (`32934`) arm was destroyed (45s respawn).
    pub fn on_kologarn_arm_died_like_cpp(
        &mut self,
        npc_entry: u32,
    ) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != UlduarExtraBossKindLikeCpp::Kologarn || !self.engaged {
            return Vec::new();
        }
        let (bit, timer_id) = match npc_entry {
            NPC_KOLOGARN_LEFT_ARM_LIKE_CPP => (0x01, 6),
            NPC_KOLOGARN_RIGHT_ARM_LIKE_CPP => (0x02, 7),
            _ => return Vec::new(),
        };
        if (self.flags & bit) == 0 {
            return Vec::new();
        }
        self.flags &= !bit;
        self.timers.retain(|t| t.id != timer_id);
        self.timers.push(tm(timer_id, 45_000, None, 0xFF));
        vec![trig(
            SPELL_KOLOGARN_SUMMON_RUBBLE_LIKE_CPP,
            BossSpellTargetLikeCpp::SelfUnit,
        )]
    }

    /// Notify Auriaya that her Feral Defender fell (drops Seeping Feral Essence; respawns while lives > 0).
    pub fn on_auriaya_defender_died_like_cpp(&mut self) -> Vec<BossEncounterActionLikeCpp> {
        if self.kind != UlduarExtraBossKindLikeCpp::Auriaya || !self.engaged || self.counter == 0 {
            return Vec::new();
        }
        self.counter -= 1;
        if self.counter > 0 {
            self.timers.retain(|t| t.id != 7);
            self.timers.push(tm(7, 30_000, None, 0xFF));
        }
        vec![trig(
            SPELL_AURIAYA_SUMMON_ESSENCE_LIKE_CPP,
            BossSpellTargetLikeCpp::SelfUnit,
        )]
    }

    /// Notify General Vezax that a Saronite Vapor was destroyed (disables Animus Hard Mode).
    pub fn on_vezax_vapor_killed_like_cpp(&mut self) {
        if self.kind == UlduarExtraBossKindLikeCpp::GeneralVezax && self.engaged {
            self.flags |= 0x01;
            self.counter = 0;
        }
    }

    /// Notify General Vezax that the Saronite Animus died (drops Saronite Barrier).
    pub fn on_vezax_animus_died_like_cpp(&mut self) {
        if self.kind == UlduarExtraBossKindLikeCpp::GeneralVezax {
            self.flags &= !0x02;
        }
    }

    /// Returns whether General Vezax is currently shielded by `SPELL_SARONITE_BARRIER`.
    #[must_use]
    pub const fn is_vezax_barrier_active_like_cpp(&self) -> bool {
        matches!(self.kind, UlduarExtraBossKindLikeCpp::GeneralVezax) && (self.flags & 0x02) != 0
    }

    /// Advance encounter timers by `diff_ms` at `hp_pct` (`0..=100`).
    pub fn tick_like_cpp(&mut self, diff_ms: u32, hp_pct: u8) -> Vec<BossEncounterActionLikeCpp> {
        use BossSpellTargetLikeCpp::{CurrentVictim, RandomPlayer, SelfUnit};
        if !self.engaged {
            return Vec::new();
        }
        let mut out = Vec::new();

        // Razorscale enters permanent ground Phase 3 at <= 50% HP.
        if self.kind == UlduarExtraBossKindLikeCpp::Razorscale && self.phase < 3 && hp_pct <= 50 {
            self.phase = 3;
            self.timers.retain(|t| t.id == 9);
            self.timers.extend([
                tm(5, 18_000, Some(18_000), 0x04), // Flame Breath
                tm(6, 13_000, Some(14_000), 0x04), // Fuse Armor
                tm(7, 17_000, Some(17_000), 0x04), // Wing Buffet
                tm(8, 22_000, Some(22_000), 0x04), // Devouring Flame
            ]);
        }

        let active_mask = 1u8 << (self.phase.saturating_sub(1).min(7));
        for id in tick_timers(&mut self.timers, diff_ms, active_mask) {
            match (self.kind, id) {
                (UlduarExtraBossKindLikeCpp::Ignis, 1) => {
                    out.push(cast(SPELL_IGNIS_FLAME_JETS_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Ignis, 2) => {
                    out.push(cast(SPELL_IGNIS_SCORCH_LIKE_CPP, CurrentVictim));
                }
                (UlduarExtraBossKindLikeCpp::Ignis, 3) => {
                    out.push(cast(SPELL_IGNIS_SLAG_POT_LIKE_CPP, RandomPlayer));
                }
                (UlduarExtraBossKindLikeCpp::Ignis, 4) => {
                    self.counter = self.counter.saturating_add(1);
                    out.push(trig(SPELL_IGNIS_ACTIVATE_CONSTRUCT_LIKE_CPP, SelfUnit));
                    out.push(trig(SPELL_IGNIS_STRENGTH_LIKE_CPP, SelfUnit));
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_IGNIS_IRON_CONSTRUCT_LIKE_CPP,
                        count: 1,
                    });
                }
                (UlduarExtraBossKindLikeCpp::Razorscale, 1) => {
                    out.push(cast(SPELL_RAZORSCALE_FIREBALL_LIKE_CPP, RandomPlayer));
                }
                (UlduarExtraBossKindLikeCpp::Razorscale, 2 | 8) => {
                    out.push(cast(
                        SPELL_RAZORSCALE_DEVOURING_FLAME_LIKE_CPP,
                        RandomPlayer,
                    ));
                }
                (UlduarExtraBossKindLikeCpp::Razorscale, 3) => {
                    out.push(trig(SPELL_RAZORSCALE_MOLE_MACHINE_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Razorscale, 4) => {
                    let breath = if self.difficulty.is_25_man() {
                        SPELL_RAZORSCALE_FLAME_BREATH_25_LIKE_CPP
                    } else {
                        SPELL_RAZORSCALE_FLAME_BREATH_10_LIKE_CPP
                    };
                    out.push(cast(breath, CurrentVictim));
                    out.push(cast(SPELL_RAZORSCALE_WING_BUFFET_LIKE_CPP, SelfUnit));
                    self.phase = 1;
                }
                (UlduarExtraBossKindLikeCpp::Razorscale, 5) => {
                    let breath = if self.difficulty.is_25_man() {
                        SPELL_RAZORSCALE_FLAME_BREATH_25_LIKE_CPP
                    } else {
                        SPELL_RAZORSCALE_FLAME_BREATH_10_LIKE_CPP
                    };
                    out.push(cast(breath, CurrentVictim));
                }
                (UlduarExtraBossKindLikeCpp::Razorscale, 6) => {
                    out.push(cast(SPELL_RAZORSCALE_FUSE_ARMOR_LIKE_CPP, CurrentVictim));
                }
                (UlduarExtraBossKindLikeCpp::Razorscale, 7) => {
                    out.push(cast(SPELL_RAZORSCALE_WING_BUFFET_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Razorscale, 9) => {
                    out.push(trig(SPELL_ULDUAR_BERSERK_LIKE_CPP, SelfUnit));
                    out.push(trig(SPELL_RAZORSCALE_FIREBOLT_LIKE_CPP, RandomPlayer));
                }
                (UlduarExtraBossKindLikeCpp::AssemblyOfIron, 1) if (self.flags & 0x01) == 0 => {
                    let spell = match self.phase {
                        1 => SPELL_ASSEMBLY_FUSION_PUNCH_LIKE_CPP,
                        2 => SPELL_ASSEMBLY_STATIC_DISRUPTION_LIKE_CPP,
                        _ => SPELL_ASSEMBLY_OVERWHELMING_POWER_LIKE_CPP,
                    };
                    out.push(cast(spell, CurrentVictim));
                }
                (UlduarExtraBossKindLikeCpp::AssemblyOfIron, 2) if (self.flags & 0x02) == 0 => {
                    let spell = match self.phase {
                        1 => SPELL_ASSEMBLY_RUNE_OF_POWER_LIKE_CPP,
                        2 => SPELL_ASSEMBLY_RUNE_OF_DEATH_LIKE_CPP,
                        _ => SPELL_ASSEMBLY_RUNE_OF_SUMMONING_LIKE_CPP,
                    };
                    out.push(cast(spell, RandomPlayer));
                }
                (UlduarExtraBossKindLikeCpp::AssemblyOfIron, 3) if (self.flags & 0x04) == 0 => {
                    let spell = match self.phase {
                        1 => SPELL_ASSEMBLY_CHAIN_LIGHTNING_LIKE_CPP,
                        2 => SPELL_ASSEMBLY_LIGHTNING_WHIRL_LIKE_CPP,
                        _ => SPELL_ASSEMBLY_LIGHTNING_TENDRILS_LIKE_CPP,
                    };
                    out.push(cast(spell, RandomPlayer));
                }
                (UlduarExtraBossKindLikeCpp::Kologarn, 1) => {
                    let spell = match self.flags & 0x03 {
                        0x03 if self.difficulty.is_25_man() => {
                            SPELL_KOLOGARN_TWO_ARM_SMASH_25_LIKE_CPP
                        }
                        0x03 => SPELL_KOLOGARN_TWO_ARM_SMASH_10_LIKE_CPP,
                        0x01 | 0x02 => SPELL_KOLOGARN_ONE_ARM_SMASH_LIKE_CPP,
                        _ => SPELL_KOLOGARN_STONE_SHOUT_LIKE_CPP,
                    };
                    out.push(cast(spell, CurrentVictim));
                }
                (UlduarExtraBossKindLikeCpp::Kologarn, 2) if (self.flags & 0x02) != 0 => {
                    out.push(cast(SPELL_KOLOGARN_STONE_GRIP_LIKE_CPP, RandomPlayer));
                }
                (UlduarExtraBossKindLikeCpp::Kologarn, 3) => {
                    out.push(cast(SPELL_KOLOGARN_FOCUSED_EYEBEAM_LIKE_CPP, RandomPlayer));
                }
                (UlduarExtraBossKindLikeCpp::Kologarn, 4) if (self.flags & 0x01) != 0 => {
                    out.push(cast(SPELL_KOLOGARN_ARM_SWEEP_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Kologarn, 6) => {
                    self.flags |= 0x01;
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_KOLOGARN_LEFT_ARM_LIKE_CPP,
                        count: 1,
                    });
                }
                (UlduarExtraBossKindLikeCpp::Kologarn, 7) => {
                    self.flags |= 0x02;
                    out.push(BossEncounterActionLikeCpp::SummonCreature {
                        entry: NPC_KOLOGARN_RIGHT_ARM_LIKE_CPP,
                        count: 1,
                    });
                }
                (UlduarExtraBossKindLikeCpp::Auriaya, 1) => {
                    out.push(cast(SPELL_AURIAYA_TERRIFYING_SCREECH_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Auriaya, 2) => {
                    out.push(cast(SPELL_AURIAYA_SONIC_SCREECH_LIKE_CPP, CurrentVictim));
                }
                (UlduarExtraBossKindLikeCpp::Auriaya, 3) => {
                    out.push(cast(SPELL_AURIAYA_SENTINEL_BLAST_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Auriaya, 4) => {
                    out.push(cast(SPELL_AURIAYA_SWARMING_GUARDIAN_LIKE_CPP, RandomPlayer));
                }
                (UlduarExtraBossKindLikeCpp::Auriaya, 5) => {
                    self.counter = 9; // 9 Feral Essence lives
                    out.push(trig(SPELL_AURIAYA_ACTIVATE_DEFENDER_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Auriaya, 7) => {
                    out.push(trig(SPELL_AURIAYA_ACTIVATE_DEFENDER_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Hodir, 1) => {
                    out.push(cast(SPELL_HODIR_FLASH_FREEZE_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Hodir, 2) => {
                    out.push(cast(SPELL_HODIR_FREEZE_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Hodir, 3) => {
                    out.push(trig(SPELL_HODIR_ICICLE_LIKE_CPP, RandomPlayer));
                }
                (UlduarExtraBossKindLikeCpp::Hodir, 4) => {
                    let blows = if self.difficulty.is_25_man() {
                        SPELL_HODIR_FROZEN_BLOWS_25_LIKE_CPP
                    } else {
                        SPELL_HODIR_FROZEN_BLOWS_10_LIKE_CPP
                    };
                    out.push(trig(blows, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Hodir, 5) => {
                    self.hard_mode = false; // Rare Cache shattered at 3 min
                }
                (UlduarExtraBossKindLikeCpp::GeneralVezax, 1) => {
                    out.push(cast(SPELL_VEZAX_SHADOW_CRASH_LIKE_CPP, RandomPlayer));
                }
                (UlduarExtraBossKindLikeCpp::GeneralVezax, 2) => {
                    out.push(cast(
                        SPELL_VEZAX_MARK_OF_THE_FACELESS_LIKE_CPP,
                        RandomPlayer,
                    ));
                }
                (UlduarExtraBossKindLikeCpp::GeneralVezax, 3) => {
                    out.push(cast(SPELL_VEZAX_SEARING_FLAMES_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::GeneralVezax, 4) => {
                    out.push(trig(SPELL_VEZAX_SURGE_OF_DARKNESS_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::GeneralVezax, 5) => {
                    out.push(trig(SPELL_VEZAX_SUMMON_VAPORS_LIKE_CPP, SelfUnit));
                    if (self.flags & 0x01) == 0 && !self.hard_mode {
                        self.counter = self.counter.saturating_add(1);
                        if self.counter >= 6 {
                            self.hard_mode = true;
                            self.flags |= 0x02;
                            out.push(trig(SPELL_VEZAX_SUMMON_ANIMUS_LIKE_CPP, SelfUnit));
                            out.push(trig(SPELL_VEZAX_SARONITE_BARRIER_LIKE_CPP, SelfUnit));
                        }
                    }
                }
                (UlduarExtraBossKindLikeCpp::GeneralVezax, 6) => {
                    out.push(trig(SPELL_VEZAX_BERSERK_LIKE_CPP, SelfUnit));
                }
                (UlduarExtraBossKindLikeCpp::Ignis | UlduarExtraBossKindLikeCpp::Kologarn, 5)
                | (UlduarExtraBossKindLikeCpp::AssemblyOfIron, 4)
                | (UlduarExtraBossKindLikeCpp::Auriaya | UlduarExtraBossKindLikeCpp::Hodir, 6) => {
                    out.push(trig(SPELL_ULDUAR_BERSERK_LIKE_CPP, SelfUnit));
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
        self.hard_mode = false;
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
