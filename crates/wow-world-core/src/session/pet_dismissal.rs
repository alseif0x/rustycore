use std::sync::Arc;

use wow_core::ObjectGuid;

impl crate::session::HubMut<'_> {
    /// C++ `Spell::EffectDestroyAllTotems` (`SpellEffects.cpp:4271-4306`):
    /// destroys every occupied totem slot (`0..4`) owned by the active player.
    pub fn destroy_all_represented_totems_like_cpp(&mut self) -> u32 {
        let Some(player_guid) = self.core.player_guid() else {
            return 0;
        };
        let slot_guids: Vec<(u8, ObjectGuid)> = self
            .core
            .canonical_player_snapshot_like_cpp(|player| {
                let slots = &player.unit().subsystems().control.summon_slots;
                (0..4u8)
                    .filter_map(|client_slot| {
                        let slot_id = usize::from(client_slot)
                            .saturating_add(wow_entities::UNIT_SUMMON_SLOT_TOTEM);
                        let guid = slots.get(slot_id).copied().unwrap_or(ObjectGuid::EMPTY);
                        (!guid.is_empty()).then_some((client_slot, guid))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let _ = player_guid;
        let mut destroyed = 0u32;
        for (client_slot, totem_guid) in slot_guids {
            if self.destroy_represented_totem_like_cpp(client_slot, totem_guid) {
                destroyed += 1;
            }
        }
        destroyed
    }

    pub fn destroy_represented_totem_like_cpp(
        &mut self,
        client_slot: u8,
        requested_totem_guid: ObjectGuid,
    ) -> bool {
        let Some(player_guid) = self.core.player_guid() else {
            return false;
        };
        if self.shared().player_moved_unit_guid_like_cpp() != Some(player_guid) {
            return false;
        }

        let slot_id = usize::from(client_slot).saturating_add(wow_entities::UNIT_SUMMON_SLOT_TOTEM);
        if slot_id >= wow_entities::MAX_UNIT_TOTEM_SLOT {
            return false;
        }

        let Some(manager) = self.core.canonical_map_manager.as_ref().map(Arc::clone) else {
            return false;
        };
        let Ok(mut manager) = manager.lock() else {
            return false;
        };
        let map_id = u32::from(self.core.player_map_id_like_cpp());
        let mut instance_id = None;
        manager.do_for_all_maps_with_map_id(map_id, |managed| {
            if instance_id.is_none() && managed.map().get_typed_player(player_guid).is_some() {
                instance_id = Some(managed.instance_id());
            }
        });
        let Some(managed) = manager.find_map_mut(map_id, instance_id.unwrap_or(0)) else {
            return false;
        };
        let map = managed.map_mut();
        let Some(slot_totem_guid) = map
            .get_typed_player(player_guid)
            .map(|player| player.unit().subsystems().control.summon_slots[slot_id])
        else {
            return false;
        };
        if slot_totem_guid.is_empty() {
            return false;
        }

        let matches_cpp_totem = map
            .with_creature_like_cpp(slot_totem_guid, |totem| {
                totem.is_totem_unit_type_like_cpp()
                    && (requested_totem_guid.is_empty() || totem.guid() == requested_totem_guid)
            })
            .unwrap_or(false);
        if !matches_cpp_totem {
            return false;
        }

        let destroyed = match map.remove_from_map_like_cpp(slot_totem_guid, true) {
            Ok(_) => true,
            Err(wow_map::RemoveFromMapError::ObjectNotFound { .. }) => false,
            Err(_) => false,
        };
        if !destroyed {
            return false;
        }

        if let Some(player) = map.get_typed_player_mut(player_guid) {
            let _ = player
                .unit_mut()
                .subsystems_mut()
                .control
                .clear_summon_slot(slot_id);
        }
        drop(manager);
        true
    }

    pub fn cancel_represented_pet_aura_like_cpp(
        &mut self,
        pet_guid: ObjectGuid,
        spell_id: u32,
    ) -> bool {
        if self
            .catalogs
            .spell_store()
            .and_then(|store| store.get(spell_id as i32))
            .is_none()
        {
            return false;
        }

        let Some(player_guid) = self.core.player_guid() else {
            return false;
        };
        let Some(manager) = self.core.canonical_map_manager.as_ref().map(Arc::clone) else {
            return false;
        };
        let Ok(mut manager) = manager.lock() else {
            return false;
        };
        let map_id = u32::from(self.core.player_map_id_like_cpp());
        let mut instance_id = None;
        manager.do_for_all_maps_with_map_id(map_id, |managed| {
            if instance_id.is_none() && managed.map().get_typed_player(player_guid).is_some() {
                instance_id = Some(managed.instance_id());
            }
        });
        let Some(managed) = manager.find_map_mut(map_id, instance_id.unwrap_or(0)) else {
            return false;
        };
        let map = managed.map_mut();
        let owned_or_charmed = map.get_typed_player(player_guid).is_some_and(|player| {
            let control = &player.unit().subsystems().control;
            control.pet_guid() == pet_guid || control.charmed_guid == Some(pet_guid)
        });
        if !owned_or_charmed {
            return false;
        }

        if let Some(pet) = map.get_typed_pet_mut(pet_guid) {
            if !pet.creature().is_alive() {
                drop(manager);
                self.core
                    .send_packet(&wow_packet::packets::pet::PetActionFeedback {
                        spell_id: 0,
                        response: wow_packet::packets::pet::PET_ACTION_FEEDBACK_DEAD_LIKE_CPP,
                    });
                return false;
            }
            let removed = !pet
                .creature_mut()
                .unit_mut()
                .subsystems_mut()
                .auras
                .remove_auras_due_to_spell_like_cpp(spell_id, ObjectGuid::EMPTY, 0)
                .is_empty();
            return removed;
        }

        if let Some(creature) = map.get_typed_creature_mut(pet_guid) {
            if !creature.is_alive() {
                drop(manager);
                self.core
                    .send_packet(&wow_packet::packets::pet::PetActionFeedback {
                        spell_id: 0,
                        response: wow_packet::packets::pet::PET_ACTION_FEEDBACK_DEAD_LIKE_CPP,
                    });
                return false;
            }
            let removed = !creature
                .unit_mut()
                .subsystems_mut()
                .auras
                .remove_auras_due_to_spell_like_cpp(spell_id, ObjectGuid::EMPTY, 0)
                .is_empty();
            return removed;
        }

        false
    }
}
