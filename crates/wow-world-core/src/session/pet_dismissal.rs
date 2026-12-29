use std::sync::Arc;

use wow_core::{ObjectGuid, Position};
use wow_entities::AppliedAuraRef;
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::update::UpdateObject;

fn strip_totem_aura_from_map_unit_like_cpp(
    map: &mut wow_map::Map,
    target_guid: ObjectGuid,
    spell_id: i32,
    caster_guid: ObjectGuid,
) -> Option<(u8, Position)> {
    let unit = if target_guid.is_player() {
        map.get_typed_player_mut(target_guid).map(|p| p.unit_mut())
    } else if target_guid.is_pet() {
        map.get_typed_pet_mut(target_guid)
            .map(|p| p.creature_mut().unit_mut())
    } else if target_guid.is_creature_or_vehicle() {
        map.get_typed_creature_mut(target_guid)
            .map(|c| c.unit_mut())
    } else {
        None
    }?;
    let pos = unit.world().position();
    let spell_u32 = u32::try_from(spell_id).unwrap_or(0);
    let auras = &mut unit.subsystems_mut().auras;
    let slot = auras
        .runtime_applications_like_cpp()
        .values()
        .find(|a| a.spell_id == spell_id && a.caster_guid == caster_guid)
        .map(|a| a.slot)
        .or_else(|| {
            auras
                .visible_auras
                .iter()
                .find(|(_, r)| r.spell_id == spell_u32 && r.caster_guid == caster_guid)
                .map(|(&s, _)| s)
        })?;
    let matching: Vec<AppliedAuraRef> = auras
        .applied_auras
        .iter()
        .copied()
        .filter(|a| a.spell_id == spell_u32 && a.caster_guid == caster_guid)
        .collect();
    for applied in matching {
        let _ = auras.unapply_aura(applied, 0);
    }
    let _ = auras.clear_visible(slot);
    let _ = auras.remove_runtime_application_like_cpp(slot);
    Some((slot, pos))
}

impl crate::session::HubMut<'_> {
    /// C++ `Spell::EffectDestroyAllTotems` (`SpellEffects.cpp:4271-4306`):
    /// destroys every occupied totem slot (`0..4`) owned by the active player,
    /// returning each destroyed totem's `CreatedBySpell` for Totemic Recall mana refund.
    pub fn destroy_all_represented_totems_returning_spells_like_cpp(&mut self) -> Vec<i32> {
        let Some(_player_guid) = self.core.player_guid() else {
            return Vec::new();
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
        let mut destroyed_spells = Vec::new();
        for (client_slot, totem_guid) in slot_guids {
            if let Some(created_spell_id) = self
                .destroy_represented_totem_returning_created_spell_like_cpp(client_slot, totem_guid)
            {
                destroyed_spells.push(created_spell_id);
            }
        }
        destroyed_spells
    }

    /// C++ `Spell::EffectDestroyAllTotems` (`SpellEffects.cpp:4271-4306`):
    /// destroys every occupied totem slot (`0..4`) owned by the active player.
    pub fn destroy_all_represented_totems_like_cpp(&mut self) -> u32 {
        self.destroy_all_represented_totems_returning_spells_like_cpp()
            .len() as u32
    }

    pub fn destroy_represented_totem_like_cpp(
        &mut self,
        client_slot: u8,
        requested_totem_guid: ObjectGuid,
    ) -> bool {
        let Some(player_guid) = self.core.player_guid() else {
            return false;
        };
        // C++ `WorldSession::HandleTotemDestroyed` (`SpellHandler.cpp`):
        // reject client dismiss only while actively controlling/moving another unit.
        if self
            .shared()
            .player_moved_unit_guid_like_cpp()
            .is_some_and(|moved| moved != player_guid)
        {
            return false;
        }
        self.destroy_represented_totem_returning_created_spell_like_cpp(
            client_slot,
            requested_totem_guid,
        )
        .is_some()
    }

    /// C++ `Totem::UnSummon` (`Totem.cpp:100-143`) + `HandleTotemDestroyed` (`SpellHandler.cpp`):
    /// strips the totem's owned area auras from owner and party/raid targets, removes the totem
    /// from the canonical map, clears `m_SummonSlot[slot]`, emits out-of-range visibility cleanup
    /// and slot-clear `SMSG_AURA_UPDATE` packets strictly outside `MapManager`, and returns the
    /// totem's `CreatedBySpell`.
    pub fn destroy_represented_totem_returning_created_spell_like_cpp(
        &mut self,
        client_slot: u8,
        requested_totem_guid: ObjectGuid,
    ) -> Option<i32> {
        let player_guid = self.core.player_guid()?;

        let slot_id = usize::from(client_slot).saturating_add(wow_entities::UNIT_SUMMON_SLOT_TOTEM);
        if slot_id >= wow_entities::MAX_UNIT_TOTEM_SLOT {
            return None;
        }

        let manager = self.core.canonical_map_manager.as_ref().map(Arc::clone)?;
        let map_id = u32::from(self.core.player_map_id_like_cpp());
        let resolved_instance_id;
        let slot_totem_guid;
        let mut totem_pos = Position::ZERO;
        let mut created_by_spell_id = 0i32;
        let mut aura_clears: Vec<(ObjectGuid, Position, AuraUpdate)> = Vec::new();

        {
            let mut manager = manager.lock().ok()?;
            let mut instance_id = None;
            manager.do_for_all_maps_with_map_id(map_id, |managed| {
                if instance_id.is_none() && managed.map().get_typed_player(player_guid).is_some() {
                    instance_id = Some(managed.instance_id());
                }
            });
            resolved_instance_id = instance_id.unwrap_or(0);
            let managed = manager.find_map_mut(map_id, resolved_instance_id)?;
            let map = managed.map_mut();
            slot_totem_guid = map
                .get_typed_player(player_guid)
                .map(|player| player.unit().subsystems().control.summon_slots[slot_id])?;
            if slot_totem_guid.is_empty() {
                return None;
            }

            let mut owned_strip_work: Vec<(i32, ObjectGuid, Vec<ObjectGuid>)> = Vec::new();
            let mut fallback_spells: [u32; 2] = [0; 2];
            let matches_cpp_totem = map
                .with_creature_mut_like_cpp(slot_totem_guid, |totem| {
                    if !totem.is_totem_unit_type_like_cpp()
                        || (!requested_totem_guid.is_empty()
                            && totem.guid() != requested_totem_guid)
                    {
                        return false;
                    }
                    totem_pos = totem.position();
                    created_by_spell_id = totem
                        .runtime_like_cpp()
                        .totem_runtime_like_cpp
                        .map(|t| t.created_by_spell_id)
                        .filter(|&id| id > 0)
                        .unwrap_or_else(|| totem.unit().data().created_by_spell);
                    let spells = totem.spells();
                    fallback_spells = [spells[0], spells[1]];
                    for owned in totem
                        .unit_mut()
                        .subsystems_mut()
                        .auras
                        .owned_unit_area_auras_mut_like_cpp()
                        .drain(..)
                    {
                        let targets = owned.applied_targets.into_iter().map(|(g, _)| g).collect();
                        owned_strip_work.push((owned.spell_id, owned.caster_guid, targets));
                    }
                    totem.combat_stop();
                    true
                })
                .unwrap_or(false);
            if !matches_cpp_totem {
                return None;
            }

            for (spell_id, caster_guid, targets) in owned_strip_work {
                for target_guid in targets {
                    if target_guid == slot_totem_guid {
                        continue;
                    }
                    if let Some((slot, pos)) = strip_totem_aura_from_map_unit_like_cpp(
                        map,
                        target_guid,
                        spell_id,
                        caster_guid,
                    ) {
                        aura_clears.push((
                            target_guid,
                            pos,
                            AuraUpdate {
                                unit_guid: target_guid,
                                update_all: false,
                                auras: vec![AuraInfoLikeCpp {
                                    slot,
                                    aura_data: None,
                                }],
                            },
                        ));
                    }
                }
            }
            for spell_u32 in fallback_spells {
                if spell_u32 != 0
                    && let Ok(spell_i32) = i32::try_from(spell_u32)
                    && let Some((slot, pos)) = strip_totem_aura_from_map_unit_like_cpp(
                        map,
                        player_guid,
                        spell_i32,
                        slot_totem_guid,
                    )
                {
                    aura_clears.push((
                        player_guid,
                        pos,
                        AuraUpdate {
                            unit_guid: player_guid,
                            update_all: false,
                            auras: vec![AuraInfoLikeCpp {
                                slot,
                                aura_data: None,
                            }],
                        },
                    ));
                }
            }

            let destroyed = matches!(map.remove_from_map_like_cpp(slot_totem_guid, true), Ok(_));
            if !destroyed {
                return None;
            }

            if let Some(player) = map.get_typed_player_mut(player_guid) {
                let _ = player
                    .unit_mut()
                    .subsystems_mut()
                    .control
                    .clear_summon_slot(slot_id);
            }
        }

        // Publish aura clears and out-of-range visibility cleanup strictly outside `MapManager`
        // through the sanctioned `PacketPublicationAccessLikeCpp` boundary.
        let pub_access = self.core.packet_publication_access_like_cpp();
        for (target_guid, target_pos, pkt) in aura_clears {
            let bytes = pkt.to_bytes();
            if target_guid == player_guid {
                self.core.send_packet(&pkt);
            }
            pub_access.broadcast_from_position_to_visible_set_and_connection_like_cpp(
                target_guid,
                target_pos,
                bytes,
                false,
            );
        }

        let map_id_u16 = map_id as u16;
        let oor_pkt = UpdateObject {
            map_id: map_id_u16,
            num_updates: 0,
            destroy_guids: Vec::new(),
            out_of_range_guids: vec![slot_totem_guid],
            blocks: Vec::new(),
        };
        if self
            .core
            .client_visible_guids_like_cpp
            .remove(&slot_totem_guid)
        {
            self.core.send_packet(&oor_pkt);
        }
        pub_access.broadcast_from_position_to_visible_set_and_connection_like_cpp(
            slot_totem_guid,
            totem_pos,
            oor_pkt.to_bytes(),
            false,
        );

        Some(created_by_spell_id)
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
