// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `Guardian::InitStatsForLevel` (`Pet.cpp:840-1095`),
//! `Guardian::InitStats` (`TemporarySummon.cpp:521-531`), and
//! `Guardian::InitSummon` -> `Player::CharmSpellInitialize`
//! (`TemporarySummon.cpp:533-543`, `Player.cpp:21242-21266`, Wave P2.201 / `#48`).

use std::time::Instant;

use wow_constants::unit::{PowerType, WeaponAttackType};
use wow_core::ObjectGuid;
use wow_data::{
    CreatureBaseStatsStoreLikeCpp, CreatureDifficultyRecordLikeCpp,
    CreatureTemplateLifecycleRecordLikeCpp, PetDefaultSpellStoreLikeCpp,
    PetFamilySpellStoreLikeCpp, PetLevelupSpellStoreLikeCpp,
};
use wow_entities::{
    ACT_ENABLED_LIKE_CPP, AuraApplicationLikeCpp, BASE_ATTACK_TIME_LIKE_CPP,
    COMMAND_FOLLOW_LIKE_CPP, CharmInfoState, Creature, CreatureCombatLogStatsLikeCpp,
    MAX_SPELL_CHARM, MAX_UNIT_ACTION_BAR_INDEX, PET_XP_FACTOR, Pet, PetType, Player, ReactState,
    make_unit_action_button_like_cpp,
};
use wow_packet::packets::pet::PetSpellsMessage;

/// C++ `Guardian::InitStatsForLevel` class guardian creature entries (`Pet.cpp:960-1068`).
pub const NPC_WATER_ELEMENTAL_LIKE_CPP: u32 = 510;
pub const NPC_FORCE_OF_NATURE_LIKE_CPP: u32 = 1_964;
pub const NPC_EARTH_ELEMENTAL_LIKE_CPP: u32 = 15_352;
pub const NPC_FIRE_ELEMENTAL_LIKE_CPP: u32 = 15_438;
pub const NPC_SHADOWFIEND_LIKE_CPP: u32 = 19_668;
pub const NPC_VENOMOUS_SNAKE_LIKE_CPP: u32 = 19_833;
pub const NPC_VIPER_SNAKE_LIKE_CPP: u32 = 19_921;
pub const NPC_EBON_GARGOYLE_LIKE_CPP: u32 = 27_829;
pub const NPC_BLOODWORM_LIKE_CPP: u32 = 28_017;
pub const NPC_FERAL_SPIRIT_LIKE_CPP: u32 = 29_264;
pub const NPC_MIRROR_IMAGE_LIKE_CPP: u32 = 31_216;

/// C++ Shaman Feral Spirit passive (`Pet.cpp:1034-1035`): Spirit Hunt (heals wolf & master for 150% dmg).
pub const SPELL_SPIRIT_HUNT_LIKE_CPP: i32 = 58_877;

/// Owner combat-stat snapshot captured once before scaling one or more guardians.
#[derive(Debug, Clone, Copy, Default)]
pub struct OwnerGuardianStatSnapshotLikeCpp {
    pub display_id: u32,
    pub armor: i32,
    pub stamina: i32,
    pub attack_power: f32,
    pub fire_spell_power: i32,
    pub nature_spell_power: i32,
    pub frost_spell_power: i32,
    pub shadow_spell_power: i32,
}

impl OwnerGuardianStatSnapshotLikeCpp {
    pub fn from_player(player: &Player) -> Self {
        let stats = player.effective_combat_stats_like_cpp();
        let base_sp = stats.spell_power;
        Self {
            display_id: player.unit().data().display_id.max(0) as u32,
            armor: stats.armor.max(0),
            stamina: stats.stats[2].max(0),
            attack_power: player.total_attack_power_like_cpp().max(0.0),
            // School indices: Fire=2, Nature=3, Frost=4, Shadow=5 (`SharedDefines.h`).
            fire_spell_power: base_sp.saturating_add(stats.mod_damage_done_pos[2]).max(0),
            nature_spell_power: base_sp.saturating_add(stats.mod_damage_done_pos[3]).max(0),
            frost_spell_power: base_sp.saturating_add(stats.mod_damage_done_pos[4]).max(0),
            shadow_spell_power: base_sp.saturating_add(stats.mod_damage_done_pos[5]).max(0),
        }
    }

    pub(super) fn from_creature(creature: &Creature) -> Self {
        let cl = creature.combat_log_stats_like_cpp();
        let sp = cl.spell_power.max(0);
        Self {
            display_id: creature.unit().data().display_id.max(0) as u32,
            armor: cl.armor.max(0),
            stamina: 0,
            attack_power: cl.attack_power.max(0) as f32,
            fire_spell_power: sp,
            nature_spell_power: sp,
            frost_spell_power: sp,
            shadow_spell_power: sp,
        }
    }
}

/// Output summary of [`init_guardian_stats_for_level_like_cpp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GuardianInitStatsResultLikeCpp {
    pub max_health: u64,
    pub max_mana: i32,
    pub armor: i32,
    pub bonus_spell_damage: i32,
    pub min_damage: u32,
    pub max_damage: u32,
    pub base_attack_time_ms: u32,
    pub display_id_override: Option<u32>,
}

/// Apply C++ `Guardian::InitStatsForLevel(uint8 petlevel)` (`Pet.cpp:840-1095`)
/// to a newly summoned guardian `Creature` (all 10 WotLK class guardians +
/// `CreatureBaseStats` default).
pub(super) fn init_guardian_stats_for_level_like_cpp(
    creature: &mut Creature,
    pet_level: u8,
    owner: &OwnerGuardianStatSnapshotLikeCpp,
    template: Option<&CreatureTemplateLifecycleRecordLikeCpp>,
    base_stats_store: Option<&CreatureBaseStatsStoreLikeCpp>,
) -> GuardianInitStatsResultLikeCpp {
    let lvl_u32 = u32::from(pet_level.max(1));
    let lvl_f32 = f32::from(pet_level.max(1));
    let unit_class = template.map_or(1, |t| t.unit_class.max(1));
    let entry = creature.entry();

    let diff_rec = CreatureDifficultyRecordLikeCpp::default_fallback_like_cpp();
    let base_rec = base_stats_store.map(|s| s.get_like_cpp(pet_level.max(1), unit_class));
    let mut create_health = base_rec
        .map(|r| r.generate_health_like_cpp(&diff_rec))
        .filter(|&hp| hp > 0)
        .unwrap_or_else(|| lvl_u32.saturating_mul(50).max(100));
    let mut create_mana = base_rec
        .map(|r| r.generate_mana_like_cpp(&diff_rec) as i32)
        .unwrap_or(0);
    let mut armor = (lvl_u32.saturating_mul(50)) as i32;
    let mut bonus_spell_damage = 0_i32;
    let mut base_attack_time_ms = BASE_ATTACK_TIME_LIKE_CPP;
    let mut min_dmg = (lvl_f32 - (lvl_u32 / 4) as f32).max(1.0);
    let mut max_dmg = (lvl_f32 + (lvl_u32 / 4) as f32).max(min_dmg);
    let mut display_id_override = None;

    match entry {
        NPC_WATER_ELEMENTAL_LIKE_CPP => {
            // `Pet.cpp:962-966`: Mage Water Elemental
            bonus_spell_damage = (owner.frost_spell_power as f32 * 0.33) as i32;
            if create_mana == 0 {
                create_mana = (28 + 30 * lvl_u32) as i32;
            }
        }
        NPC_FORCE_OF_NATURE_LIKE_CPP => {
            // `Pet.cpp:967-975`: Druid Force of Nature (Treants)
            create_health = 30 + 30 * lvl_u32;
            let bonus = owner.nature_spell_power as f32 * 0.15;
            min_dmg = (lvl_f32 * 2.5 - (lvl_u32 / 2) as f32 + bonus).max(1.0);
            max_dmg = (lvl_f32 * 2.5 + (lvl_u32 / 2) as f32 + bonus).max(min_dmg);
        }
        NPC_EARTH_ELEMENTAL_LIKE_CPP => {
            // `Pet.cpp:976-983`: Shaman Earth Elemental
            create_health = 100 + 120 * lvl_u32;
            min_dmg = (lvl_f32 - (lvl_u32 / 4) as f32).max(1.0);
            max_dmg = (lvl_f32 + (lvl_u32 / 4) as f32).max(min_dmg);
        }
        NPC_FIRE_ELEMENTAL_LIKE_CPP => {
            // `Pet.cpp:984-995`: Shaman Fire Elemental
            create_health = 40 * lvl_u32;
            create_mana = (28 + 10 * lvl_u32) as i32;
            bonus_spell_damage = (owner.fire_spell_power as f32 * 0.5) as i32;
            min_dmg = (lvl_u32 * 4 - lvl_u32).max(1) as f32;
            max_dmg = (lvl_u32 * 4 + lvl_u32).max(1) as f32;
        }
        NPC_SHADOWFIEND_LIKE_CPP => {
            // `Pet.cpp:996-1008`: Priest Shadowfiend
            create_mana = (28 + 10 * lvl_u32) as i32;
            create_health = 28 + 30 * lvl_u32;
            let bonus_dmg = (owner.shadow_spell_power as f32 * 0.3) as i32;
            min_dmg = ((lvl_u32 * 4 - lvl_u32) as i32 + bonus_dmg).max(1) as f32;
            max_dmg = ((lvl_u32 * 4 + lvl_u32) as i32 + bonus_dmg).max(1) as f32;
        }
        NPC_VENOMOUS_SNAKE_LIKE_CPP => {
            // `Pet.cpp:1009-1014`: Hunter Snake Trap - Venomous Snake
            min_dmg = ((lvl_u32 / 2) as i32 - 25).max(1) as f32;
            max_dmg = ((lvl_u32 / 2) as i32 - 18).max(1) as f32;
        }
        NPC_VIPER_SNAKE_LIKE_CPP => {
            // `Pet.cpp:1015-1020`: Hunter Snake Trap - Viper
            min_dmg = ((lvl_u32 / 2) as i32 - 10).max(1) as f32;
            max_dmg = (lvl_u32 / 2).max(1) as f32;
        }
        NPC_FERAL_SPIRIT_LIKE_CPP => {
            // `Pet.cpp:1021-1037`: Shaman Feral Spirit (Spirit Wolves)
            let bonus_stamina = (owner.stamina as f32 * 0.3) as u32;
            create_health = (30 * lvl_u32).saturating_add(bonus_stamina.saturating_mul(10));
            // Wolf attack speed is 1.5s (`Pet.cpp:1026-1027`).
            base_attack_time_ms = 1_500;
            min_dmg = (lvl_u32 * 4 - lvl_u32).max(1) as f32;
            max_dmg = (lvl_u32 * 4 + lvl_u32).max(1) as f32;
            armor = (owner.armor as f32 * 0.35) as i32;
            // Apply passive Spirit Hunt (`58877`) once (`Pet.cpp:1034-1035`).
            let wolf_guid = creature.guid();
            let auras = &mut creature.unit_mut().subsystems_mut().auras;
            let has_spirit_hunt = auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_SPIRIT_HUNT_LIKE_CPP);
            if !has_spirit_hunt {
                auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                    spell_id: SPELL_SPIRIT_HUNT_LIKE_CPP,
                    difficulty_id: 0,
                    caster_guid: wolf_guid,
                    slot: 0,
                    duration_total: -1,
                    duration_remaining: -1,
                    stack_count: 1,
                    aura_flags: 0x09,
                    effect_mask: 1,
                    aura_interrupt_flags: 0,
                    aura_interrupt_flags2: 0,
                    represented_effect: None,
                    represented_amount: 150,
                    represented_effect_amounts: Vec::new(),
                    represented_misc_value: None,
                    represented_multiplier: 1.0,
                    applied_at: Instant::now(),
                });
            }
        }
        NPC_MIRROR_IMAGE_LIKE_CPP => {
            // `Pet.cpp:1038-1048`: Mage Mirror Image
            bonus_spell_damage = (owner.frost_spell_power as f32 * 0.33) as i32;
            if owner.display_id != 0 {
                display_id_override = Some(owner.display_id);
            }
            create_mana = (28 + 30 * lvl_u32) as i32;
            create_health = 28 + 10 * lvl_u32;
        }
        NPC_EBON_GARGOYLE_LIKE_CPP => {
            // `Pet.cpp:1049-1060`: Death Knight Ebon Gargoyle
            create_mana = (28 + 10 * lvl_u32) as i32;
            create_health = 28 + 30 * lvl_u32;
            bonus_spell_damage = (owner.attack_power * 0.5) as i32;
            min_dmg = (lvl_f32 - (lvl_u32 / 4) as f32).max(1.0);
            max_dmg = (lvl_f32 + (lvl_u32 / 4) as f32).max(min_dmg);
        }
        NPC_BLOODWORM_LIKE_CPP => {
            // `Pet.cpp:1061-1068`: Death Knight Bloodworms
            create_health = (4 * lvl_u32).max(1);
            bonus_spell_damage = (owner.attack_power * 0.006) as i32;
            min_dmg = (lvl_u32 as i32 - 30 - (lvl_u32 / 4) as i32).max(1) as f32;
            max_dmg = (lvl_u32 as i32 - 30 + (lvl_u32 / 4) as i32).max(1) as f32;
        }
        _ => {
            // `Pet.cpp:1069-1084`: default `CreatureBaseStats::GenerateBaseDamage`
            if let Some(rec) = base_rec {
                let base_dmg = rec.generate_base_damage_like_cpp(&diff_rec);
                if base_dmg > 0.0 {
                    min_dmg = base_dmg.max(1.0);
                    max_dmg = (base_dmg * 1.5).max(min_dmg);
                }
            }
        }
    }

    let max_health = u64::from(create_health.max(1));
    let min_u32 = (min_dmg.round() as u32).max(1);
    let max_u32 = (max_dmg.round() as u32).max(min_u32);

    let unit = creature.unit_mut();
    unit.set_level(pet_level.max(1));
    unit.set_max_health(max_health);
    unit.set_health(max_health);
    unit.set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, base_attack_time_ms);
    unit.set_base_attack_time_like_cpp(WeaponAttackType::OffAttack, BASE_ATTACK_TIME_LIKE_CPP);
    unit.set_base_attack_time_like_cpp(WeaponAttackType::RangedAttack, BASE_ATTACK_TIME_LIKE_CPP);
    if create_mana > 0 {
        unit.set_create_mana_like_cpp(create_mana);
        unit.set_display_power(PowerType::Mana);
        unit.set_max_power(PowerType::Mana, create_mana);
        unit.set_power(PowerType::Mana, create_mana);
    }
    creature.ai_ownership_mut().min_damage = min_u32;
    creature.ai_ownership_mut().max_damage = max_u32;
    creature.set_combat_log_stats_like_cpp(CreatureCombatLogStatsLikeCpp {
        attack_power: 0,
        ranged_attack_power: 0,
        spell_power: bonus_spell_damage,
        armor,
    });

    GuardianInitStatsResultLikeCpp {
        max_health,
        max_mana: create_mana,
        armor,
        bonus_spell_damage,
        min_damage: min_u32,
        max_damage: max_u32,
        base_attack_time_ms,
        display_id_override,
    }
}

/// Build C++ `Player::CharmSpellInitialize` (`Player.cpp:21242-21266`)
/// `SMSG_PET_SPELLS_MESSAGE` for a controllable guardian (`UNIT_MASK_CONTROLABLE_GUARDIAN`).
pub(super) fn build_controllable_guardian_spell_bar_like_cpp(
    guardian_guid: ObjectGuid,
    duration_ms: u32,
    react_state: ReactState,
    creature_spells: &[u32; 8],
) -> PetSpellsMessage {
    let mut action_buttons = [0u32; MAX_UNIT_ACTION_BAR_INDEX];
    let mut actions = Vec::new();
    // Standard pet command bar: slots 0..3 commands, 3..7 spells (`MAX_SPELL_CHARM = 4`), 7..10 react states.
    action_buttons[0] = make_unit_action_button_like_cpp(2, 0x07); // COMMAND_ATTACK
    action_buttons[1] = make_unit_action_button_like_cpp(1, 0x07); // COMMAND_FOLLOW
    action_buttons[2] = make_unit_action_button_like_cpp(0, 0x07); // COMMAND_STAY
    for (idx, &spell_id) in creature_spells.iter().take(MAX_SPELL_CHARM).enumerate() {
        if spell_id != 0 {
            let btn = make_unit_action_button_like_cpp(spell_id, ACT_ENABLED_LIKE_CPP);
            action_buttons[3 + idx] = btn;
            actions.push(btn);
        }
    }
    action_buttons[7] = make_unit_action_button_like_cpp(2, 0x06); // REACT_AGGRESSIVE
    action_buttons[8] = make_unit_action_button_like_cpp(1, 0x06); // REACT_DEFENSIVE
    action_buttons[9] = make_unit_action_button_like_cpp(0, 0x06); // REACT_PASSIVE

    PetSpellsMessage {
        pet_guid: guardian_guid,
        creature_family: 0,
        specialization: 0,
        time_limit: duration_ms,
        command_state: COMMAND_FOLLOW_LIKE_CPP as u8,
        flag: 0,
        react_state: react_state as u8,
        action_buttons,
        actions,
    }
}

/// Apply C++ 3.4.3 `Guardian::InitStatsForLevel` (`Pet.cpp:840-957`) and
/// `Pet::InitPetCreateSpells` (`Pet.cpp:1600-1609`) to a Hunter or Warlock/Summon
/// `Pet` entity, populating canonical HP, power (`Focus` for Hunter, `Mana` for
/// Summon), armor, spell-damage inheritance, weapon damage bounds, next-level XP,
/// `CharmInfoState` action bar, and family/default/levelup spells.
#[allow(clippy::too_many_arguments)]
pub fn init_pet_stats_and_spells_for_level_like_cpp(
    pet: &mut Pet,
    pet_level: u8,
    owner: &OwnerGuardianStatSnapshotLikeCpp,
    template: Option<&CreatureTemplateLifecycleRecordLikeCpp>,
    base_stats_store: Option<&CreatureBaseStatsStoreLikeCpp>,
    pet_family_spells: Option<&PetFamilySpellStoreLikeCpp>,
    pet_default_spells: Option<&PetDefaultSpellStoreLikeCpp>,
    pet_levelup_spells: Option<&PetLevelupSpellStoreLikeCpp>,
    owner_xp_for_level: impl Fn(u8) -> u32,
    init_create_spells: bool,
) {
    let level = pet_level.max(1);
    let lvl_u32 = u32::from(level);
    let lvl_f32 = f32::from(level);
    let pet_type = pet.pet_type();
    let entry = pet.creature().entry();
    let family = template.map_or(0, |t| t.family);
    let unit_class = template.map_or(1, |t| t.unit_class.max(1));

    let diff_rec = CreatureDifficultyRecordLikeCpp::default_fallback_like_cpp();
    let base_rec = base_stats_store.map(|s| s.get_like_cpp(level, unit_class));
    let create_health = base_rec
        .map(|r| r.generate_health_like_cpp(&diff_rec))
        .filter(|&hp| hp > 0)
        .unwrap_or_else(|| {
            if pet_type == PetType::Hunter {
                30 + 60 * lvl_u32
            } else {
                28 + 45 * lvl_u32
            }
        });
    let create_mana = base_rec
        .map(|r| r.generate_mana_like_cpp(&diff_rec) as i32)
        .filter(|&m| m > 0)
        .unwrap_or_else(|| {
            if pet_type == PetType::Summon {
                (28 + 25 * lvl_u32) as i32
            } else {
                0
            }
        });
    let armor = (lvl_u32.saturating_mul(50)) as i32;
    let min_dmg = (lvl_f32 - (lvl_u32 / 4) as f32).max(1.0).round() as u32;
    let max_dmg = (lvl_f32 + (lvl_u32 / 4) as f32).max(min_dmg as f32).round() as u32;

    let (bonus_spell_damage, attack_power) = match pet_type {
        PetType::Summon => {
            // `Pet.cpp:933-939`: 15% of max(fire, shadow) spell power.
            let best_sp = owner.fire_spell_power.max(owner.shadow_spell_power).max(0);
            (((best_sp as f32) * 0.15) as i32, (lvl_u32 * 4) as i32)
        }
        PetType::Hunter => {
            // `Pet.cpp:947-956`: Hunter pet inherits 22% of owner ranged/melee AP.
            let inherited_ap = (owner.attack_power * 0.22).max(0.0) as i32;
            (0, inherited_ap)
        }
        _ => (0, 0),
    };

    let max_health = u64::from(create_health.max(1));
    {
        let creature = pet.creature_mut();
        let unit = creature.unit_mut();
        unit.set_level(level);
        unit.set_max_health(max_health);
        unit.set_health(max_health);
        unit.set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, BASE_ATTACK_TIME_LIKE_CPP);
        unit.set_base_attack_time_like_cpp(WeaponAttackType::OffAttack, BASE_ATTACK_TIME_LIKE_CPP);
        unit.set_base_attack_time_like_cpp(
            WeaponAttackType::RangedAttack,
            BASE_ATTACK_TIME_LIKE_CPP,
        );
        if pet_type == PetType::Hunter {
            unit.set_power_index(PowerType::Focus, Some(0));
            unit.set_display_power(PowerType::Focus);
            unit.set_max_power(PowerType::Focus, 100);
            unit.set_power(PowerType::Focus, 100);
        } else if create_mana > 0 {
            unit.set_power_index(PowerType::Mana, Some(0));
            unit.set_create_mana_like_cpp(create_mana);
            unit.set_display_power(PowerType::Mana);
            unit.set_max_power(PowerType::Mana, create_mana);
            unit.set_power(PowerType::Mana, create_mana);
        }
        creature.ai_ownership_mut().min_damage = min_dmg.max(1);
        creature.ai_ownership_mut().max_damage = max_dmg.max(min_dmg.max(1));
        creature.set_combat_log_stats_like_cpp(CreatureCombatLogStatsLikeCpp {
            attack_power,
            ranged_attack_power: 0,
            spell_power: bonus_spell_damage,
            armor,
        });
    }

    match pet_type {
        PetType::Hunter => {
            let next_xp = ((owner_xp_for_level(level) as f32) * PET_XP_FACTOR) as u32;
            pet.set_pet_next_level_experience(next_xp.max(1));
        }
        PetType::Summon => {
            pet.set_pet_next_level_experience(1_000);
        }
        _ => {}
    }

    // Ensure CharmInfo action bar exists (`Pet::InitPetCreateSpells`, `Pet.cpp:1600-1609`).
    let existing_pet_number = pet
        .creature()
        .unit()
        .subsystems()
        .control
        .charm_info
        .as_ref()
        .map_or(0, |ci| ci.pet_number);
    if init_create_spells
        || pet
            .creature()
            .unit()
            .subsystems()
            .control
            .charm_info
            .is_none()
    {
        let mut ci = CharmInfoState {
            pet_number: existing_pet_number,
            command_state: COMMAND_FOLLOW_LIKE_CPP as u8,
            action_bar: [0u32; MAX_UNIT_ACTION_BAR_INDEX],
            charm_spells: [0u32; MAX_SPELL_CHARM],
            is_command_attack: false,
            is_command_follow: true,
            is_at_stay: false,
            is_following: true,
            is_returning: false,
            stay_position: None,
        };
        ci.init_pet_action_bar_like_cpp();
        pet.creature_mut()
            .unit_mut()
            .subsystems_mut()
            .control
            .charm_info = Some(ci);
    }

    let mut learned_active: Vec<u32> = Vec::new();
    if init_create_spells && family != 0 {
        if let Some(store) = pet_family_spells
            && let Some(passives) = store.get_pet_family_spells_like_cpp(family)
        {
            for sid in passives {
                let _ = pet.learn_spell_like_cpp(sid);
            }
        }
    }
    if init_create_spells {
        if let Some(store) = pet_default_spells
            && let Some(defaults) = store.get_pet_default_spells_entry_like_cpp(-(entry as i32))
        {
            for &sid in &defaults.spellid {
                if sid != 0 {
                    let _ = pet.learn_spell_like_cpp(sid);
                    if !learned_active.contains(&sid) {
                        learned_active.push(sid);
                    }
                }
            }
        }
    }
    if family != 0
        && let Some(store) = pet_levelup_spells
        && let Some(set) = store.get_pet_levelup_spell_list_like_cpp(family)
    {
        for (req_level, sid) in set.iter() {
            if req_level <= u32::from(level) && sid != 0 {
                let _ = pet.learn_spell_like_cpp(sid);
                if !learned_active.contains(&sid) {
                    learned_active.push(sid);
                }
            }
        }
    }

    if !learned_active.is_empty()
        && let Some(ci) = pet
            .creature_mut()
            .unit_mut()
            .subsystems_mut()
            .control
            .charm_info
            .as_mut()
    {
        for sid in learned_active {
            let already_on_bar = ci.action_bar[3..7]
                .iter()
                .any(|&packed| (packed & 0x00FF_FFFF) == sid);
            if !already_on_bar
                && let Some(slot) = ci.action_bar[3..7].iter_mut().find(|slot| **slot == 0)
            {
                *slot = make_unit_action_button_like_cpp(sid, ACT_ENABLED_LIKE_CPP);
            }
        }
    }
}

/// Build `SMSG_PET_SPELLS_MESSAGE` (`Player::PetSpellInitialize`, `Player.cpp:21132`)
/// from a canonical `Pet` entity.
#[must_use]
pub fn build_pet_spells_message_for_pet_like_cpp(
    pet: &Pet,
    creature_family: u16,
) -> PetSpellsMessage {
    let pet_guid = pet.creature().guid();
    let react_state = pet.creature().react_state() as u8;
    let (command_state, action_buttons) = pet
        .creature()
        .unit()
        .subsystems()
        .control
        .charm_info
        .as_ref()
        .map_or(
            (
                COMMAND_FOLLOW_LIKE_CPP as u8,
                [0u32; MAX_UNIT_ACTION_BAR_INDEX],
            ),
            |ci| (ci.command_state, ci.action_bar),
        );
    let actions: Vec<u32> = pet.spells().keys().copied().collect();
    PetSpellsMessage {
        pet_guid,
        creature_family,
        specialization: pet.specialization(),
        time_limit: pet.duration_ms().max(0) as u32,
        command_state,
        flag: 0,
        react_state,
        action_buttons,
        actions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_data::CreatureBaseStatsRecordLikeCpp;

    fn make_creature(entry: u32) -> Creature {
        let mut c = Creature::new(false);
        c.unit_mut()
            .world_mut()
            .object_mut()
            .create(ObjectGuid::create_creature_like_cpp(1, 0, entry, 1));
        c.unit_mut().world_mut().object_mut().set_entry(entry);
        c
    }

    #[test]
    fn guardian_init_stats_for_level_matches_cpp_for_all_10_class_guardians_and_default() {
        let owner = OwnerGuardianStatSnapshotLikeCpp {
            display_id: 4_900,
            armor: 10_000,
            stamina: 1_000,
            attack_power: 4_000.0,
            fire_spell_power: 2_000,
            nature_spell_power: 2_000,
            frost_spell_power: 3_000,
            shadow_spell_power: 2_500,
        };

        // Water Elemental (510): 33% frost SP = 990
        let mut we = make_creature(NPC_WATER_ELEMENTAL_LIKE_CPP);
        let r = init_guardian_stats_for_level_like_cpp(&mut we, 80, &owner, None, None);
        assert_eq!(r.bonus_spell_damage, 990);

        // Force of Nature (1964): hp = 30+30*80 = 2430, bonus = 300, min = 200-40+300 = 460, max = 200+40+300 = 540
        let mut fon = make_creature(NPC_FORCE_OF_NATURE_LIKE_CPP);
        let r = init_guardian_stats_for_level_like_cpp(&mut fon, 80, &owner, None, None);
        assert_eq!((r.max_health, r.min_damage, r.max_damage), (2430, 460, 540));

        // Earth Elemental (15352): hp = 100+120*80 = 9700, min = 60, max = 100
        let mut ee = make_creature(NPC_EARTH_ELEMENTAL_LIKE_CPP);
        let r = init_guardian_stats_for_level_like_cpp(&mut ee, 80, &owner, None, None);
        assert_eq!((r.max_health, r.min_damage, r.max_damage), (9700, 60, 100));

        // Fire Elemental (15438): hp = 3200, mana = 828, bonus = 1000, min = 240, max = 400
        let mut fe = make_creature(NPC_FIRE_ELEMENTAL_LIKE_CPP);
        let r = init_guardian_stats_for_level_like_cpp(&mut fe, 80, &owner, None, None);
        assert_eq!(
            (
                r.max_health,
                r.max_mana,
                r.bonus_spell_damage,
                r.min_damage,
                r.max_damage
            ),
            (3200, 828, 1000, 240, 400)
        );

        // Shadowfiend (19668): hp = 2428, mana = 828, bonus = 750 -> min = 990, max = 1150
        let mut sf = make_creature(NPC_SHADOWFIEND_LIKE_CPP);
        let r = init_guardian_stats_for_level_like_cpp(&mut sf, 80, &owner, None, None);
        assert_eq!(
            (r.max_health, r.max_mana, r.min_damage, r.max_damage),
            (2428, 828, 990, 1150)
        );

        // Snakes (19833 / 19921)
        let mut s1 = make_creature(NPC_VENOMOUS_SNAKE_LIKE_CPP);
        let r1 = init_guardian_stats_for_level_like_cpp(&mut s1, 80, &owner, None, None);
        assert_eq!((r1.min_damage, r1.max_damage), (15, 22));
        let mut s2 = make_creature(NPC_VIPER_SNAKE_LIKE_CPP);
        let r2 = init_guardian_stats_for_level_like_cpp(&mut s2, 80, &owner, None, None);
        assert_eq!((r2.min_damage, r2.max_damage), (30, 40));

        // Feral Spirit (29264): 1.5s speed, 35% armor = 3500, 30% stamina (+3000 hp -> 5400), Spirit Hunt 58877
        let mut wolf = make_creature(NPC_FERAL_SPIRIT_LIKE_CPP);
        let rw = init_guardian_stats_for_level_like_cpp(&mut wolf, 80, &owner, None, None);
        assert_eq!(
            (rw.max_health, rw.armor, rw.base_attack_time_ms),
            (5400, 3500, 1500)
        );
        assert!(
            wolf.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_SPIRIT_HUNT_LIKE_CPP)
        );

        // Mirror Image (31216): hp = 828, mana = 2428, display_id = owner 4900, 33% frost = 990
        let mut mi = make_creature(NPC_MIRROR_IMAGE_LIKE_CPP);
        let rmi = init_guardian_stats_for_level_like_cpp(&mut mi, 80, &owner, None, None);
        assert_eq!(
            (
                rmi.max_health,
                rmi.max_mana,
                rmi.bonus_spell_damage,
                rmi.display_id_override
            ),
            (828, 2428, 990, Some(4_900))
        );

        // Ebon Gargoyle (27829): 50% AP = 2000
        let mut garg = make_creature(NPC_EBON_GARGOYLE_LIKE_CPP);
        let rg = init_guardian_stats_for_level_like_cpp(&mut garg, 80, &owner, None, None);
        assert_eq!(
            (rg.max_health, rg.max_mana, rg.bonus_spell_damage),
            (2428, 828, 2000)
        );

        // Bloodworms (28017): hp = 320, 0.6% AP = 24, min = 30, max = 70
        let mut bw = make_creature(NPC_BLOODWORM_LIKE_CPP);
        let rbw = init_guardian_stats_for_level_like_cpp(&mut bw, 80, &owner, None, None);
        assert_eq!(
            (
                rbw.max_health,
                rbw.bonus_spell_damage,
                rbw.min_damage,
                rbw.max_damage
            ),
            (320, 24, 30, 70)
        );

        // Default CreatureBaseStats fallback
        let store = CreatureBaseStatsStoreLikeCpp::from_records([(
            80,
            1,
            CreatureBaseStatsRecordLikeCpp {
                base_health: [10_000; 3],
                base_mana: 500,
                base_armor: 1_000,
                attack_power: 200,
                ranged_attack_power: 0,
                base_damage: [120.0; 3],
            },
        )]);
        let mut other = make_creature(99_999);
        let ro = init_guardian_stats_for_level_like_cpp(&mut other, 80, &owner, None, Some(&store));
        assert_eq!(
            (ro.max_health, ro.max_mana, ro.min_damage, ro.max_damage),
            (10_000, 500, 120, 180)
        );
    }
}
