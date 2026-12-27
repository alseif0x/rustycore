// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.208 WotLK 3.4.3 profession crafting, gathering, lockpicking,
//! and fishing skill-up engine (`Player.cpp:5379-5568`, `Spell.cpp:8375-8447`,
//! `SpellEffects.cpp:3821-3865`, `SharedDefines.h:5704-5759`).

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use rand::Rng;
use wow_core::ObjectGuid;
use wow_data::LockStore;

/// C++ `SPELL_ATTR1_NO_SKILL_INCREASE` (`SharedDefines.h:472`).
pub const SPELL_ATTR1_NO_SKILL_INCREASE_LIKE_CPP: u32 = 0x0000_0010;

/// C++ `SkillType` IDs (`SharedDefines.h:5375-5635`).
pub const SKILL_HERBALISM_LIKE_CPP: u16 = 182;
pub const SKILL_MINING_LIKE_CPP: u16 = 186;
pub const SKILL_ENGINEERING_LIKE_CPP: u16 = 202;
pub const SKILL_FISHING_SKILL_LIKE_CPP: u16 = 356;
pub const SKILL_SKINNING_LIKE_CPP: u16 = 393;
pub const SKILL_LOCKPICKING_LIKE_CPP: u16 = 633;
pub const SKILL_JEWELCRAFTING_LIKE_CPP: u16 = 755;
pub const SKILL_INSCRIPTION_LIKE_CPP: u16 = 773;
pub const SKILL_ARCHAEOLOGY_LIKE_CPP: u16 = 794;
pub const SKILL_LOGGING_LIKE_CPP: u16 = 1945;
pub const SKILL_NORTHREND_HERBALISM_LIKE_CPP: u16 = 2554;
pub const SKILL_OUTLAND_HERBALISM_LIKE_CPP: u16 = 2555;
pub const SKILL_CLASSIC_HERBALISM_LIKE_CPP: u16 = 2556;
pub const SKILL_NORTHREND_MINING_LIKE_CPP: u16 = 2570;
pub const SKILL_OUTLAND_MINING_LIKE_CPP: u16 = 2571;
pub const SKILL_CLASSIC_MINING_LIKE_CPP: u16 = 2572;

/// C++ `LockKeyType` (`SharedDefines.h`).
pub const LOCK_KEY_ITEM_LIKE_CPP: u8 = 1;
pub const LOCK_KEY_SKILL_LIKE_CPP: u8 = 2;
pub const LOCK_KEY_SPELL_LIKE_CPP: u8 = 3;

/// C++ `LockType::LOCKTYPE_LOCKPICKING` (`SharedDefines.h:4490`).
pub const LOCKTYPE_LOCKPICKING_LIKE_CPP: i32 = 1;

/// C++ `Player::UpdateSkillPro` bonus skill thresholds (`Player.cpp:5515`).
pub const BONUS_SKILL_LEVELS_LIKE_CPP: [u16; 10] =
    [75, 150, 225, 300, 375, 450, 525, 600, 700, 850];

/// C++ `World.cpp:1205-1218` skill-up config defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillUpConfigLikeCpp {
    pub chance_orange: i32,
    pub chance_yellow: i32,
    pub chance_green: i32,
    pub chance_grey: i32,
    pub mining_steps: u32,
    pub skinning_steps: u32,
    pub prospecting_skillup: bool,
    pub milling_skillup: bool,
    pub gain_crafting: u16,
    pub gain_gathering: u16,
}

impl Default for SkillUpConfigLikeCpp {
    fn default() -> Self {
        Self {
            chance_orange: 100,
            chance_yellow: 75,
            chance_green: 25,
            chance_grey: 0,
            mining_steps: 75,
            skinning_steps: 75,
            prospecting_skillup: false,
            milling_skillup: false,
            gain_crafting: 1,
            gain_gathering: 1,
        }
    }
}

/// Process-scoped per-player `Player::m_fishingSteps` counter (`Player.cpp:5497`).
fn fishing_steps_store() -> &'static Mutex<HashMap<ObjectGuid, u8>> {
    static STORE: OnceLock<Mutex<HashMap<ObjectGuid, u8>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Process-scoped per-GameObject `GameObject::m_skillupList` (`SpellEffects.cpp:1655-1658`).
fn gameobject_skillup_store() -> &'static Mutex<HashMap<ObjectGuid, HashSet<ObjectGuid>>> {
    static STORE: OnceLock<Mutex<HashMap<ObjectGuid, HashSet<ObjectGuid>>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Clear tracked fishing step progress for a player (e.g., on logout or test teardown).
pub fn clear_fishing_steps_for_player_like_cpp(player_guid: ObjectGuid) {
    if let Ok(mut guard) = fishing_steps_store().lock() {
        guard.remove(&player_guid);
    }
}

/// Returns whether `player_guid` has already earned a gathering skill-up from `go_guid`
/// since its last respawn (`GameObject::IsInSkillupList`).
#[must_use]
pub fn gameobject_skillup_recorded_like_cpp(go_guid: ObjectGuid, player_guid: ObjectGuid) -> bool {
    gameobject_skillup_store().lock().ok().is_some_and(|guard| {
        guard
            .get(&go_guid)
            .is_some_and(|set| set.contains(&player_guid))
    })
}

/// Record that `player_guid` received a gathering skill-up attempt from `go_guid`
/// (`GameObject::AddToSkillupList`).
pub fn record_gameobject_skillup_like_cpp(go_guid: ObjectGuid, player_guid: ObjectGuid) {
    if let Ok(mut guard) = gameobject_skillup_store().lock() {
        guard.entry(go_guid).or_default().insert(player_guid);
    }
}

/// Clear all player skill-up records for a respawned/despawned GameObject.
pub fn clear_gameobject_skillups_like_cpp(go_guid: ObjectGuid) {
    if let Ok(mut guard) = gameobject_skillup_store().lock() {
        guard.remove(&go_guid);
    }
}

/// Exact C++ `SkillGainChance` (`Player.cpp:5379-5388`), returning chance in `[0, 1000]`.
#[must_use]
pub const fn skill_gain_chance_like_cpp(
    skill_value: u32,
    gray_level: u32,
    green_level: u32,
    yellow_level: u32,
    config: &SkillUpConfigLikeCpp,
) -> i32 {
    if skill_value >= gray_level {
        config.chance_grey * 10
    } else if skill_value >= green_level {
        config.chance_green * 10
    } else if skill_value >= yellow_level {
        config.chance_yellow * 10
    } else {
        config.chance_orange * 10
    }
}

/// Exact C++ `GetFishingStepsNeededToLevelUp` (`Player.cpp:5471-5481`).
#[must_use]
pub const fn fishing_steps_needed_to_level_up_like_cpp(skill_value: u32) -> u8 {
    if skill_value < 75 {
        1
    } else if skill_value <= 300 {
        (skill_value / 44) as u8
    } else {
        let steps = skill_value / 31;
        if steps > u8::MAX as u32 {
            u8::MAX
        } else {
            steps as u8
        }
    }
}

/// Exact C++ `Spell::EffectSkinning` 3.4.3 required skill formula (`SpellEffects.cpp:3825-3849`).
#[must_use]
pub const fn skinning_required_skill_343_like_cpp(target_level: i32) -> u32 {
    let req = if target_level <= 10 {
        1
    } else if target_level < 20 {
        (target_level - 10) * 10
    } else if target_level <= 73 {
        target_level * 5
    } else if target_level < 80 {
        target_level * 10 - 365
    } else if target_level <= 84 {
        target_level * 5 + 35
    } else if target_level <= 87 {
        target_level * 15 - 805
    } else if target_level <= 92 {
        (target_level - 62) * 20
    } else if target_level <= 104 {
        target_level * 5 + 175
    } else if target_level <= 107 {
        target_level * 15 - 905
    } else if target_level <= 112 {
        (target_level - 72) * 20
    } else if target_level <= 122 {
        (target_level - 32) * 10
    } else {
        900
    };
    if req < 1 { 1 } else { req as u32 }
}

/// Exact C++ `SkillByLockType` (`SharedDefines.h:5704-5759`).
#[must_use]
pub const fn skill_by_lock_type_like_cpp(lock_type: i32) -> u16 {
    match lock_type {
        2 => SKILL_HERBALISM_LIKE_CPP,
        3 => SKILL_MINING_LIKE_CPP,
        19 => SKILL_FISHING_SKILL_LIKE_CPP,
        20 => SKILL_INSCRIPTION_LIKE_CPP,
        22 => SKILL_ARCHAEOLOGY_LIKE_CPP,
        28 => SKILL_LOGGING_LIKE_CPP,
        29 => SKILL_SKINNING_LIKE_CPP,
        32 => SKILL_CLASSIC_HERBALISM_LIKE_CPP,
        33 => SKILL_OUTLAND_HERBALISM_LIKE_CPP,
        34 => SKILL_NORTHREND_HERBALISM_LIKE_CPP,
        40 => SKILL_CLASSIC_MINING_LIKE_CPP,
        41 => SKILL_OUTLAND_MINING_LIKE_CPP,
        42 => SKILL_NORTHREND_MINING_LIKE_CPP,
        _ => 0,
    }
}

/// Result of C++ `Spell::CanOpenLock` (`Spell.cpp:8375-8447`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenLockCheckLikeCpp {
    Allowed { skill_id: u16, req_skill_value: u32 },
    LowSkill,
    BadTarget,
}

/// Evaluate C++ `Spell::CanOpenLock` (`Spell.cpp:8375-8447`) against `Lock.db2`.
#[must_use]
pub fn can_open_lock_like_cpp(
    lock_store: Option<&LockStore>,
    lock_id: u32,
    spell_id: i32,
    effect_misc_value: i32,
    effect_base_points: i32,
    cast_item_entry: Option<u32>,
    player_level: u8,
    mut lookup_skill_value: impl FnMut(u16) -> u16,
) -> OpenLockCheckLikeCpp {
    if lock_id == 0 {
        return OpenLockCheckLikeCpp::Allowed {
            skill_id: 0,
            req_skill_value: 0,
        };
    }
    let Some(lock_info) = lock_store.and_then(|store| store.get(lock_id)) else {
        // When no Lock.db2 store is installed in a minimal unit fixture, keep
        // non-blocking unlocked behavior; when Lock.db2 IS loaded and missing
        // the lock_id, reject just like C++.
        return if lock_store.is_some() {
            OpenLockCheckLikeCpp::BadTarget
        } else {
            OpenLockCheckLikeCpp::Allowed {
                skill_id: 0,
                req_skill_value: 0,
            }
        };
    };

    let mut req_key = false;
    for j in 0..wow_data::lock::MAX_LOCK_CASE {
        match lock_info.lock_type[j] {
            LOCK_KEY_ITEM_LIKE_CPP => {
                if lock_info.index[j] > 0
                    && cast_item_entry
                        .is_some_and(|entry| i32::try_from(entry) == Ok(lock_info.index[j]))
                {
                    return OpenLockCheckLikeCpp::Allowed {
                        skill_id: 0,
                        req_skill_value: 0,
                    };
                }
                req_key = true;
            }
            LOCK_KEY_SKILL_LIKE_CPP => {
                req_key = true;
                if effect_misc_value != lock_info.index[j] {
                    continue;
                }
                let mut skill_id = skill_by_lock_type_like_cpp(lock_info.index[j]);
                if skill_id == 0 && lock_info.index[j] == LOCKTYPE_LOCKPICKING_LIKE_CPP {
                    skill_id = SKILL_LOCKPICKING_LIKE_CPP;
                }
                let req_skill_value = u32::from(lock_info.skill[j]);
                if skill_id != 0 {
                    let mut skill_value: i32 = if cast_item_entry.is_none() {
                        let direct = i32::from(lookup_skill_value(skill_id));
                        if direct == 0 && lock_info.index[j] == LOCKTYPE_LOCKPICKING_LIKE_CPP {
                            i32::from(player_level).saturating_mul(5)
                        } else {
                            direct
                        }
                    } else if lock_info.index[j] == LOCKTYPE_LOCKPICKING_LIKE_CPP {
                        i32::from(player_level).saturating_mul(5)
                    } else {
                        0
                    };
                    if effect_base_points > 0 {
                        skill_value = skill_value.saturating_add(effect_base_points);
                    }
                    if skill_value < i32::from(lock_info.skill[j]) {
                        return OpenLockCheckLikeCpp::LowSkill;
                    }
                }
                return OpenLockCheckLikeCpp::Allowed {
                    skill_id,
                    req_skill_value,
                };
            }
            LOCK_KEY_SPELL_LIKE_CPP => {
                if spell_id > 0 && spell_id == lock_info.index[j] {
                    return OpenLockCheckLikeCpp::Allowed {
                        skill_id: 0,
                        req_skill_value: 0,
                    };
                }
                req_key = true;
            }
            _ => {}
        }
    }

    if req_key {
        OpenLockCheckLikeCpp::BadTarget
    } else {
        OpenLockCheckLikeCpp::Allowed {
            skill_id: 0,
            req_skill_value: 0,
        }
    }
}

/// Compute effective gather skill-up chance in `[0, 1000]` including C++
/// `CONFIG_SKILL_CHANCE_SKINNING_STEPS` and `CONFIG_SKILL_CHANCE_MINING_STEPS`
/// bitshift decay (`Player.cpp:5453-5467`).
#[must_use]
pub fn compute_gather_skill_chance_like_cpp(
    effective_family_skill: u16,
    skill_value: u32,
    red_level: u32,
    multiplicator: u32,
    go_trivial_low_high: Option<(u32, u32)>,
    config: &SkillUpConfigLikeCpp,
) -> Option<i32> {
    let base_step = 30u32;
    let mut yellow_level = red_level.saturating_add(base_step);
    let mut green_level = yellow_level.saturating_add(base_step);
    let mut gray_level = green_level.saturating_add(base_step);

    if let Some((trivial_low, trivial_high)) = go_trivial_low_high {
        if trivial_low > 0 {
            yellow_level = trivial_low;
        }
        if trivial_high > 0 {
            gray_level = trivial_high;
        }
        green_level = yellow_level.saturating_add(gray_level) / 2;
    }

    let base_chance =
        skill_gain_chance_like_cpp(skill_value, gray_level, green_level, yellow_level, config)
            .saturating_mul(multiplicator.max(1) as i32);

    match effective_family_skill {
        SKILL_HERBALISM_LIKE_CPP
        | SKILL_LOCKPICKING_LIKE_CPP
        | SKILL_JEWELCRAFTING_LIKE_CPP
        | SKILL_INSCRIPTION_LIKE_CPP => Some(base_chance),
        SKILL_SKINNING_LIKE_CPP => {
            if config.skinning_steps == 0 {
                Some(base_chance)
            } else {
                let shift = (skill_value / config.skinning_steps).min(30);
                Some(base_chance >> shift)
            }
        }
        SKILL_MINING_LIKE_CPP => {
            if config.mining_steps == 0 {
                Some(base_chance)
            } else {
                let shift = (skill_value / config.mining_steps).min(30);
                Some(base_chance >> shift)
            }
        }
        _ => None,
    }
}

impl crate::session::HubRef<'_> {
    /// C++ `Player::UpdateSkillPro` (`Player.cpp:5510-5568`).
    /// Advances an existing non-deleted skill on the canonical `Player` by `step`
    /// clamped at `max_value`, emits `ActivePlayerData::Skill` `UpdateObject`, and
    /// fires `CriteriaType::SkillRaised` (`7`).
    pub fn update_skill_pro_like_cpp(
        &self,
        skill_id: u16,
        chance_per_mille: i32,
        step: u16,
    ) -> bool {
        if skill_id == 0 || chance_per_mille <= 0 || step == 0 {
            return false;
        }

        let Some((current_value, max_value)) = self
            .core
            .with_owned_player_like_cpp(|player| {
                player
                    .skill_records_like_cpp()
                    .iter()
                    .find(|row| {
                        row.skill_line_id == u32::from(skill_id)
                            && row.state != wow_entities::PlayerSkillLoadState::Deleted
                    })
                    .map(|row| (row.current_value, row.max_value))
            })
            .flatten()
        else {
            return false;
        };

        if max_value == 0 || current_value == 0 || current_value >= max_value {
            return false;
        }

        if chance_per_mille < 1000 {
            let roll: i32 = rand::thread_rng().gen_range(1..=1000);
            if roll > chance_per_mille {
                return false;
            }
        }

        let updated = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.update_skill_pro_quest_reward_like_cpp(skill_id, step)
            })
            .flatten();
        let Some(new_value) = updated else {
            return false;
        };

        self.send_complete_player_skill_values_update_like_cpp();
        if new_value > 0 {
            let _ = crate::session::collections::update_achievement_criteria_with_asset_canonical_like_cpp(
                self.core,
                crate::session::CriteriaTypeLikeCpp::SkillRaised,
                u32::from(skill_id),
                u64::from(new_value),
            );
        }
        true
    }

    /// C++ `Player::UpdateCraftSkill` (`Player.cpp:5390-5423`).
    pub fn update_craft_skill_like_cpp(&self, spell_id: i32) -> bool {
        if spell_id <= 0 {
            return false;
        }
        // C++ `spellInfo->HasAttribute(SPELL_ATTR1_NO_SKILL_INCREASE)` (`Player.cpp:5392`).
        if self.core.spell_has_attribute_with_stores_like_cpp(
            self.catalogs.spell_store().map(AsRef::as_ref),
            self.catalogs.difficulty_store().map(AsRef::as_ref),
            spell_id,
            1,
            SPELL_ATTR1_NO_SKILL_INCREASE_LIKE_CPP,
        ) {
            return false;
        }
        let Some(skill_store) = self.catalogs.skill_store() else {
            return false;
        };

        let config = SkillUpConfigLikeCpp::default();
        for ability in skill_store.skill_line_abilities_like_cpp() {
            if ability.spell != spell_id || ability.skillup_skill_line_id <= 0 {
                continue;
            }
            let Ok(skill_id) = u16::try_from(ability.skillup_skill_line_id) else {
                continue;
            };
            let skill_value = u32::from(
                self.resolved_player_skill_value_like_cpp(skill_id)
                    .unwrap_or(0),
            );
            let yellow = u32::from(ability.trivial_rank_low.max(0) as u16);
            let gray = u32::from(ability.trivial_rank_high.max(0) as u16);
            let green = yellow.saturating_add(gray) / 2;
            let num_ups = ability.num_skill_ups.max(1) as u16;
            let step = num_ups.saturating_mul(config.gain_crafting);
            let chance = skill_gain_chance_like_cpp(skill_value, gray, green, yellow, &config);
            return self.update_skill_pro_like_cpp(skill_id, chance, step);
        }
        false
    }

    /// C++ `Player::UpdateGatherSkill` (`Player.cpp:5425-5469`).
    pub fn update_gather_skill_like_cpp(
        &self,
        skill_id: u16,
        skill_value: u32,
        red_level: u32,
        multiplicator: u32,
        go_trivial_low_high: Option<(u32, u32)>,
    ) -> bool {
        if skill_id == 0 {
            return false;
        }
        let parent_skill = self
            .catalogs
            .skill_line_store()
            .and_then(|store| store.get(u32::from(skill_id)))
            .and_then(|entry| u16::try_from(entry.parent_skill_line_id).ok())
            .filter(|&parent| parent != 0)
            .unwrap_or(skill_id);

        let config = SkillUpConfigLikeCpp::default();
        let Some(chance) = compute_gather_skill_chance_like_cpp(
            parent_skill,
            skill_value,
            red_level,
            multiplicator,
            go_trivial_low_high,
            &config,
        ) else {
            return false;
        };
        self.update_skill_pro_like_cpp(skill_id, chance, config.gain_gathering)
    }

    /// C++ `Player::UpdateFishingSkill` (`Player.cpp:5483-5508`).
    pub fn update_fishing_skill_like_cpp(&self, expansion: i32) -> bool {
        let Some(player_guid) = self.core.player_guid() else {
            return false;
        };
        let resolved_skill_id = self
            .catalogs
            .skill_line_store()
            .map(|store| {
                store.profession_skill_for_exp_like_cpp(
                    u32::from(SKILL_FISHING_SKILL_LIKE_CPP),
                    expansion,
                )
            })
            .and_then(|id| u16::try_from(id).ok())
            .filter(|&id| id != 0)
            .unwrap_or(SKILL_FISHING_SKILL_LIKE_CPP);

        let skill_value = self
            .resolved_player_skill_value_like_cpp(resolved_skill_id)
            .unwrap_or(0);
        let max_value = self
            .resolved_player_skill_max_value_like_cpp(resolved_skill_id)
            .unwrap_or(0);
        if skill_value == 0 || max_value == 0 || skill_value >= max_value {
            return false;
        }

        let steps_needed = fishing_steps_needed_to_level_up_like_cpp(u32::from(skill_value));
        let reached = {
            let Ok(mut guard) = fishing_steps_store().lock() else {
                return false;
            };
            let steps = guard.entry(player_guid).or_insert(0);
            *steps = steps.saturating_add(1);
            if *steps >= steps_needed {
                *steps = 0;
                true
            } else {
                false
            }
        };

        if reached {
            let config = SkillUpConfigLikeCpp::default();
            return self.update_skill_pro_like_cpp(resolved_skill_id, 1000, config.gain_gathering);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_data::LockEntry;

    #[test]
    fn skill_gain_chance_matches_cpp_thresholds() {
        let cfg = SkillUpConfigLikeCpp::default();
        assert_eq!(skill_gain_chance_like_cpp(10, 100, 75, 50, &cfg), 1000);
        assert_eq!(skill_gain_chance_like_cpp(50, 100, 75, 50, &cfg), 750);
        assert_eq!(skill_gain_chance_like_cpp(75, 100, 75, 50, &cfg), 250);
        assert_eq!(skill_gain_chance_like_cpp(100, 100, 75, 50, &cfg), 0);
    }

    #[test]
    fn fishing_step_curve_matches_cpp_player_cpp() {
        assert_eq!(fishing_steps_needed_to_level_up_like_cpp(1), 1);
        assert_eq!(fishing_steps_needed_to_level_up_like_cpp(74), 1);
        assert_eq!(fishing_steps_needed_to_level_up_like_cpp(75), 1);
        assert_eq!(fishing_steps_needed_to_level_up_like_cpp(100), 2);
        assert_eq!(fishing_steps_needed_to_level_up_like_cpp(300), 6);
        assert_eq!(fishing_steps_needed_to_level_up_like_cpp(310), 10);
        assert_eq!(fishing_steps_needed_to_level_up_like_cpp(450), 14);
    }

    #[test]
    fn gather_skill_step_decay_and_skinning_343_formula_match_cpp() {
        let cfg = SkillUpConfigLikeCpp::default();
        // Herbalism: no step decay
        assert_eq!(
            compute_gather_skill_chance_like_cpp(SKILL_HERBALISM_LIKE_CPP, 150, 140, 1, None, &cfg),
            Some(1000)
        );
        // Mining/Skinning at skill 150 -> shift by 150 / 75 = 2 -> 1000 >> 2 = 250
        assert_eq!(
            compute_gather_skill_chance_like_cpp(SKILL_MINING_LIKE_CPP, 150, 140, 1, None, &cfg),
            Some(250)
        );
        assert_eq!(
            compute_gather_skill_chance_like_cpp(SKILL_SKINNING_LIKE_CPP, 150, 140, 2, None, &cfg),
            Some(500)
        );
        // 3.4.3 SpellEffects.cpp:3825-3849
        assert_eq!(skinning_required_skill_343_like_cpp(10), 1);
        assert_eq!(skinning_required_skill_343_like_cpp(15), 50);
        assert_eq!(skinning_required_skill_343_like_cpp(73), 365);
        assert_eq!(skinning_required_skill_343_like_cpp(75), 385);
        assert_eq!(skinning_required_skill_343_like_cpp(80), 435);
    }

    #[test]
    fn can_open_lock_checks_skill_and_item_keys_like_cpp() {
        let store = LockStore::from_entries([LockEntry {
            id: 42,
            index: [LOCKTYPE_LOCKPICKING_LIKE_CPP, 0, 0, 0, 0, 0, 0, 0],
            skill: [175, 0, 0, 0, 0, 0, 0, 0],
            lock_type: [LOCK_KEY_SKILL_LIKE_CPP, 0, 0, 0, 0, 0, 0, 0],
            action: [1, 0, 0, 0, 0, 0, 0, 0],
        }]);
        assert_eq!(
            can_open_lock_like_cpp(Some(&store), 42, 1804, 1, 0, None, 20, |_| 100),
            OpenLockCheckLikeCpp::LowSkill
        );
        assert_eq!(
            can_open_lock_like_cpp(Some(&store), 42, 1804, 1, 0, None, 40, |_| 200),
            OpenLockCheckLikeCpp::Allowed {
                skill_id: SKILL_LOCKPICKING_LIKE_CPP,
                req_skill_value: 175,
            }
        );
    }
}
