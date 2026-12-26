// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Spell static data.
//!
//! Issue #227 split the former 7,559-line `spell.rs` by real catalog/store
//! responsibility. Every public type and data contract is unchanged.

mod acquisition;
mod cast_costs;
mod catalog;
mod corrections;
mod proc_sources;
mod resolution;
mod script_names;
mod stores;
mod visuals;

pub use acquisition::*;
pub use cast_costs::*;
pub use catalog::*;
pub use corrections::*;
pub use resolution::*;
pub use script_names::*;
pub use stores::*;
pub use visuals::*;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use std::f32::consts::TAU;

use anyhow::Result;

use tracing::info;

use wow_constants::{PowerType, SpellCastResult};

use wow_entities::PetAuraLikeCpp;

use crate::{
    ConditionEntriesByTypeStore, ConditionsReference,
    conditions::RACEMASK_ALL_PLAYABLE_LIKE_CPP,
    skill::SkillLineAbilityRankRowLikeCpp,
    spell_acquisition::{
        AcquisitionValueDomainLikeCpp, SpellAcquisitionIndeterminateReasonLikeCpp,
    },
};

/// Spell effect types (from SpellEffectType enum)

/// Aura types (from AuraType enum)

/// Selected `Targets` ids from C++ `SharedDefines.h:2627-2777` / `SpellImplicitTargetInfo::_data`.
pub mod implicit_targets {
    pub const TARGET_UNIT_CASTER: u32 = 1;
    pub const TARGET_UNIT_NEARBY_ENEMY: u32 = 2;
    pub const TARGET_UNIT_NEARBY_ALLY: u32 = 3;
    pub const TARGET_UNIT_NEARBY_PARTY: u32 = 4;
    pub const TARGET_UNIT_PET: u32 = 5;
    pub const TARGET_UNIT_TARGET_ENEMY: u32 = 6;
    pub const TARGET_UNIT_SRC_AREA_ENTRY: u32 = 7;
    pub const TARGET_UNIT_DEST_AREA_ENTRY: u32 = 8;
    pub const TARGET_DEST_HOME: u32 = 9;
    pub const TARGET_UNIT_SRC_AREA_ENEMY: u32 = 15;
    pub const TARGET_UNIT_DEST_AREA_ENEMY: u32 = 16;
    pub const TARGET_DEST_DB: u32 = 17;
    pub const TARGET_DEST_CASTER: u32 = 18;
    pub const TARGET_UNIT_CASTER_AREA_PARTY: u32 = 20;
    pub const TARGET_UNIT_TARGET_ALLY: u32 = 21;
    pub const TARGET_SRC_CASTER: u32 = 22;
    pub const TARGET_UNIT_CONE_ENEMY_24: u32 = 24;
    pub const TARGET_UNIT_TARGET_ANY: u32 = 25;
    pub const TARGET_DEST_DYNOBJ_ENEMY: u32 = 28;
    pub const TARGET_DEST_DYNOBJ_ALLY: u32 = 29;
    pub const TARGET_UNIT_SRC_AREA_ALLY: u32 = 30;
    pub const TARGET_UNIT_DEST_AREA_ALLY: u32 = 31;
    pub const TARGET_UNIT_SRC_AREA_PARTY: u32 = 33;
    pub const TARGET_UNIT_DEST_AREA_PARTY: u32 = 34;
    pub const TARGET_UNIT_TARGET_PARTY: u32 = 35;
    pub const TARGET_UNIT_LASTTARGET_AREA_PARTY: u32 = 37;
    pub const TARGET_UNIT_TARGET_CHAINHEAL_ALLY: u32 = 45;
    pub const TARGET_DEST_NEARBY_ENTRY: u32 = 46;
    pub const TARGET_DEST_TARGET_ENEMY: u32 = 53;
    pub const TARGET_UNIT_CONE_180_DEG_ENEMY: u32 = 54;
    pub const TARGET_UNIT_CASTER_AREA_RAID: u32 = 56;
    pub const TARGET_UNIT_TARGET_RAID: u32 = 57;
    pub const TARGET_UNIT_CONE_ALLY: u32 = 59;
    pub const TARGET_UNIT_CONE_ENTRY: u32 = 60;
    pub const TARGET_UNIT_TARGET_AREA_RAID_CLASS: u32 = 61;
    pub const TARGET_DEST_CASTER_GROUND: u32 = 62;
    pub const TARGET_DEST_TARGET_ANY: u32 = 63;
    pub const TARGET_DEST_DYNOBJ_NONE: u32 = 88;
    pub const TARGET_UNIT_CONE_CASTER_TO_DEST_ENEMY: u32 = 104;
    pub const TARGET_DEST_NEARBY_ENTRY_2: u32 = 107;
    pub const TARGET_UNIT_CONE_CASTER_TO_DEST_ENTRY: u32 = 110;
    pub const TARGET_UNIT_SRC_AREA_FURTHEST_ENEMY: u32 = 115;
    pub const TARGET_UNIT_TARGET_ALLY_OR_RAID: u32 = 118;
    pub const TARGET_UNIT_CONE_CASTER_TO_DEST_ALLY: u32 = 136;
    pub const TARGET_DEST_NEARBY_ENTRY_OR_DB: u32 = 142;
}

mod state_1;
mod state_2;
#[allow(unused_imports)]
pub use state_1::*;
#[allow(unused_imports)]
pub use state_2::*;

pub mod attributes {
    /// C++ `SPELL_ATTR0_USES_RANGED_SLOT` (`SharedDefines.h:432`).
    pub const SPELL_ATTR0_USES_RANGED_SLOT: u32 = 0x0000_0002;
    /// C++ `SPELL_ATTR0_ON_NEXT_SWING_NO_DAMAGE` (`SharedDefines.h:433`).
    pub const SPELL_ATTR0_ON_NEXT_SWING_NO_DAMAGE: u32 = 0x0000_0004;
    /// C++ `SPELL_ATTR0_ON_NEXT_SWING` (`SharedDefines.h:441`).
    pub const SPELL_ATTR0_ON_NEXT_SWING: u32 = 0x0000_0400;
    /// C++ `SPELL_ATTR7_BYPASS_NO_RESURRECT_AURA` (`SharedDefines.h:717`).
    pub const SPELL_ATTR7_BYPASS_NO_RESURRECT_AURA: u32 = 0x0800_0000;
    /// C++ `SPELL_ATTR5_NO_REAGENT_COST_WITH_AURA`.
    pub const SPELL_ATTR5_NO_REAGENT_COST_WITH_AURA: u32 = 0x0000_0002;
    /// C++ `SPELL_ATTR5_ALLOW_WHILE_STUNNED` (`SharedDefines.h`).
    pub const SPELL_ATTR5_ALLOW_WHILE_STUNNED: u32 = 0x0000_0008;
    /// C++ `SPELL_ATTR5_EXTRA_INITIAL_PERIOD` (`SharedDefines.h:625`): immediately
    /// fire an initial periodic tick on apply and increase total tick count by 1.
    pub const SPELL_ATTR5_EXTRA_INITIAL_PERIOD: u32 = 0x0000_0200;
    /// C++ `SPELL_ATTR5_SPELL_HASTE_AFFECTS_PERIODIC` (`SharedDefines.h:629`):
    /// scales periodic aura interval by caster `ModCastingSpeed`.
    pub const SPELL_ATTR5_SPELL_HASTE_AFFECTS_PERIODIC: u32 = 0x0000_2000;
    /// C++ `SPELL_ATTR5_ALLOW_WHILE_FLEEING` (`SharedDefines.h`).
    pub const SPELL_ATTR5_ALLOW_WHILE_FLEEING: u32 = 0x0002_0000;
    /// C++ `SPELL_ATTR5_ALLOW_WHILE_CONFUSED` (`SharedDefines.h`).
    pub const SPELL_ATTR5_ALLOW_WHILE_CONFUSED: u32 = 0x0004_0000;
    /// C++ `SPELL_ATTR0_IS_ABILITY` (`SharedDefines.h`).
    pub const SPELL_ATTR0_IS_ABILITY: u32 = 0x0000_0010;
    /// C++ `SPELL_ATTR0_PASSIVE` (`SharedDefines.h`).
    pub const SPELL_ATTR0_PASSIVE: u32 = 0x0000_0040;
    /// C++ `SPELL_ATTR0_ALLOW_CAST_WHILE_DEAD` (`SharedDefines.h:454`).
    pub const SPELL_ATTR0_ALLOW_CAST_WHILE_DEAD: u32 = 0x0080_0000;
    /// C++ `SPELL_ATTR0_DO_NOT_DISPLAY_SPELLBOOK_AURA_ICON_COMBAT_LOG` (`SharedDefines.h`).
    pub const SPELL_ATTR0_DO_NOT_DISPLAY_SPELLBOOK_AURA_ICON_COMBAT_LOG: u32 = 0x0000_0080;
    /// C++ `SPELL_ATTR0_NOT_SHAPESHIFTED` (`SharedDefines.h`).
    pub const SPELL_ATTR0_NOT_SHAPESHIFTED: u32 = 0x0001_0000;
    /// C++ `SPELL_ATTR0_ONLY_INDOORS` (`SharedDefines.h`).
    pub const SPELL_ATTR0_ONLY_INDOORS: u32 = 0x0000_4000;
    /// C++ `SPELL_ATTR0_ONLY_OUTDOORS` (`SharedDefines.h`).
    pub const SPELL_ATTR0_ONLY_OUTDOORS: u32 = 0x0000_8000;
    /// C++ `SPELL_ATTR0_ALLOW_WHILE_MOUNTED` (`SharedDefines.h`).
    pub const SPELL_ATTR0_ALLOW_WHILE_MOUNTED: u32 = 0x0100_0000;
    /// C++ `SPELL_ATTR0_NOT_IN_COMBAT_ONLY_PEACEFUL` (`SharedDefines.h`).
    pub const SPELL_ATTR0_NOT_IN_COMBAT_ONLY_PEACEFUL: u32 = 0x1000_0000;
    /// C++ `SPELL_ATTR0_NO_ACTIVE_DEFENSE` (`SharedDefines.h:452`): spell cannot
    /// be dodged, parried, or blocked (`Unit::MeleeSpellHitResult`, `Unit.cpp:2528`).
    pub const SPELL_ATTR0_NO_ACTIVE_DEFENSE: u32 = 0x0020_0000;
    /// C++ `SPELL_ATTR0_NO_IMMUNITIES` (`SharedDefines.h:460`).
    pub const SPELL_ATTR0_NO_IMMUNITIES: u32 = 0x2000_0000;
    /// C++ `SPELL_ATTR0_PROC_FAILURE_BURNS_CHARGE` (`SharedDefines.h:431`).
    pub const SPELL_ATTR0_PROC_FAILURE_BURNS_CHARGE: u32 = 0x0000_0001;
    /// C++ `SPELL_ATTR0_NO_AURA_CANCEL` (`SharedDefines.h`).
    pub const SPELL_ATTR0_NO_AURA_CANCEL: u32 = 0x8000_0000;

    /// C++ `SPELL_ATTR1_IS_CHANNELLED` (`SharedDefines.h`).
    pub const SPELL_ATTR1_IS_CHANNELLED: u32 = 0x0000_0004;
    /// C++ `SPELL_ATTR1_NO_THREAT` (`SharedDefines.h`).
    pub const SPELL_ATTR1_NO_THREAT: u32 = 0x0000_0400;

    /// C++ `SPELL_ATTR1_IS_SELF_CHANNELLED` (`SharedDefines.h`).
    pub const SPELL_ATTR1_IS_SELF_CHANNELLED: u32 = 0x0000_0040;
    /// C++ `SPELL_ATTR1_NO_REFLECTION` (`SharedDefines.h:475`).
    pub const SPELL_ATTR1_NO_REFLECTION: u32 = 0x0000_0080;
    /// C++ `SPELL_ATTR1_NO_AUTOCAST_AI` (`SharedDefines.h`).
    pub const SPELL_ATTR1_NO_AUTOCAST_AI: u32 = 0x0002_0000;
    /// C++ `SPELL_ATTR1_DISCOUNT_POWER_ON_MISS` (`SharedDefines.h:495`):
    /// runs `SpellModOp::PowerCostOnMiss` when the primary target misses (`Spell.cpp:5401-5415`).
    pub const SPELL_ATTR1_DISCOUNT_POWER_ON_MISS: u32 = 0x0800_0000;
    /// C++ `SPELL_ATTR1_NO_AURA_ICON` (`SharedDefines.h`).
    pub const SPELL_ATTR1_NO_AURA_ICON: u32 = 0x1000_0000;
    /// C++ `SPELL_ATTR7_ALWAYS_CAST_LOG` (`SharedDefines.h`).
    pub const SPELL_ATTR7_ALWAYS_CAST_LOG: u32 = 0x8000_0000;
    /// C++ `SPELL_ATTR8_PERIODIC_CAN_CRIT` (`SharedDefines.h:736`): enables
    /// periodic damage/heal/leech aura ticks to critically strike unless
    /// `SPELL_ATTR2_CANT_CRIT` is also set.
    pub const SPELL_ATTR8_PERIODIC_CAN_CRIT: u32 = 0x0000_0200;
    /// C++ `SPELL_ATTR8_AURA_POINTS_ON_CLIENT` (`SharedDefines.h`).
    pub const SPELL_ATTR8_AURA_POINTS_ON_CLIENT: u32 = 0x0000_1000;
    /// C++ `SPELL_ATTR8_HASTE_AFFECTS_DURATION` (`SharedDefines.h:744`):
    /// scales aura duration by caster `ModCastingSpeed` (`SpellAuras.cpp:915-916`).
    pub const SPELL_ATTR8_HASTE_AFFECTS_DURATION: u32 = 0x0002_0000;
    /// C++ `SPELL_ATTR8_MELEE_HASTE_AFFECTS_PERIODIC` (`SharedDefines.h:749`):
    /// scales periodic aura interval by caster `ModHaste`.
    pub const SPELL_ATTR8_MELEE_HASTE_AFFECTS_PERIODIC: u32 = 0x0040_0000;
    /// C++ `SPELL_ATTR2_ALLOW_DEAD_TARGET` (`SharedDefines.h`).
    pub const SPELL_ATTR2_ALLOW_DEAD_TARGET: u32 = 0x0000_0001;
    /// C++ `SPELL_ATTR2_IGNORE_LINE_OF_SIGHT` (`SharedDefines.h:507`).
    pub const SPELL_ATTR2_IGNORE_LINE_OF_SIGHT: u32 = 0x0000_0004;
    /// C++ `SPELL_ATTR2_AUTO_REPEAT` (`SharedDefines.h:510`).
    pub const SPELL_ATTR2_AUTO_REPEAT: u32 = 0x0000_0020;
    /// C++ `SPELL_ATTR2_CHAIN_FROM_CASTER` (`SharedDefines.h:517`).
    pub const SPELL_ATTR2_CHAIN_FROM_CASTER: u32 = 0x0000_1000;
    /// C++ `SPELL_ATTR5_MELEE_CHAIN_TARGETING` (`SharedDefines.h:628`).
    pub const SPELL_ATTR5_MELEE_CHAIN_TARGETING: u32 = 0x0000_1000;
    /// C++ `SPELL_ATTR5_TREAT_AS_AREA_EFFECT` (`SharedDefines.h:631`).
    pub const SPELL_ATTR5_TREAT_AS_AREA_EFFECT: u32 = 0x0000_8000;
    /// C++ `SPELL_ATTR7_TREAT_AS_NPC_AOE` (`SharedDefines.h:716`).
    pub const SPELL_ATTR7_TREAT_AS_NPC_AOE: u32 = 0x0400_0000;
    /// C++ `SPELL_ATTR2_ALLOW_WHILE_NOT_SHAPESHIFTED_CASTER_FORM` (`SharedDefines.h`).
    pub const SPELL_ATTR2_ALLOW_WHILE_NOT_SHAPESHIFTED_CASTER_FORM: u32 = 0x0008_0000;
    /// C++ `SPELL_ATTR2_NO_INITIAL_THREAT` (`SharedDefines.h`).
    pub const SPELL_ATTR2_NO_INITIAL_THREAT: u32 = 0x0040_0000;
    /// C++ `SPELL_ATTR2_PROC_COOLDOWN_ON_FAILURE` (`SharedDefines.h:528`).
    pub const SPELL_ATTR2_PROC_COOLDOWN_ON_FAILURE: u32 = 0x0080_0000;
    /// C++ `SPELL_ATTR2_NO_SCHOOL_IMMUNITIES` (`SharedDefines.h:531`).
    pub const SPELL_ATTR2_NO_SCHOOL_IMMUNITIES: u32 = 0x0400_0000;
    /// C++ `SPELL_ATTR2_CANT_CRIT` (`SharedDefines.h:534`).
    pub const SPELL_ATTR2_CANT_CRIT: u32 = 0x2000_0000;
    /// C++ `SPELL_ATTR3_NO_AVOIDANCE` (`SharedDefines.h:548`).
    pub const SPELL_ATTR3_NO_AVOIDANCE: u32 = 0x0000_0040;
    /// C++ `SPELL_ATTR3_NOT_A_PROC` (`SharedDefines.h:551`).
    pub const SPELL_ATTR3_NOT_A_PROC: u32 = 0x0000_0200;
    /// C++ `SPELL_ATTR3_SUPPRESS_CASTER_PROCS` (`SharedDefines.h:558`).
    pub const SPELL_ATTR3_SUPPRESS_CASTER_PROCS: u32 = 0x0001_0000;
    /// C++ `SPELL_ATTR3_SUPPRESS_TARGET_PROCS` (`SharedDefines.h:559`).
    pub const SPELL_ATTR3_SUPPRESS_TARGET_PROCS: u32 = 0x0002_0000;
    /// C++ `SPELL_ATTR3_ALWAYS_HIT` (`SharedDefines.h:560`).
    pub const SPELL_ATTR3_ALWAYS_HIT: u32 = 0x0004_0000;
    /// C++ `SPELL_ATTR3_TREAT_AS_PERIODIC` (`SharedDefines.h:567`).
    pub const SPELL_ATTR3_TREAT_AS_PERIODIC: u32 = 0x0200_0000;
    /// C++ `SPELL_ATTR3_CAN_PROC_FROM_PROCS` (`SharedDefines.h`).
    pub const SPELL_ATTR3_CAN_PROC_FROM_PROCS: u32 = 0x0400_0000;
    /// C++ `SPELL_ATTR3_IGNORE_CASTER_MODIFIERS` (`SharedDefines.h:571`):
    /// `Unit::SpellDamagePctDone`/`SpellHealingPctDone` return `1.0f`.
    pub const SPELL_ATTR3_IGNORE_CASTER_MODIFIERS: u32 = 0x2000_0000;
    /// C++ `SPELL_ATTR6_DO_NOT_CONSUME_RESOURCES` (`SharedDefines.h:658`).
    pub const SPELL_ATTR6_DO_NOT_CONSUME_RESOURCES: u32 = 0x0000_0020;
    /// C++ `SPELL_ATTR6_NO_PUSHBACK` (`SharedDefines.h:668`).
    pub const SPELL_ATTR6_NO_PUSHBACK: u32 = 0x0000_8000;
    /// C++ `SPELL_ATTR6_IGNORE_CASTER_DAMAGE_MODIFIERS` (`SharedDefines.h:682`):
    /// `Unit::SpellDamagePctDone` returns `1.0f`.
    pub const SPELL_ATTR6_IGNORE_CASTER_DAMAGE_MODIFIERS: u32 = 0x2000_0000;
    /// C++ `SPELL_ATTR6_IGNORE_HEALING_MODIFIERS` (`SharedDefines.h:680`):
    /// `Unit::SpellHealingPctDone` returns `1.0f`.
    pub const SPELL_ATTR6_IGNORE_HEALING_MODIFIERS: u32 = 0x0800_0000;
    /// C++ `SPELL_ATTR6_ABSORB_CANNOT_BE_IGNORE` (`SharedDefines.h:675`): an
    /// absorb that `SPELL_AURA_MOD_TARGET_ABSORB_SCHOOL` cannot reduce.
    pub const SPELL_ATTR6_ABSORB_CANNOT_BE_IGNORE: u32 = 0x0040_0000;
    /// C++ `SPELL_ATTR0_ONLY_STEALTHED` (`SharedDefines.h:448`).
    pub const SPELL_ATTR0_ONLY_STEALTHED: u32 = 0x0002_0000;
    /// C++ `SPELL_ATTR1_DISPEL_ALL_STACKS` (`SharedDefines.h:498`): a single
    /// dispel/spellsteal roll strips every stack/charge of this aura at once.
    pub const SPELL_ATTR1_DISPEL_ALL_STACKS: u32 = 0x4000_0000;
    /// C++ `SPELL_ATTR7_ALLOW_SPELL_REFLECTION` (`SharedDefines.h:690`).
    pub const SPELL_ATTR7_ALLOW_SPELL_REFLECTION: u32 = 0x0000_0001;
    /// C++ `SPELL_ATTR7_NO_TARGET_DURATION_MOD` (`SharedDefines.h:691`):
    /// prevents `WorldObject::ModSpellDuration` from altering duration (`Object.cpp:2410`).
    pub const SPELL_ATTR7_NO_TARGET_DURATION_MOD: u32 = 0x0000_0002;
    /// C++ `SPELL_ATTR7_DISPEL_REMOVES_CHARGES` (`SharedDefines.h:700`):
    /// dispel/spellsteal removes charges rather than stacks.
    pub const SPELL_ATTR7_DISPEL_REMOVES_CHARGES: u32 = 0x0000_0400;
    /// C++ `SPELL_ATTR7_DONT_CAUSE_SPELL_PUSHBACK` (`SharedDefines.h:696`).
    pub const SPELL_ATTR7_DONT_CAUSE_SPELL_PUSHBACK: u32 = 0x0000_0040;
    /// C++ `SPELL_ATTR7_NO_ATTACK_MISS` (`SharedDefines.h:715`).
    /// C++ `SPELL_ATTR7_DISABLE_AURA_WHILE_DEAD` (`SharedDefines.h:692`,
    /// checked by `UnitAura::FillTargetMap`, `SpellAuras.cpp:2495`).
    pub const SPELL_ATTR7_DISABLE_AURA_WHILE_DEAD: u32 = 0x0000_0004;
    pub const SPELL_ATTR7_NO_ATTACK_MISS: u32 = 0x0200_0000;
    /// C++ `SPELL_ATTR7_REFLECTION_ONLY_DEFENDS` (`SharedDefines.h:719`).
    pub const SPELL_ATTR7_REFLECTION_ONLY_DEFENDS: u32 = 0x2000_0000;
    /// C++ `SPELL_ATTR7_CAN_PROC_FROM_SUPPRESSED_TARGET_PROCS` (`SharedDefines.h:720`).
    pub const SPELL_ATTR7_CAN_PROC_FROM_SUPPRESSED_TARGET_PROCS: u32 = 0x4000_0000;
    /// C++ `SPELL_ATTR8_TARGET_PROCS_ON_CASTER` (`SharedDefines.h:741`).
    pub const SPELL_ATTR8_TARGET_PROCS_ON_CASTER: u32 = 0x0000_4000;
    /// C++ `SPELL_ATTR8_ENFORCE_IN_COMBAT_RESSURECTION_LIMIT` (`SharedDefines.h:750`,
    /// checked in `SpellInfo::CheckTarget`, `SpellInfo.cpp:2320-2325`).
    pub const SPELL_ATTR8_ENFORCE_IN_COMBAT_RESSURECTION_LIMIT: u32 = 0x0080_0000;
    /// C++ `SPELL_ATTR12_ENABLE_PROCS_FROM_SUPPRESSED_CASTER_PROCS` (`SharedDefines.h:875`).
    pub const SPELL_ATTR12_ENABLE_PROCS_FROM_SUPPRESSED_CASTER_PROCS: u32 = 0x0000_0001;
    /// C++ `SPELL_ATTR12_CAN_PROC_FROM_SUPPRESSED_CASTER_PROCS` (`SharedDefines.h:876`).
    pub const SPELL_ATTR12_CAN_PROC_FROM_SUPPRESSED_CASTER_PROCS: u32 = 0x0000_0002;
    /// C++ `SPELL_ATTR9_SPECIAL_DELAY_CALCULATION` (`SharedDefines.h:768`):
    /// missile `Speed` is a fixed delay in seconds rather than yards/sec.
    pub const SPELL_ATTR9_SPECIAL_DELAY_CALCULATION: u32 = 0x0000_0010;
    /// C++ `SPELL_ATTR4_AURA_EXPIRES_OFFLINE` (`SharedDefines.h`).
    pub const SPELL_ATTR4_AURA_EXPIRES_OFFLINE: u32 = 0x0000_0004;
    /// C++ `SPELL_ATTR4_NO_HELPFUL_THREAT` (`SharedDefines.h`).
    pub const SPELL_ATTR4_NO_HELPFUL_THREAT: u32 = 0x0000_0008;
    /// C++ `SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS` (`SharedDefines.h:587`),
    /// read by `Unit::SpellDamageBonusTaken` (`Unit.cpp:6798`).
    pub const SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS: u32 = 0x0000_0100;
    /// C++ `SPELL_ATTR4_NO_HARMFUL_THREAT` (`SharedDefines.h`).
    pub const SPELL_ATTR4_NO_HARMFUL_THREAT: u32 = 0x0000_0010;
    /// C++ `SPELL_ATTR4_CANNOT_BE_STOLEN` (`SharedDefines.h:585`).
    pub const SPELL_ATTR4_CANNOT_BE_STOLEN: u32 = 0x0000_0040;
    /// C++ `SPELL_ATTR4_REACTIVE_DAMAGE_PROC` (`SharedDefines.h:593`): damage
    /// from spells carrying this attribute does not break auras with
    /// `SpellAuraInterruptFlags::Damage`.
    pub const SPELL_ATTR4_REACTIVE_DAMAGE_PROC: u32 = 0x0000_4000;
    pub const SPELL_ATTR4_USE_FACING_FROM_SPELL: u32 = 0x8000_0000;
}

pub mod shapeshift_form_flags {
    /// C++ `SpellShapeshiftFormFlags::Stance` (`DBCEnums.h`).
    pub const STANCE: i32 = 0x0000_0001;
    /// C++ `SpellShapeshiftFormFlags::CanOnlyCastShapeshiftSpells` (`DBCEnums.h`).
    pub const CAN_ONLY_CAST_SHAPESHIFT_SPELLS: i32 = 0x0000_0400;
}

/// Constants used by C++ `Spell::CheckCast`, `Spell::CheckRange`,
/// movement/damage cast interruption, and channel pushback
/// (`SpellDefines.h`, `SpellInfo.h`, `SharedDefines.h`).
pub mod cast_prerequisites {
    /// C++ `SpellInterruptFlags::Movement` (`SpellDefines.h:55`).
    pub const SPELL_INTERRUPT_FLAG_MOVEMENT: u32 = 0x0000_0001;
    /// C++ `SpellInterruptFlags::DamagePushbackPlayerOnly` (`SpellDefines.h:56`).
    pub const SPELL_INTERRUPT_FLAG_DAMAGE_PUSHBACK_PLAYER_ONLY: u32 = 0x0000_0002;
    /// C++ `SpellInterruptFlags::DamageCancelsPlayerOnly` (`SpellDefines.h:59`).
    pub const SPELL_INTERRUPT_FLAG_DAMAGE_CANCELS_PLAYER_ONLY: u32 = 0x0000_0010;
    /// C++ `SpellInterruptFlags::ZeroDamageCancels` (`SpellDefines.h:63`).
    pub const SPELL_INTERRUPT_FLAG_ZERO_DAMAGE_CANCELS: u32 = 0x0000_0100;
    /// C++ `SpellInterruptFlags::DamagePushback` (`SpellDefines.h:64`).
    pub const SPELL_INTERRUPT_FLAG_DAMAGE_PUSHBACK: u32 = 0x0000_0200;
    /// C++ `SpellInterruptFlags::DamageCancels` (`SpellDefines.h:65`).
    pub const SPELL_INTERRUPT_FLAG_DAMAGE_CANCELS: u32 = 0x0000_0400;
    /// C++ `SpellAuraInterruptFlags::Moving` (`SpellDefines.h:76`).
    pub const SPELL_AURA_INTERRUPT_FLAG_MOVING: u32 = 0x0000_0008;
    /// C++ `SpellAuraInterruptFlags::DamageChannelDuration` (`SpellDefines.h:87`).
    pub const SPELL_AURA_INTERRUPT_FLAG_DAMAGE_CHANNEL_DURATION: u32 = 0x0000_4000;
    /// C++ `SPELL_RANGE_MELEE` (`SpellInfo.h`).
    pub const SPELL_RANGE_MELEE: u8 = 1;
    /// C++ `SPELL_RANGE_RANGED` (`SpellInfo.h`).
    pub const SPELL_RANGE_RANGED: u8 = 2;
    /// C++ `SPELL_FACING_FLAG_INFRONT` (`SpellInfo.h`).
    pub const SPELL_FACING_FLAG_INFRONT: u8 = 1;
    /// C++ `SPELL_PREVENTION_TYPE_SILENCE` (`SharedDefines.h`).
    pub const SPELL_PREVENTION_TYPE_SILENCE: u32 = 1;
    /// C++ `SPELL_PREVENTION_TYPE_PACIFY` (`SharedDefines.h`).
    pub const SPELL_PREVENTION_TYPE_PACIFY: u32 = 2;
    /// C++ `SPELL_PREVENTION_TYPE_NO_ACTIONS` (`SharedDefines.h`).
    pub const SPELL_PREVENTION_TYPE_NO_ACTIONS: u32 = 4;
}

/// C++ `DispelType` & `SpellInfo::GetDispelMask` (`SharedDefines.h:2590-2606`).
pub mod dispel_types {
    pub const DISPEL_NONE: u32 = 0;
    pub const DISPEL_MAGIC: u32 = 1;
    pub const DISPEL_CURSE: u32 = 2;
    pub const DISPEL_DISEASE: u32 = 3;
    pub const DISPEL_POISON: u32 = 4;
    pub const DISPEL_STEALTH: u32 = 5;
    pub const DISPEL_INVISIBILITY: u32 = 6;
    pub const DISPEL_ALL: u32 = 7;
    pub const DISPEL_SPE_NPC_ONLY: u32 = 8;
    pub const DISPEL_ENRAGE: u32 = 9;

    pub const DISPEL_ALL_MASK: u32 =
        (1 << DISPEL_MAGIC) | (1 << DISPEL_CURSE) | (1 << DISPEL_DISEASE) | (1 << DISPEL_POISON);

    /// C++ `SpellInfo::GetDispelMask(DispelType)` (`SpellInfo.cpp`).
    pub const fn dispel_mask_for_type_like_cpp(dispel_type: u32) -> u32 {
        if dispel_type == DISPEL_ALL {
            DISPEL_ALL_MASK
        } else if dispel_type < 32 {
            1u32 << dispel_type
        } else {
            0
        }
    }
}

pub mod aura_types;
pub mod spell_effect_types;
#[cfg(test)]
#[path = "../spell_tests.rs"]
mod tests;
