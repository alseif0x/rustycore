// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Focused unit tests for [`crate::bind_sight_runtime`].

use std::time::Instant;

use wow_core::guid::HighGuid;
use wow_data::spell::aura_types;
use wow_data::{SpellEffectInfo, SpellInfo};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, Creature, MapObjectRecord, Player, Unit,
};

use super::*;

fn add_player(map: &mut Map, counter: i64) -> ObjectGuid {
    let guid = ObjectGuid::create_player(1, counter);
    let mut p = Player::new(Some(counter as u64), false);
    let u = p.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(Position::ZERO);
    u.world_mut().object_mut().add_to_world();
    map.insert_map_object_record(MapObjectRecord::new_player(p).unwrap())
        .unwrap();
    guid
}

fn add_creature(map: &mut Map, counter: i64) -> ObjectGuid {
    let guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 50, counter);
    let mut c = Creature::new(false);
    let u = c.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().object_mut().set_entry(50);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(Position::ZERO);
    u.world_mut().object_mut().add_to_world();
    map.insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();
    guid
}

fn insert_aura(unit: &mut Unit, slot: u8, spell_id: i32, caster: ObjectGuid, aura_type: i32) {
    let auras = &mut unit.subsystems_mut().auras;
    auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid: caster,
        slot,
        duration_total: 60_000,
        duration_remaining: 60_000,
        stack_count: 1,
        aura_flags: 0,
        effect_mask: 1,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    });
    auras.set_visible(slot, AuraRef::new(spell_id as u32, caster));
    if aura_type != 0 {
        auras.register_applied_aura_type_like_cpp(
            AppliedAuraRef::new(spell_id as u32, caster, slot, 1),
            aura_type,
        );
    }
}

fn test_spell(spell_id: i32, aura_type: i32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: 6,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: Some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: 6,
            effect_aura: aura_type,
            ..Default::default()
        }],
    }
}

#[test]
fn bg_under_map_rescue_hook_installs_and_dispatches() {
    fn hook(map_id: u16, instance_id: u32, _g: ObjectGuid, o: f32) -> Option<Position> {
        (map_id == 559 && instance_id == 7).then(|| Position::new(10.0, 20.0, 30.0, o))
    }
    install_bg_under_map_rescue_hook_like_cpp(hook);
    let g = ObjectGuid::create_player(1, 240_001);
    assert_eq!(
        try_bg_under_map_rescue_like_cpp(559, 7, g, 1.25),
        Some(Position::new(10.0, 20.0, 30.0, 1.25))
    );
    assert_eq!(try_bg_under_map_rescue_like_cpp(0, 0, g, 0.0), None);
}

#[test]
fn bind_sight_viewpoint_apply_and_remove_creature_and_player() {
    let mut map = Map::new(0, 0, 0, 0);
    let caster = add_player(&mut map, 240_101);
    let other = add_player(&mut map, 240_102);
    let npc = add_creature(&mut map, 240_103);

    assert!(apply_bind_sight_viewpoint_on_map_like_cpp(
        &mut map, caster, npc
    ));
    assert!(!apply_bind_sight_viewpoint_on_map_like_cpp(
        &mut map, caster, other
    ));
    assert_eq!(
        map.get_typed_player(caster)
            .unwrap()
            .active_data()
            .farsight_object,
        npc
    );
    assert!(
        map.get_typed_creature(npc)
            .unwrap()
            .unit()
            .subsystems()
            .control
            .shared_vision_guids
            .contains(&caster)
    );
    assert!(!remove_bind_sight_viewpoint_on_map_like_cpp(
        &mut map, caster, other
    ));
    assert!(remove_bind_sight_viewpoint_on_map_like_cpp(
        &mut map, caster, npc
    ));
    assert_eq!(
        map.get_typed_player(caster)
            .unwrap()
            .active_data()
            .farsight_object,
        ObjectGuid::EMPTY
    );
    assert!(
        !map.get_typed_creature(npc)
            .unwrap()
            .unit()
            .subsystems()
            .control
            .shared_vision_guids
            .contains(&caster)
    );

    assert!(apply_bind_sight_viewpoint_on_map_like_cpp(
        &mut map, caster, other
    ));
    assert!(
        map.get_typed_player(other)
            .unwrap()
            .unit()
            .subsystems()
            .control
            .shared_vision_guids
            .contains(&caster)
    );
    assert!(remove_bind_sight_viewpoint_on_map_like_cpp(
        &mut map, caster, other
    ));
    assert!(
        !map.get_typed_player(other)
            .unwrap()
            .unit()
            .subsystems()
            .control
            .shared_vision_guids
            .contains(&caster)
    );
}

#[test]
fn stop_casting_bind_sight_removes_1_2_378_and_preserves_other_casters() {
    assert_eq!(
        STOP_TYPES,
        [
            aura_types::SPELL_AURA_BIND_SIGHT,
            aura_types::SPELL_AURA_MOD_POSSESS,
            aura_types::SPELL_AURA_MOD_POSSESS_PET,
        ]
    );
    let mut map = Map::new(0, 0, 0, 0);
    let caster = add_player(&mut map, 240_201);
    let other = add_player(&mut map, 240_202);
    let npc = add_creature(&mut map, 240_203);

    let mut store = SpellStore::new();
    store.insert(2096, test_spell(2096, aura_types::SPELL_AURA_BIND_SIGHT));
    store.insert(605, test_spell(605, aura_types::SPELL_AURA_MOD_POSSESS));
    store.insert(
        1002,
        test_spell(1002, aura_types::SPELL_AURA_MOD_POSSESS_PET),
    );
    store.insert(589, test_spell(589, 3));

    {
        let u = map.get_typed_creature_mut(npc).unwrap().unit_mut();
        insert_aura(u, 0, 2096, caster, aura_types::SPELL_AURA_BIND_SIGHT);
        insert_aura(u, 1, 605, caster, 0);
        insert_aura(u, 2, 1002, caster, aura_types::SPELL_AURA_MOD_POSSESS_PET);
        insert_aura(u, 3, 2096, other, aura_types::SPELL_AURA_BIND_SIGHT);
        insert_aura(u, 4, 589, caster, 3);
    }

    assert!(apply_bind_sight_viewpoint_on_map_like_cpp(
        &mut map, caster, npc
    ));
    assert!(stop_casting_bind_sight_on_map_like_cpp(
        &mut map,
        caster,
        Some(&store)
    ));
    assert!(!stop_casting_bind_sight_on_map_like_cpp(
        &mut map,
        caster,
        Some(&store)
    ));
    assert_eq!(
        map.get_typed_player(caster)
            .unwrap()
            .active_data()
            .farsight_object,
        ObjectGuid::EMPTY
    );
    let auras = &map
        .get_typed_creature(npc)
        .unwrap()
        .unit()
        .subsystems()
        .auras;
    assert!(auras.runtime_application_like_cpp(0).is_none());
    assert!(auras.runtime_application_like_cpp(1).is_none());
    assert!(auras.runtime_application_like_cpp(2).is_none());
    assert!(auras.runtime_application_like_cpp(3).is_some());
    assert!(auras.runtime_application_like_cpp(4).is_some());
    assert!(auras.visible_auras.contains_key(&3));
    assert!(auras.visible_auras.contains_key(&4));

    // Also verify `spell_store = None` fallback cleans `applied_aura_types` entries on a Player target.
    {
        let u = map.get_typed_player_mut(other).unwrap().unit_mut();
        insert_aura(u, 0, 99_999, caster, aura_types::SPELL_AURA_BIND_SIGHT);
    }
    assert!(apply_bind_sight_viewpoint_on_map_like_cpp(
        &mut map, caster, other
    ));
    assert!(stop_casting_bind_sight_on_map_like_cpp(
        &mut map, caster, None
    ));
    assert!(
        map.get_typed_player(other)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_application_like_cpp(0)
            .is_none()
    );
}
