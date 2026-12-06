// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Map-owned area-spell `DynamicObject` lifecycle (`Spell::EffectPersistentAA`,
//! `DynamicObject::Delay`, removal, and radius unit collection for `#35`).

use wow_core::{ObjectGuid, Position, guid::HighGuid};
use wow_entities::{DynamicObject, DynamicObjectType};

use super::{AccessorObjectKind, Map, MapObjectRecord};

impl Map {
    /// Map-owned area-spell `DynamicObject` creation (`Spell::EffectPersistentAA`,
    /// `SpellEffects.cpp:1441-1486`, `DynamicObject::CreateDynamicObject` with
    /// `DYNAMIC_OBJECT_AREA_SPELL` and `isWorldObject = false`).
    #[allow(clippy::too_many_arguments)]
    pub fn create_area_spell_dynamic_object_like_cpp(
        &mut self,
        caster_guid: ObjectGuid,
        spell_id: u32,
        spell_x_spell_visual_id: i32,
        dest: Position,
        radius: f32,
        duration_ms: i32,
        cast_time_ms: u64,
        realm_id: u16,
        server_id: u32,
    ) -> Result<ObjectGuid, &'static str> {
        let caster_world = if caster_guid.is_player() {
            self.get_typed_player(caster_guid)
                .map(|player| player.unit().world())
        } else if caster_guid.is_creature() {
            self.get_typed_creature(caster_guid)
                .map(|creature| creature.unit().world())
        } else if caster_guid.is_pet() {
            self.get_typed_pet(caster_guid)
                .map(|pet| pet.creature().unit().world())
        } else {
            None
        }
        .ok_or("Area DynamicObject caster missing on map")?;
        if !caster_world.object().is_in_world() {
            return Err("Area DynamicObject caster not in world");
        }
        if !dest.is_valid_map_coord_like_cpp() {
            return Err("Area DynamicObject destination invalid");
        }
        if self.map_id > 0x1FFF {
            return Err("Area DynamicObject map id out of GUID range");
        }
        let spell_id_i32 =
            i32::try_from(spell_id).map_err(|_| "Area DynamicObject spell id overflow")?;
        let cast_time_ms_u32 = u32::try_from(cast_time_ms).unwrap_or(u32::MAX);
        let inherited_phase_shift = caster_world.phase_shift().clone();
        let inherited_suppressed_phase_shift = caster_world.suppressed_phase_shift().clone();

        let low_guid = self
            .generate_low_guid_like_cpp(HighGuid::DynamicObject)
            .map_err(|_| "Area DynamicObject low GUID sequence exhausted")?;
        let dynamic_object_guid = ObjectGuid::create_world_object(
            HighGuid::DynamicObject,
            0,
            realm_id,
            self.map_id as u16,
            server_id,
            spell_id,
            low_guid,
        );

        let mut dynamic_object = DynamicObject::new(false);
        dynamic_object
            .world_mut()
            .object_mut()
            .create(dynamic_object_guid);
        dynamic_object
            .world_mut()
            .set_map(self.map_id, self.instance_id)
            .map_err(|_| "Area DynamicObject failed to attach map")?;
        dynamic_object.world_mut().relocate(dest);
        *dynamic_object.world_mut().phase_shift_mut() = inherited_phase_shift;
        *dynamic_object.world_mut().suppressed_phase_shift_mut() = inherited_suppressed_phase_shift;
        dynamic_object.world_mut().object_mut().set_entry(spell_id);
        dynamic_object.world_mut().object_mut().set_scale(1.0);
        dynamic_object.set_caster_guid(caster_guid);
        dynamic_object.set_dynamic_object_type(DynamicObjectType::AreaSpell);
        dynamic_object.set_spell_visual_id(spell_x_spell_visual_id);
        dynamic_object.set_spell_id(spell_id_i32);
        dynamic_object.set_radius(radius);
        dynamic_object.set_cast_time_ms(cast_time_ms_u32);
        dynamic_object.bind_to_caster(caster_guid);
        dynamic_object.set_duration(duration_ms);

        let record = MapObjectRecord::new_dynamic_object(dynamic_object)
            .map_err(|_| "Area DynamicObject record validation failed")?;
        self.add_map_object_record_to_map_like_cpp(record)
            .map_err(|_| "Area DynamicObject add-to-map failed")?;
        Ok(dynamic_object_guid)
    }

    /// C++ `DynamicObject::Delay(delaytime)` (`DynamicObject.cpp:189-192`):
    /// shortens the active area DynamicObject's remaining duration and removes
    /// it from the map if duration reaches `<= 0`.
    pub fn delay_area_dynamic_object_like_cpp(
        &mut self,
        dynamic_object_guid: ObjectGuid,
        delay_ms: i32,
    ) -> bool {
        let Some(dyn_obj) = self.get_typed_dynamic_object_mut(dynamic_object_guid) else {
            return false;
        };
        dyn_obj.delay(delay_ms);
        if dyn_obj.duration_ms() <= 0 {
            let _ = self.remove_from_map_like_cpp(dynamic_object_guid, true);
        }
        true
    }

    /// Remove a single area-spell `DynamicObject` through the canonical map
    /// remove path (used on channel cancel/finish or expiry).
    pub fn remove_area_dynamic_object_like_cpp(&mut self, dynamic_object_guid: ObjectGuid) -> bool {
        if self.get_typed_dynamic_object(dynamic_object_guid).is_none() {
            return false;
        }
        self.remove_from_map_like_cpp(dynamic_object_guid, true)
            .is_ok()
    }

    /// Collect GUIDs of alive units (creatures and players) currently inside an
    /// area spell's radius on this map (distance <= radius + bounding reach).
    pub fn collect_alive_units_in_radius_like_cpp(
        &self,
        center: Position,
        radius: f32,
    ) -> Vec<ObjectGuid> {
        let mut units = Vec::new();
        for (guid, record) in self.entity_world.iter() {
            let unit = match record.kind() {
                AccessorObjectKind::Creature => record.creature().map(wow_entities::Creature::unit),
                AccessorObjectKind::Player => record.player().map(wow_entities::Player::unit),
                _ => None,
            };
            let Some(unit) = unit else {
                continue;
            };
            if !unit.is_alive() || !unit.world().object().is_in_world() {
                continue;
            }
            let reach = unit.data().bounding_radius.max(0.0);
            if unit.world().position().distance(&center) <= radius + reach {
                units.push(*guid);
            }
        }
        units.sort_by_key(ObjectGuid::to_raw_bytes);
        units
    }
}
