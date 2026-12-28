// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Immediate teardown of remote/creature/pet targets when a player cancels or
//! loses an owned `UnitAura` carrying area-aura effects (`Aura::Remove`,
//! `SpellAuras.cpp:619-735`, Wave P2.191).

use wow_core::{ObjectGuid, Position};
use wow_entities::AppliedAuraRef;
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};

use super::PlayerAuraRemovalAccessLikeCpp;

impl PlayerAuraRemovalAccessLikeCpp<'_> {
    /// If the owned canonical player owns a live [`wow_entities::OwnedUnitAreaAuraLikeCpp`]
    /// for `(spell_id, caster_guid)`, remove that ownership record and immediately strip
    /// its applied aura applications from every other player, creature, and pet target on
    /// the current map, publishing slot-clear `SMSG_AURA_UPDATE` packets outside map locks.
    pub fn strip_owned_unit_area_aura_targets_on_removal_like_cpp(
        &self,
        spell_id: i32,
        caster_guid: ObjectGuid,
    ) -> usize {
        let Some(player_guid) = self.core.player_guid() else {
            return 0;
        };
        let Some(handle) = self.core.player_handle_like_cpp else {
            return 0;
        };
        let Some(manager) = self.core.canonical_map_manager.as_ref().cloned() else {
            return 0;
        };
        let spell_u32 = u32::try_from(spell_id).unwrap_or(0);
        let stripped_packets: Vec<(ObjectGuid, Position, Vec<u8>)> = {
            let Ok(mut mgr) = manager.lock() else {
                return 0;
            };
            let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                mgr.player_residence_like_cpp(handle)
            else {
                return 0;
            };
            let Some(map) = mgr
                .find_map_mut(key.map_id, key.instance_id)
                .map(|e| e.map_mut())
            else {
                return 0;
            };
            let removed_area = map.get_typed_player_mut(player_guid).and_then(|owner| {
                owner
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .take_owned_unit_area_aura_like_cpp(spell_id, caster_guid)
            });
            let Some(removed_area) = removed_area else {
                return 0;
            };
            let mut out = Vec::new();
            for (target_guid, _) in removed_area.applied_targets {
                if target_guid == player_guid {
                    continue;
                }
                let cleared: Option<(u8, Position)> = if target_guid.is_player() {
                    map.get_typed_player_mut(target_guid).and_then(|target| {
                        let pos = target.unit().world().position();
                        let auras = &mut target.unit_mut().subsystems_mut().auras;
                        let found = auras
                            .runtime_applications_like_cpp()
                            .values()
                            .find(|a| a.spell_id == spell_id && a.caster_guid == caster_guid)
                            .map(|a| (a.slot, a.effect_mask))?;
                        for eff_idx in 0..u32::BITS {
                            let bit = 1u32 << eff_idx;
                            if found.1 & bit != 0 {
                                let applied =
                                    AppliedAuraRef::new(spell_u32, caster_guid, found.0, bit);
                                let _ = auras.unapply_aura(applied, 0);
                            }
                        }
                        let _ = auras.clear_visible(found.0);
                        let _ = auras.remove_runtime_application_like_cpp(found.0);
                        Some((found.0, pos))
                    })
                } else if target_guid.is_pet() {
                    map.get_typed_pet_mut(target_guid).and_then(|pet| {
                        let pos = pet.creature().unit().world().position();
                        let auras = &mut pet.creature_mut().unit_mut().subsystems_mut().auras;
                        let slot = auras
                            .visible_auras
                            .iter()
                            .find(|(_, r)| r.spell_id == spell_u32 && r.caster_guid == caster_guid)
                            .map(|(&s, _)| s)?;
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
                        Some((slot, pos))
                    })
                } else if target_guid.is_creature_or_vehicle() {
                    map.get_typed_creature_mut(target_guid)
                        .and_then(|creature| {
                            let pos = creature.unit().world().position();
                            let auras = &mut creature.unit_mut().subsystems_mut().auras;
                            let slot = auras
                                .visible_auras
                                .iter()
                                .find(|(_, r)| {
                                    r.spell_id == spell_u32 && r.caster_guid == caster_guid
                                })
                                .map(|(&s, _)| s)?;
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
                            Some((slot, pos))
                        })
                } else {
                    None
                };
                if let Some((slot, pos)) = cleared {
                    let pkt = AuraUpdate {
                        unit_guid: target_guid,
                        update_all: false,
                        auras: vec![AuraInfoLikeCpp {
                            slot,
                            aura_data: None,
                        }],
                    };
                    out.push((target_guid, pos, pkt.to_bytes()));
                }
            }
            out
        };

        let count = stripped_packets.len();
        if count > 0 {
            let pub_access = self.core.packet_publication_access_like_cpp();
            for (target_guid, pos, bytes) in stripped_packets {
                let _ = self.core.send_raw_packet(&bytes);
                pub_access.broadcast_from_position_to_visible_set_and_connection_like_cpp(
                    target_guid,
                    pos,
                    bytes,
                    false,
                );
            }
        }
        count
    }
}
