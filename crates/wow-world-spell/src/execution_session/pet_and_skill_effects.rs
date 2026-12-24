// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.21 WotLK 3.4.3 pet, gathering, taxi, and skill direct spell
//! effects (`SpellEffects.cpp`, L3 / L19 / #48):
//! - `SPELL_EFFECT_SKILL_STEP` (`44`, `SpellEffects.cpp:4572-4604`)
//! - `SPELL_EFFECT_LEARN_PET_SPELL` (`57`, `SpellEffects.cpp:2672-2696`)
//! - `SPELL_EFFECT_PICKPOCKET` (`71`, `SpellEffects.cpp:2200-2235`)
//! - `SPELL_EFFECT_SKINNING` (`95`, `SpellEffects.cpp:3794-3830`)
//! - `SPELL_EFFECT_FEED_PET` (`101`, `SpellEffects.cpp:3484-3535`)
//! - `SPELL_EFFECT_RESURRECT_PET` (`109`, `SpellEffects.cpp:4201-4265`)
//! - `SPELL_EFFECT_SKILL` (`118`, `SpellEffects.cpp:4572-4604`)
//! - `SPELL_EFFECT_SEND_TAXI` (`123`, `SpellEffects.cpp:4075-4084`)

use tracing::debug;
use wow_constants::unit::{DeathState, UnitFlags, UnitFlags3};
use wow_core::ObjectGuid;
use wow_data::spell::spell_effect_types as effect_types;
use wow_entities::{Creature, Pet, Player, PlayerSkillLoadState, PlayerSkillRecord};
use wow_packet::packets::spell::SpellTargetData;

use super::SpellExecutionHostLikeCpp;
use super::profession_loot_signals::{
    PendingProfessionLootSignalLikeCpp, push_pending_profession_loot_signal_like_cpp,
};
use super::wotlk_effects::count_pct_from_max_health_like_cpp;

/// Returns whether `effect` is handled by the Wave P2.21 pet/gathering/skill dispatcher.
pub(super) const fn is_pet_or_skill_effect_like_cpp(effect: u32) -> bool {
    matches!(
        effect,
        effect_types::SPELL_EFFECT_SKILL_STEP
            | effect_types::SPELL_EFFECT_LEARN_PET_SPELL
            | effect_types::SPELL_EFFECT_PICKPOCKET
            | effect_types::SPELL_EFFECT_SKINNING
            | effect_types::SPELL_EFFECT_FEED_PET
            | effect_types::SPELL_EFFECT_RESURRECT_PET
            | effect_types::SPELL_EFFECT_SKILL
            | effect_types::SPELL_EFFECT_SEND_TAXI
    )
}

/// C++ `Spell::EffectFeedPet` food level-difference happiness/heal percentage
/// (`SpellEffects.cpp:3506-3514`). Returns `None` if food is >= 30 levels below pet.
#[must_use]
pub(crate) const fn feed_pet_benefit_pct_like_cpp(
    pet_level: i32,
    food_item_level: i32,
) -> Option<i32> {
    let level_diff = pet_level - food_item_level;
    if level_diff >= 30 {
        None
    } else if level_diff >= 20 {
        Some(12)
    } else if level_diff >= 10 {
        Some(25)
    } else {
        Some(50)
    }
}

/// C++ `Spell::EffectSkinning` required skinning skill value formula
/// (`SpellEffects.cpp:3821-3832`).
#[cfg(test)]
#[must_use]
pub(crate) const fn skinning_required_skill_like_cpp(creature_level: i32) -> u16 {
    let req = if creature_level <= 10 {
        1
    } else if creature_level < 20 {
        (creature_level - 10) * 10
    } else {
        creature_level * 5
    };
    if req < 1 {
        1
    } else if req > u16::MAX as i32 {
        u16::MAX
    } else {
        req as u16
    }
}

/// C++ `Spell::EffectSkill` / `SKILL_STEP` tier max-value progression (`75` per tier).
/// Returns `Some((current_value, max_value))` when the player's skill tier advanced.
pub(crate) fn apply_skill_tier_to_player_like_cpp(
    player: &mut Player,
    skill_id: u32,
    tier_step: u16,
) -> Option<(u16, u16)> {
    if skill_id == 0 || tier_step == 0 {
        return None;
    }
    let max_val = tier_step.saturating_mul(75);
    let skills = &mut player.gameplay_state_mut().skills;
    if let Some(existing) = skills.iter_mut().find(|s| s.skill_line_id == skill_id) {
        if existing.step >= tier_step {
            return None;
        }
        existing.step = tier_step;
        existing.max_value = existing.max_value.max(max_val);
        existing.current_value = existing.current_value.max(1);
        if existing.state != PlayerSkillLoadState::New {
            existing.state = PlayerSkillLoadState::Changed;
        }
        return Some((existing.current_value, existing.max_value));
    }
    skills.push(PlayerSkillRecord {
        skill_line_id: skill_id,
        current_value: 1,
        max_value: max_val,
        step: tier_step,
        profession_slot: -1,
        state: PlayerSkillLoadState::New,
    });
    Some((1, max_val))
}

/// Core C++ `Spell::EffectResurrectPet` state transition (`SpellEffects.cpp:4237-4265`).
pub(crate) fn resurrect_pet_entity_like_cpp(
    pet: &mut Pet,
    revive_pct: i32,
    owner_pos: Option<wow_core::Position>,
) -> bool {
    if pet.creature().is_alive() {
        return false;
    }
    if let Some(pos) = owner_pos {
        pet.creature_mut().unit_mut().world_mut().relocate(pos);
    }
    let unit = pet.creature_mut().unit_mut();
    let mut flags = unit.unit_flags_like_cpp();
    flags.remove(UnitFlags::SKINNABLE);
    unit.set_unit_flags_like_cpp(flags);
    unit.set_death_state(DeathState::Alive);
    let max_hp = unit.data().max_health;
    let pct = revive_pct.clamp(1, 100);
    let restored = u64::from(count_pct_from_max_health_like_cpp(max_hp, pct)).max(1);
    unit.set_health(restored.min(max_hp));
    if let Some(ci) = unit.subsystems_mut().control.charm_info.as_mut() {
        ci.is_following = false;
        ci.is_command_attack = false;
        ci.is_command_follow = false;
        ci.is_returning = false;
    }
    true
}

/// Core C++ `Spell::EffectSkinning` creature flag transition (`SpellEffects.cpp:3808-3810`).
pub(crate) fn skin_creature_entity_like_cpp(creature: &mut Creature) -> bool {
    if creature.is_alive() {
        return false;
    }
    let unit = creature.unit_mut();
    let flags = unit.unit_flags_like_cpp();
    let flags3 = unit.unit_flags3_like_cpp();
    if !flags.contains(UnitFlags::SKINNABLE) || flags3.contains(UnitFlags3::ALREADY_SKINNED) {
        return false;
    }
    unit.set_unit_flags_like_cpp(flags - UnitFlags::SKINNABLE);
    unit.set_unit_flags3_like_cpp(flags3 | UnitFlags3::ALREADY_SKINNED);
    unit.world_mut()
        .object_mut()
        .set_dynamic_flag(wow_constants::unit::UnitDynFlags::Lootable as u32);
    true
}

#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_pet_or_skill_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    effect: u32,
    base_points: i32,
    misc_value_1: i32,
    trigger_spell: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    direct_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) {
    let target_item_guid = if !direct_target_data.item.is_empty() {
        direct_target_data.item
    } else {
        fallback_target_data.item
    };

    match effect {
        effect_types::SPELL_EFFECT_SKILL | effect_types::SPELL_EFFECT_SKILL_STEP => {
            if caster_guid != player_guid || misc_value_1 <= 0 || base_points < 1 {
                return;
            }
            let skill_id = misc_value_1 as u32;
            let step = u16::try_from(base_points).unwrap_or(u16::MAX);
            let updated = host
                .core()
                .mutate_canonical_player_like_cpp(|player| {
                    apply_skill_tier_to_player_like_cpp(player, skill_id, step)
                })
                .flatten();
            if let Some((current_value, max_value)) = updated {
                // C++ `Player::SetSkill` (`Player.cpp:5698-5699,5848-5849`):
                // emit both `SkillRaised (7)` and `AchieveSkillStep (40)` outside locks.
                let hub = host.hub_ref();
                if current_value > 0 {
                    let _ = hub.update_achievement_criteria_with_asset_like_cpp(
                        wow_world_core::session::CriteriaTypeLikeCpp::SkillRaised,
                        skill_id,
                        u64::from(current_value),
                    );
                }
                if max_value > 0 {
                    let _ = hub.update_achievement_criteria_with_asset_like_cpp(
                        wow_world_core::session::CriteriaTypeLikeCpp::AchieveSkillStep,
                        skill_id,
                        u64::from(max_value),
                    );
                }
            }
        }
        effect_types::SPELL_EFFECT_LEARN_PET_SPELL => {
            let Ok(learn_spell_id) = u32::try_from(trigger_spell) else {
                return;
            };
            if learn_spell_id == 0 {
                return;
            }
            let pet_guid = if target_guid.is_pet() {
                Some(target_guid)
            } else {
                host.hub_ref().represented_pet_guid_like_cpp()
            };
            let Some(pet_guid) = pet_guid else {
                return;
            };
            mutate_active_map_pet_like_cpp(host, pet_guid, |pet| {
                let _ = pet.learn_spell_like_cpp(learn_spell_id);
            });
        }
        effect_types::SPELL_EFFECT_RESURRECT_PET => {
            if caster_guid != player_guid || base_points < 0 {
                return;
            }
            let Some(pet_guid) = host.hub_ref().represented_pet_guid_like_cpp() else {
                return;
            };
            let owner_pos = host
                .core()
                .canonical_player_snapshot_like_cpp(|p| p.unit().world().position());
            let pct = if base_points == 0 { 100 } else { base_points };
            mutate_active_map_pet_like_cpp(host, pet_guid, |pet| {
                let _ = resurrect_pet_entity_like_cpp(pet, pct, owner_pos);
            });
        }
        effect_types::SPELL_EFFECT_FEED_PET => {
            if caster_guid != player_guid || target_item_guid.is_empty() {
                return;
            }
            let Some(pet_guid) = host.hub_ref().represented_pet_guid_like_cpp() else {
                return;
            };
            let pet_level = read_active_map_pet_like_cpp(host, pet_guid, |pet| {
                pet.creature()
                    .is_alive()
                    .then_some(pet.creature().unit().data().level)
            })
            .flatten();
            let Some(pet_level) = pet_level else {
                return;
            };
            let food_entry = host.core().canonical_player_snapshot_like_cpp(|player| {
                player
                    .inventory_runtime_like_cpp()
                    .item_objects()
                    .get(&target_item_guid)
                    .map(|item| item.object().entry())
            });
            let Some(Some(food_entry)) = food_entry else {
                return;
            };
            let food_item_level = host
                .hub_ref()
                .catalogs
                .item_stats_store()
                .and_then(|s| s.random_property_template(food_entry))
                .map_or(pet_level, |t| i32::from(t.item_level));
            let Some(benefit_pct) = feed_pet_benefit_pct_like_cpp(pet_level, food_item_level)
            else {
                return;
            };

            // Consume 1 food item from canonical Player inventory.
            let consumed = host
                .core()
                .mutate_canonical_player_like_cpp(|player| {
                    let inv = player.inventory_runtime_mut_like_cpp();
                    let cur = inv.item_objects().get(&target_item_guid)?.count();
                    if cur <= 1 {
                        if let Some(slot) = inv
                            .inventory_items()
                            .iter()
                            .find_map(|(&s, r)| (r.guid == target_item_guid).then_some(s))
                        {
                            inv.remove_item_from_slot_like_cpp(slot);
                        }
                        inv.remove_item_object_like_cpp(target_item_guid);
                    } else if let Some(item) = inv.item_objects_mut().get_mut(&target_item_guid) {
                        item.set_count(cur - 1);
                    }
                    Some(())
                })
                .flatten()
                .is_some();

            if consumed {
                mutate_active_map_pet_like_cpp(host, pet_guid, |pet| {
                    let unit = pet.creature_mut().unit_mut();
                    let max_hp = unit.data().max_health;
                    let heal = u64::from(count_pct_from_max_health_like_cpp(max_hp, benefit_pct));
                    let next_hp = unit.data().health.saturating_add(heal).min(max_hp);
                    unit.set_health(next_hp);
                });
            }
        }
        effect_types::SPELL_EFFECT_SKINNING => {
            if caster_guid != player_guid || !target_guid.is_creature() {
                return;
            }
            let skin_outcome = host.core_mut().mutate_world_creature(target_guid, |creature| {
                let level = creature.unit().data().level;
                let entry = creature.unit().world().object().entry();
                let skinned = skin_creature_entity_like_cpp(creature);
                (skinned, entry, level)
            });
            if let Some((true, creature_entry, creature_level)) = skin_outcome {
                let is_elite = host
                    .hub_ref()
                    .catalogs
                    .creature_template_lifecycle_store_like_cpp()
                    .and_then(|store| store.get(creature_entry))
                    .is_some_and(|tpl| matches!(tpl.classification, 1 | 2 | 4));
                push_pending_profession_loot_signal_like_cpp(
                    player_guid,
                    PendingProfessionLootSignalLikeCpp::Skinning {
                        creature_guid: target_guid,
                        creature_entry,
                        creature_level,
                        is_elite,
                        spell_id,
                    },
                );
            }
            debug!(
                account = host.core().account_id,
                target = %target_guid,
                ?skin_outcome,
                "EffectSkinning processed"
            );
        }
        effect_types::SPELL_EFFECT_PICKPOCKET => {
            if caster_guid != player_guid || !target_guid.is_creature() {
                return;
            }
            let pp_info = host
                .core()
                .with_represented_creature_like_cpp(target_guid, |c| {
                    (
                        c.is_alive(),
                        c.unit().world().object().entry(),
                        c.unit().data().level,
                    )
                });
            if let Some((true, creature_entry, creature_level)) = pp_info {
                push_pending_profession_loot_signal_like_cpp(
                    player_guid,
                    PendingProfessionLootSignalLikeCpp::Pickpocket {
                        creature_guid: target_guid,
                        creature_entry,
                        creature_level,
                    },
                );
            }
            debug!(
                account = host.core().account_id,
                target = %target_guid,
                ?pp_info,
                "EffectPickPocket processed"
            );
        }
        effect_types::SPELL_EFFECT_SEND_TAXI => {
            if target_guid != player_guid || misc_value_1 <= 0 {
                return;
            }
            let taxi_path_id = misc_value_1 as u32;
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let mut taxi = player.taxi_state_like_cpp().clone();
                taxi.replace_destinations_like_cpp(vec![taxi_path_id]);
                player.replace_taxi_state_like_cpp(taxi);
            });
        }
        _ => {}
    }
}

fn read_active_map_pet_like_cpp<H: SpellExecutionHostLikeCpp, R>(
    host: &H,
    pet_guid: ObjectGuid,
    f: impl FnOnce(&Pet) -> R,
) -> Option<R> {
    let core = host.core();
    let handle = core.player_handle_like_cpp?;
    let manager_lock = core.canonical_map_manager.as_ref()?;
    let manager = manager_lock.lock().ok()?;
    let wow_map::PlayerResidenceLikeCpp::Active(key) = manager.player_residence_like_cpp(handle)?
    else {
        return None;
    };
    let map_entry = manager.find_map(key.map_id, key.instance_id)?;
    map_entry.map().get_typed_pet(pet_guid).map(f)
}

fn mutate_active_map_pet_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    pet_guid: ObjectGuid,
    f: impl FnOnce(&mut Pet),
) {
    let core = host.core();
    let Some(handle) = core.player_handle_like_cpp else {
        return;
    };
    let Some(manager_lock) = core.canonical_map_manager.as_ref() else {
        return;
    };
    let Ok(mut manager) = manager_lock.lock() else {
        return;
    };
    let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
        manager.player_residence_like_cpp(handle)
    else {
        return;
    };
    if let Some(map_entry) = manager.find_map_mut(key.map_id, key.instance_id)
        && let Some(pet) = map_entry.map_mut().get_typed_pet_mut(pet_guid)
    {
        f(pet);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_core::Position;
    use wow_entities::PetType;

    #[test]
    fn feed_pet_and_skinning_formulas_match_cpp() {
        assert_eq!(feed_pet_benefit_pct_like_cpp(80, 80), Some(50));
        assert_eq!(feed_pet_benefit_pct_like_cpp(80, 70), Some(25));
        assert_eq!(feed_pet_benefit_pct_like_cpp(80, 60), Some(12));
        assert_eq!(feed_pet_benefit_pct_like_cpp(80, 50), None);

        assert_eq!(skinning_required_skill_like_cpp(8), 1);
        assert_eq!(skinning_required_skill_like_cpp(15), 50);
        assert_eq!(skinning_required_skill_like_cpp(60), 300);
        assert_eq!(skinning_required_skill_like_cpp(80), 400);
    }

    #[test]
    fn skill_tier_resurrect_pet_and_skinning_transitions_match_cpp() {
        // Skill tier progression
        let mut player = Player::new(None, false);
        assert_eq!(
            apply_skill_tier_to_player_like_cpp(&mut player, 182, 1),
            Some((1, 75))
        );
        assert_eq!(player.gameplay_state().skills[0].max_value, 75);
        assert_eq!(
            apply_skill_tier_to_player_like_cpp(&mut player, 182, 1),
            None
        );
        assert_eq!(
            apply_skill_tier_to_player_like_cpp(&mut player, 182, 2),
            Some((1, 150))
        );
        assert_eq!(player.gameplay_state().skills[0].max_value, 150);

        // ResurrectPet revives dead pet at pct% HP and clears SKINNABLE
        let owner_guid = ObjectGuid::create_player(1, 1);
        let mut pet = Pet::new(owner_guid, PetType::Hunter);
        pet.creature_mut().unit_mut().set_max_health(1000);
        pet.creature_mut().unit_mut().set_health(0);
        pet.creature_mut()
            .unit_mut()
            .set_death_state(DeathState::Corpse);
        pet.creature_mut()
            .unit_mut()
            .set_unit_flags_like_cpp(UnitFlags::SKINNABLE);
        assert!(resurrect_pet_entity_like_cpp(
            &mut pet,
            50,
            Some(Position::new(10.0, 20.0, 3.0, 1.0))
        ));
        assert!(pet.creature().is_alive());
        assert_eq!(pet.creature().current_health(), 500);
        assert!(
            !pet.creature()
                .unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::SKINNABLE)
        );
        assert!(!resurrect_pet_entity_like_cpp(&mut pet, 50, None));

        // Skinning requires dead + SKINNABLE and sets ALREADY_SKINNED
        let mut beast = Creature::new(false);
        beast.unit_mut().set_max_health(500);
        beast.unit_mut().set_health(0);
        beast.unit_mut().set_death_state(DeathState::Corpse);
        beast
            .unit_mut()
            .set_unit_flags_like_cpp(UnitFlags::SKINNABLE);
        assert!(skin_creature_entity_like_cpp(&mut beast));
        assert!(
            beast
                .unit()
                .unit_flags3_like_cpp()
                .contains(UnitFlags3::ALREADY_SKINNED)
        );
        assert!(
            !beast
                .unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::SKINNABLE)
        );
        assert!(!skin_creature_entity_like_cpp(&mut beast));
    }
}
