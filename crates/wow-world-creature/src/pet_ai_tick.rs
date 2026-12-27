// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.17 WotLK 3.4.3 canonical `PetAI::UpdateAI` runtime tick
//! (`PetAI.cpp:130-460`, L19 / #48):
//! - Follow owner (`COMMAND_FOLLOW`, smooth step + >100 yd leash snap)
//! - Stay / MoveTo (`COMMAND_STAY`, `COMMAND_MOVE_TO`)
//! - Assist / Defensive / Aggressive target selection (`PetAI::SelectNextTarget`)
//! - Combat chase & melee swing damage + threat generation on target creature
//! - Automatic combat stop & return to `FOLLOW` when target dies or disappears

use std::f32::consts::FRAC_PI_2;

use wow_core::{ObjectGuid, Position};
use wow_data::SpellStore;
use wow_data::spell::spell_effect_types;
use wow_entities::{
    ACT_ENABLED_LIKE_CPP, CharmInfoState, ReactState, unit_action_button_action_like_cpp,
    unit_action_button_type_like_cpp,
};
use wow_map::{GridLifecycle, Map, TerrainGridLoader};
use wow_packet::packets::pet::{
    COMMAND_ATTACK_LIKE_CPP, COMMAND_FOLLOW_LIKE_CPP, COMMAND_MOVE_TO_LIKE_CPP,
    COMMAND_STAY_LIKE_CPP,
};

/// C++ `PET_FOLLOW_DIST` (`UnitDefines.h`: 1.0 yd).
pub const PET_FOLLOW_DIST_LIKE_CPP: f32 = 1.0;
/// C++ `PET_FOLLOW_ANGLE` (`UnitDefines.h`: PI / 2).
pub const PET_FOLLOW_ANGLE_LIKE_CPP: f32 = FRAC_PI_2;
/// C++ pet follow teleport leash threshold (100 yd).
pub const PET_MAX_FOLLOW_TELEPORT_DIST_LIKE_CPP: f32 = 100.0;
/// Distance beyond which a following pet starts moving toward its follow spot.
pub const PET_FOLLOW_HYSTERESIS_DIST_LIKE_CPP: f32 = 2.5;
/// Pet melee reach in yards.
pub const PET_MELEE_REACH_LIKE_CPP: f32 = 4.0;
/// Default pet run speed in yards/sec (`MOVE_RUN` baseline).
pub const PET_DEFAULT_RUN_SPEED_LIKE_CPP: f32 = 7.0;
/// Default pet base attack swing interval in milliseconds (`BASE_ATTACK_TIME`).
pub const PET_DEFAULT_SWING_MS_LIKE_CPP: u32 = 2_000;

/// Outcome of one canonical [`step_pet_ai_tick_like_cpp`] evaluation.
#[derive(Debug, Clone, PartialEq)]
pub enum PetAiTickActionLikeCpp {
    Idle,
    Followed {
        new_position: Position,
        teleported: bool,
    },
    Chased {
        target_guid: ObjectGuid,
        new_position: Position,
    },
    MeleeHit {
        target_guid: ObjectGuid,
        damage: u32,
        target_killed: bool,
    },
    TargetCleared,
}

/// C++ `Unit::GetClosePoint` follow offset beside owner (`PetAI.cpp`).
#[must_use]
pub fn compute_pet_follow_position_like_cpp(
    owner_pos: Position,
    follow_dist: f32,
    follow_angle: f32,
) -> Position {
    let angle = owner_pos.orientation + follow_angle;
    Position::new(
        owner_pos.x + follow_dist * angle.cos(),
        owner_pos.y + follow_dist * angle.sin(),
        owner_pos.z,
        owner_pos.orientation,
    )
}

/// Step smoothly from `from` toward `to` by at most `max_step` yards.
#[must_use]
pub fn step_position_toward_like_cpp(from: Position, to: Position, max_step: f32) -> Position {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let dz = to.z - from.z;
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    if dist <= max_step || dist < 1e-4 {
        return Position::new(to.x, to.y, to.z, dy.atan2(dx));
    }
    let ratio = max_step / dist;
    Position::new(
        from.x + dx * ratio,
        from.y + dy * ratio,
        from.z + dz * ratio,
        dy.atan2(dx),
    )
}

/// Advance one canonical Pet AI tick (`PetAI::UpdateAI`) on `map`.
///
/// Updates `swing_timer_ms` in place, relocates the pet when following/chasing,
/// and applies pet melee damage + threat against live creature targets.
pub fn step_pet_ai_tick_like_cpp<Terrain, Lifecycle>(
    map: &mut Map<Terrain, Lifecycle>,
    pet_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    diff_ms: u32,
    swing_timer_ms: &mut u32,
) -> PetAiTickActionLikeCpp
where
    Terrain: TerrainGridLoader,
    Lifecycle: GridLifecycle,
{
    *swing_timer_ms = swing_timer_ms.saturating_sub(diff_ms);

    let Some((owner_pos, owner_attacking)) = map
        .get_typed_player(owner_guid)
        .map(|p| (p.unit().world().position(), p.unit().attacking()))
    else {
        return PetAiTickActionLikeCpp::Idle;
    };

    let Some((
        pet_alive,
        pet_pos,
        react_state,
        command_state,
        current_attacking,
        pet_dmg,
        pet_swing_ms,
    )) = map.get_typed_pet(pet_guid).map(|pet| {
        let creature = pet.creature();
        let unit = creature.unit();
        let cmd = unit
            .subsystems()
            .control
            .charm_info
            .as_ref()
            .map_or(COMMAND_FOLLOW_LIKE_CPP, |ci| ci.command_state);
        let avg_dmg = crate::pet_progression_tick::compute_pet_melee_damage_like_cpp(pet);
        let swing = PET_DEFAULT_SWING_MS_LIKE_CPP;
        (
            creature.is_alive(),
            creature.position(),
            creature.react_state(),
            cmd,
            unit.attacking(),
            avg_dmg.max(1),
            swing,
        )
    })
    else {
        return PetAiTickActionLikeCpp::Idle;
    };

    if !pet_alive {
        return PetAiTickActionLikeCpp::Idle;
    }

    // 1. Validate current combat target or select owner's target for Defensive/Aggressive pets.
    let mut target_guid = current_attacking;
    if let Some(tguid) = target_guid {
        let target_alive = map.get_typed_creature(tguid).is_some_and(|c| c.is_alive());
        if !target_alive {
            if let Some(pet) = map.get_typed_pet_mut(pet_guid) {
                pet.creature_mut().combat_stop();
                if command_state == COMMAND_ATTACK_LIKE_CPP
                    && let Some(ci) = pet
                        .creature_mut()
                        .unit_mut()
                        .subsystems_mut()
                        .control
                        .charm_info
                        .as_mut()
                {
                    ci.command_state = COMMAND_FOLLOW_LIKE_CPP;
                }
            }
            return PetAiTickActionLikeCpp::TargetCleared;
        }
    } else if react_state != ReactState::Passive
        && command_state != COMMAND_STAY_LIKE_CPP
        && let Some(owner_target) = owner_attacking
        && map
            .get_typed_creature(owner_target)
            .is_some_and(|c| c.is_alive())
    {
        if let Some(pet) = map.get_typed_pet_mut(pet_guid) {
            pet.creature_mut()
                .unit_mut()
                .set_attacking(Some(owner_target));
        }
        target_guid = Some(owner_target);
    }

    let max_step = PET_DEFAULT_RUN_SPEED_LIKE_CPP * (diff_ms as f32 / 1000.0).max(0.0);

    // 2. Chase and melee swing against active creature target.
    if let Some(tguid) = target_guid
        && let Some(target_pos) = map.get_typed_creature(tguid).map(|c| c.position())
    {
        let dist = pet_pos.distance(&target_pos);
        if dist > PET_MELEE_REACH_LIKE_CPP {
            let next_pos = step_position_toward_like_cpp(pet_pos, target_pos, max_step);
            let _ = map.relocate_map_object_like_cpp(pet_guid, next_pos);
            return PetAiTickActionLikeCpp::Chased {
                target_guid: tguid,
                new_position: next_pos,
            };
        }
        if *swing_timer_ms == 0 {
            *swing_timer_ms = pet_swing_ms;
            let mut killed = false;
            let _ = map.with_creature_mut_like_cpp(tguid, |target| {
                if !target.is_alive() {
                    return;
                }
                let prev_hp = target.current_health();
                let next_hp = prev_hp.saturating_sub(u64::from(pet_dmg));
                target.unit_mut().set_health(next_hp);
                if next_hp == 0 {
                    killed = true;
                    target.combat_stop();
                } else {
                    let combat = &mut target.unit_mut().subsystems_mut().combat;
                    let _ = combat.set_in_combat_with(pet_guid, false, false);
                    combat.add_threat(pet_guid, pet_dmg as f32);
                }
            });
            return PetAiTickActionLikeCpp::MeleeHit {
                target_guid: tguid,
                damage: pet_dmg,
                target_killed: killed,
            };
        }
        return PetAiTickActionLikeCpp::Idle;
    }

    // 3. Follow owner when in COMMAND_FOLLOW (`PetAI.cpp`).
    if command_state == COMMAND_FOLLOW_LIKE_CPP {
        let follow_pos = compute_pet_follow_position_like_cpp(
            owner_pos,
            PET_FOLLOW_DIST_LIKE_CPP,
            PET_FOLLOW_ANGLE_LIKE_CPP,
        );
        let dist = pet_pos.distance(&follow_pos);
        if dist > PET_MAX_FOLLOW_TELEPORT_DIST_LIKE_CPP {
            let _ = map.relocate_map_object_like_cpp(pet_guid, follow_pos);
            return PetAiTickActionLikeCpp::Followed {
                new_position: follow_pos,
                teleported: true,
            };
        }
        if dist > PET_FOLLOW_HYSTERESIS_DIST_LIKE_CPP && max_step > 0.0 {
            let next_pos = step_position_toward_like_cpp(pet_pos, follow_pos, max_step);
            let _ = map.relocate_map_object_like_cpp(pet_guid, next_pos);
            return PetAiTickActionLikeCpp::Followed {
                new_position: next_pos,
                teleported: false,
            };
        }
    }

    // COMMAND_STAY / COMMAND_MOVE_TO hold current position.
    let _ = COMMAND_MOVE_TO_LIKE_CPP;
    PetAiTickActionLikeCpp::Idle
}

/// Pet action-bar slot range for pet spells (`ACTION_BAR_INDEX_PET_SPELL_START..END`).
pub const PET_AUTOCAST_SLOT_START_LIKE_CPP: usize = 3;
pub const PET_AUTOCAST_SLOT_END_LIKE_CPP: usize = 7;

/// Select the first ready autocast pet spell from `charm_info.action_bar`
/// (`PetAI::UpdateAI`, `PetAI.cpp:270-335`).
///
/// Scans spell slots `3..7` for entries marked `ACT_ENABLED_LIKE_CPP` (`0xC1`)
/// with a non-zero spell ID where `is_ready(spell_id)` returns `true`.
#[must_use]
pub fn select_pet_autocast_spell_like_cpp(
    charm_info: &CharmInfoState,
    mut is_ready: impl FnMut(u32) -> bool,
) -> Option<u32> {
    for &packed in
        &charm_info.action_bar[PET_AUTOCAST_SLOT_START_LIKE_CPP..PET_AUTOCAST_SLOT_END_LIKE_CPP]
    {
        if unit_action_button_type_like_cpp(packed) != ACT_ENABLED_LIKE_CPP {
            continue;
        }
        let spell_id = unit_action_button_action_like_cpp(packed);
        if spell_id != 0 && is_ready(spell_id) {
            return Some(spell_id);
        }
    }
    None
}

/// Outcome of one pet autocast spell attempt during combat (`PetAI::UpdateAI`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetAutoCastOutcomeLikeCpp {
    pub spell_id: u32,
    pub target_guid: ObjectGuid,
    pub damage_applied: u32,
    pub target_killed: bool,
}

/// Evaluate and execute the pet's first ready autocast spell against its active
/// creature target on `map` (`PetAI::UpdateAI`, `PetAI.cpp:270-335`).
pub fn try_pet_autocast_spell_like_cpp<Terrain, Lifecycle>(
    map: &mut Map<Terrain, Lifecycle>,
    pet_guid: ObjectGuid,
    spell_store: Option<&SpellStore>,
    is_ready: impl FnMut(u32) -> bool,
) -> Option<PetAutoCastOutcomeLikeCpp>
where
    Terrain: TerrainGridLoader,
    Lifecycle: GridLifecycle,
{
    let (target_guid, spell_id) = {
        let pet = map.get_typed_pet(pet_guid)?;
        let creature = pet.creature();
        if !creature.is_alive() {
            return None;
        }
        let target_guid = creature.unit().attacking()?;
        let ci = creature.unit().subsystems().control.charm_info.as_ref()?;
        let spell_id = select_pet_autocast_spell_like_cpp(ci, is_ready)?;
        (target_guid, spell_id)
    };
    if !target_guid.is_creature()
        || !map
            .get_typed_creature(target_guid)
            .is_some_and(|c| c.is_alive())
    {
        return None;
    }

    let base_damage = spell_store
        .and_then(|s| s.get(spell_id as i32))
        .map(|info| {
            info.effects()
                .iter()
                .filter(|eff| {
                    matches!(
                        eff.effect,
                        spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
                            | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
                            | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG
                    )
                })
                .filter_map(|eff| u32::try_from(eff.effect_base_points).ok())
                .fold(0u32, u32::saturating_add)
        })
        .unwrap_or(0);

    let mut damage_applied = 0u32;
    let mut target_killed = false;
    if base_damage > 0 {
        let _ = map.with_creature_mut_like_cpp(target_guid, |target| {
            if !target.is_alive() {
                return;
            }
            let prev = target.current_health();
            let next = prev.saturating_sub(u64::from(base_damage));
            damage_applied = (prev - next).min(u64::from(u32::MAX)) as u32;
            target.unit_mut().set_health(next);
            if next == 0 {
                target_killed = true;
                target.combat_stop();
            } else {
                let combat = &mut target.unit_mut().subsystems_mut().combat;
                let _ = combat.set_in_combat_with(pet_guid, false, false);
                combat.add_threat(pet_guid, damage_applied as f32);
            }
        });
    }

    Some(PetAutoCastOutcomeLikeCpp {
        spell_id,
        target_guid,
        damage_applied,
        target_killed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_core::guid::HighGuid;
    use wow_entities::{CharmInfoState, Creature, MapObjectRecord, Pet, PetType, Player};
    use wow_map::MapManager;

    fn test_map_with_owner_pet_and_mob() -> (MapManager, ObjectGuid, ObjectGuid, ObjectGuid) {
        let mut mgr = MapManager::new(300_000, 10);
        let map = mgr.create_world_map(0, 0).map_mut();
        let owner_guid = ObjectGuid::create_player(1, 10);
        let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 100, 1);
        let mob_guid = ObjectGuid::create_creature_like_cpp(0, 0, 200, 1);

        let mut owner = Player::new(Some(10), false);
        owner.unit_mut().world_mut().object_mut().create(owner_guid);
        owner.unit_mut().world_mut().set_map(0, 0).unwrap();
        owner
            .unit_mut()
            .world_mut()
            .relocate(Position::new(50.0, 50.0, 0.0, 0.0));
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(owner).unwrap())
            .unwrap();

        let mut pet = Pet::new(owner_guid, PetType::Hunter);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(pet_guid);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .set_map(0, 0)
            .unwrap();
        pet.creature_mut().unit_mut().set_max_health(500);
        pet.creature_mut().unit_mut().set_health(500);
        pet.creature_mut().unit_mut().set_level(20);
        pet.creature_mut().set_react_state(ReactState::Defensive);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(50.0, 50.0, 0.0, 0.0));
        let mut ci = CharmInfoState::default();
        ci.command_state = COMMAND_FOLLOW_LIKE_CPP;
        pet.creature_mut()
            .unit_mut()
            .subsystems_mut()
            .control
            .charm_info = Some(ci);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_pet(pet).unwrap())
            .unwrap();

        let mut mob = Creature::new(false);
        mob.unit_mut().world_mut().object_mut().create(mob_guid);
        mob.unit_mut().world_mut().set_map(0, 0).unwrap();
        mob.unit_mut().set_max_health(100);
        mob.unit_mut().set_health(100);
        mob.unit_mut()
            .world_mut()
            .relocate(Position::new(52.0, 50.0, 0.0, 0.0));
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(mob).unwrap())
            .unwrap();

        (mgr, owner_guid, pet_guid, mob_guid)
    }

    #[test]
    fn pet_ai_follows_teleports_on_leash_and_holds_on_stay() {
        let (mut mgr, owner_guid, pet_guid, _) = test_map_with_owner_pet_and_mob();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mut swing = 0u32;

        // Place pet 10 yd behind owner -> smooth follow step
        let _ = map.relocate_map_object_like_cpp(pet_guid, Position::new(40.0, 50.0, 0.0, 0.0));
        match step_pet_ai_tick_like_cpp(map, pet_guid, owner_guid, 500, &mut swing) {
            PetAiTickActionLikeCpp::Followed { teleported, .. } => assert!(!teleported),
            other => panic!("expected smooth follow, got {other:?}"),
        }

        // Place pet 150 yd away -> leash teleport snap
        let _ = map.relocate_map_object_like_cpp(pet_guid, Position::new(200.0, 50.0, 0.0, 0.0));
        match step_pet_ai_tick_like_cpp(map, pet_guid, owner_guid, 500, &mut swing) {
            PetAiTickActionLikeCpp::Followed { teleported, .. } => assert!(teleported),
            other => panic!("expected leash teleport, got {other:?}"),
        }

        // COMMAND_STAY holds position even when far
        let _ = map.relocate_map_object_like_cpp(pet_guid, Position::new(20.0, 50.0, 0.0, 0.0));
        map.get_typed_pet_mut(pet_guid)
            .unwrap()
            .creature_mut()
            .unit_mut()
            .subsystems_mut()
            .control
            .charm_info
            .as_mut()
            .unwrap()
            .command_state = COMMAND_STAY_LIKE_CPP;
        assert_eq!(
            step_pet_ai_tick_like_cpp(map, pet_guid, owner_guid, 500, &mut swing),
            PetAiTickActionLikeCpp::Idle
        );
    }

    #[test]
    fn pet_ai_attacks_builds_threat_and_clears_target_on_death() {
        let (mut mgr, owner_guid, pet_guid, mob_guid) = test_map_with_owner_pet_and_mob();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mut swing = 0u32;

        // Command pet to attack mob (2 yd away, 100 HP; configured weapon bounds 55..65 -> avg 60)
        {
            let pet = map.get_typed_pet_mut(pet_guid).unwrap();
            pet.creature_mut().ai_ownership_mut().min_damage = 55;
            pet.creature_mut().ai_ownership_mut().max_damage = 65;
            pet.creature_mut().unit_mut().set_attacking(Some(mob_guid));
            pet.creature_mut()
                .unit_mut()
                .subsystems_mut()
                .control
                .charm_info
                .as_mut()
                .unwrap()
                .command_state = COMMAND_ATTACK_LIKE_CPP;
        }

        // First swing deals 60 damage and builds 60 threat
        match step_pet_ai_tick_like_cpp(map, pet_guid, owner_guid, 100, &mut swing) {
            PetAiTickActionLikeCpp::MeleeHit {
                target_guid,
                damage,
                target_killed,
            } => {
                assert_eq!(target_guid, mob_guid);
                assert_eq!(damage, 60);
                assert!(!target_killed);
            }
            other => panic!("expected first melee hit, got {other:?}"),
        }
        assert_eq!(
            map.get_typed_creature(mob_guid).unwrap().current_health(),
            40
        );
        assert!(
            map.get_typed_creature(mob_guid)
                .unwrap()
                .unit()
                .subsystems()
                .combat
                .threat_value(pet_guid)
                .unwrap_or(0.0)
                >= 60.0
        );

        // Second swing after 2000ms kills mob
        match step_pet_ai_tick_like_cpp(map, pet_guid, owner_guid, 2_000, &mut swing) {
            PetAiTickActionLikeCpp::MeleeHit { target_killed, .. } => assert!(target_killed),
            other => panic!("expected lethal melee hit, got {other:?}"),
        }

        // Next tick clears dead target and restores COMMAND_FOLLOW
        assert_eq!(
            step_pet_ai_tick_like_cpp(map, pet_guid, owner_guid, 100, &mut swing),
            PetAiTickActionLikeCpp::TargetCleared
        );
        let cmd = map
            .get_typed_pet(pet_guid)
            .unwrap()
            .creature()
            .unit()
            .subsystems()
            .control
            .charm_info
            .as_ref()
            .unwrap()
            .command_state;
        assert_eq!(cmd, COMMAND_FOLLOW_LIKE_CPP);
    }

    #[test]
    fn pet_autocast_selects_enabled_ready_spell_and_deals_damage_like_cpp() {
        let (mut mgr, _owner_guid, pet_guid, mob_guid) = test_map_with_owner_pet_and_mob();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();

        {
            let pet = map.get_typed_pet_mut(pet_guid).unwrap();
            pet.creature_mut().unit_mut().set_attacking(Some(mob_guid));
            let ci = pet
                .creature_mut()
                .unit_mut()
                .subsystems_mut()
                .control
                .charm_info
                .as_mut()
                .unwrap();
            // Slot 3: disabled spell 17253; Slot 4: enabled Bite (17255) on cooldown; Slot 5: enabled Claw (16827) ready.
            ci.action_bar[3] = wow_entities::make_unit_action_button_like_cpp(
                17253,
                wow_entities::ACT_DISABLED_LIKE_CPP,
            );
            ci.action_bar[4] =
                wow_entities::make_unit_action_button_like_cpp(17255, ACT_ENABLED_LIKE_CPP);
            ci.action_bar[5] =
                wow_entities::make_unit_action_button_like_cpp(16827, ACT_ENABLED_LIKE_CPP);
        }

        let mut spell_store = SpellStore::new();
        let claw = wow_data::SpellInfo {
            spell_id: 16827,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 45,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 45,
                ..Default::default()
            }],
        };
        spell_store.insert(16827, claw);

        let outcome =
            try_pet_autocast_spell_like_cpp(map, pet_guid, Some(&spell_store), |spell_id| {
                spell_id != 17255
            })
            .expect("ready autocast spell executes");
        assert_eq!(outcome.spell_id, 16827);
        assert_eq!(outcome.target_guid, mob_guid);
        assert_eq!(outcome.damage_applied, 45);
        assert!(!outcome.target_killed);
        assert_eq!(
            map.get_typed_creature(mob_guid).unwrap().current_health(),
            55
        );
    }
}
