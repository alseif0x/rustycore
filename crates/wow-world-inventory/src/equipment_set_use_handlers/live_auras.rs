// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live equip-spell (`ITEM_SPELLTRIGGER_ON_EQUIP`), enchantment equip-spell, and
//! `ItemSet` bonus aura reconciliation inside `UseEquipmentSet` (`P2.205`).

use std::time::Instant;

use wow_constants::EnchantmentSlot;
use wow_core::ObjectGuid;
use wow_entities::{
    AppliedAuraRef, ApplyEnchantmentEffectAction, AuraApplicationLikeCpp, INVENTORY_SLOT_BAG_END,
};
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_world_core::session::AFLAG_NOCASTER_LIKE_CPP;

use super::EquipmentSetUseContextLikeCpp;
use crate::EquippedItemAuraSnapshotLikeCpp;

impl EquipmentSetUseContextLikeCpp<'_> {
    pub(super) fn snapshot_equipped_for_live_auras_like_cpp(
        &self,
    ) -> EquippedItemAuraSnapshotLikeCpp {
        let mut equipped = self
            .inventory
            .resolved_inventory_item_objects_with_access_like_cpp(&self.inventory_access)
            .map(|items| {
                items
                    .values()
                    .filter(|item| {
                        item.container_guid().is_empty() && item.slot() < INVENTORY_SLOT_BAG_END
                    })
                    .map(|item| {
                        let is_broken = item.is_broken();
                        let has_enchant = item.data().enchantments.iter().any(|e| e.id != 0);
                        (
                            item.slot(),
                            item.object().guid(),
                            is_broken,
                            (!is_broken && has_enchant).then(|| item.clone()),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        equipped.sort_by_key(|(slot, guid, _, _)| (*slot, guid.counter()));
        let active_item_set_spells = self.collect_active_item_set_spells_like_cpp(false);
        EquippedItemAuraSnapshotLikeCpp {
            equipped,
            active_item_set_spells,
        }
    }

    fn collect_active_item_set_spells_like_cpp(&self, filter_for_apply: bool) -> Vec<i32> {
        let Some(state) = self
            .inventory
            .player_item_modifier_runtime_snapshot_with_access_like_cpp(&self.modifier_access)
        else {
            return Vec::new();
        };
        let primary_spec = self
            .item_sets
            .primary_specialization_id_like_cpp(self.consumer_test);
        let spell_store = self.catalogs.spell_store().map(|store| store.as_ref());
        let form_store = self
            .catalogs
            .spell_catalogs
            .spell_shapeshift_form_store()
            .map(|store| store.as_ref());
        let mut spells = Vec::new();
        for effect in state.item_set_effects_like_cpp().values() {
            for item_set_spell in self.item_sets.item_set_spells_like_cpp(effect.item_set_id) {
                if !effect.set_bonuses.contains(&item_set_spell.id) {
                    continue;
                }
                let Ok(spell_id) = i32::try_from(item_set_spell.spell_id) else {
                    continue;
                };
                if spell_id <= 0 {
                    continue;
                }
                if filter_for_apply {
                    if item_set_spell.chr_spec_id != 0
                        && Some(u32::from(item_set_spell.chr_spec_id)) != primary_spec
                    {
                        continue;
                    }
                    if !self
                        .inventory
                        .represented_equip_spell_fits_shapeshift_with_access_like_cpp(
                            &self.modifier_access,
                            spell_store,
                            form_store,
                            item_set_spell.spell_id,
                            #[cfg(any(test, feature = "test-fixtures"))]
                            self.fixtures.shapeshift_form,
                        )
                    {
                        continue;
                    }
                }
                if !spells.contains(&spell_id) {
                    spells.push(spell_id);
                }
            }
        }
        spells
    }

    fn apply_permanent_aura_with_update_like_cpp(
        &self,
        player_guid: ObjectGuid,
        spell_id: i32,
        caster_guid: ObjectGuid,
    ) {
        let Some(applied_slot) = self
            .owner
            .mutate_canonical_player_like_cpp(|player| {
                let cast_level = player.unit().data().level.clamp(1, i32::from(u16::MAX)) as u16;
                let auras = &mut player.unit_mut().subsystems_mut().auras;
                if auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|a| a.spell_id == spell_id && a.caster_guid == caster_guid)
                {
                    return None;
                }
                let slot = (0u8..=254).find(|s| {
                    !auras.runtime_applications_like_cpp().contains_key(s)
                        && !auras.visible_auras.contains_key(s)
                })?;
                let aura_flags = AFLAG_NOCASTER_LIKE_CPP | 0x0000_0100 | 0x0000_0200;
                auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                    spell_id,
                    difficulty_id: 0,
                    caster_guid,
                    slot,
                    duration_total: 0,
                    duration_remaining: 0,
                    stack_count: 1,
                    aura_flags,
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
                auras.applied_auras.push(AppliedAuraRef {
                    spell_id: spell_id as u32,
                    caster_guid,
                    slot,
                    effect_mask: 1,
                });
                Some((slot, aura_flags, cast_level))
            })
            .flatten()
        else {
            return;
        };
        let (slot, flags, cast_level) = applied_slot;
        self.publication.send_packet(&AuraUpdate {
            unit_guid: player_guid,
            update_all: false,
            auras: vec![AuraInfoLikeCpp {
                slot,
                aura_data: Some(AuraDataInfoLikeCpp {
                    cast_id: ObjectGuid::EMPTY,
                    spell_id,
                    spell_visual_id: 0,
                    flags: flags as u16,
                    active_flags: 1,
                    caster_guid,
                    cast_level,
                    applications: 1,
                    duration_ms: None,
                    remaining_ms: None,
                    points: Vec::new(),
                }),
            }],
        });
    }

    fn remove_matching_auras_with_update_like_cpp(
        &self,
        player_guid: ObjectGuid,
        predicate: impl Fn(&AuraApplicationLikeCpp) -> bool,
    ) {
        let removed_slots = self
            .owner
            .mutate_canonical_player_like_cpp(|player| {
                let auras = &mut player.unit_mut().subsystems_mut().auras;
                let mut slots: Vec<u8> = auras
                    .runtime_applications_like_cpp()
                    .values()
                    .filter(|a| predicate(a))
                    .map(|a| a.slot)
                    .collect();
                slots.sort_unstable();
                for &slot in &slots {
                    auras.remove_runtime_application_like_cpp(slot);
                    auras.applied_auras.retain(|a| a.slot != slot);
                    auras.visible_auras.remove(&slot);
                }
                slots
            })
            .unwrap_or_default();
        if !removed_slots.is_empty() {
            self.publication.send_packet(&AuraUpdate {
                unit_guid: player_guid,
                update_all: false,
                auras: removed_slots
                    .into_iter()
                    .map(|slot| AuraInfoLikeCpp {
                        slot,
                        aura_data: None,
                    })
                    .collect(),
            });
        }
    }

    pub(super) fn sync_equipped_live_auras_after_equipment_set_like_cpp(
        &mut self,
        before: &EquippedItemAuraSnapshotLikeCpp,
    ) {
        let Some(player_guid) = self.owner.player_guid_like_cpp() else {
            return;
        };
        let after = self.snapshot_equipped_for_live_auras_like_cpp();

        // 1. Strip equip-spell and enchantment auras for items unequipped or newly broken.
        for (_slot, guid, was_broken, _) in &before.equipped {
            if *was_broken {
                continue;
            }
            let still_active = after
                .equipped
                .iter()
                .any(|(_, after_guid, is_broken, _)| after_guid == guid && !*is_broken);
            if !still_active {
                self.remove_matching_auras_with_update_like_cpp(player_guid, |a| {
                    a.caster_guid == *guid
                });
            }
        }

        // 2. Apply equip-spell (`ITEM_SPELLTRIGGER_ON_EQUIP`) and enchantment equip-spell
        //    auras for items newly equipped.
        let primary_spec = self
            .item_sets
            .primary_specialization_id_like_cpp(self.consumer_test);
        let spell_store = self.catalogs.spell_store().map(|store| store.as_ref());
        let form_store = self
            .catalogs
            .spell_catalogs
            .spell_shapeshift_form_store()
            .map(|store| store.as_ref());
        for (_slot, guid, is_broken, _) in &after.equipped {
            if *is_broken {
                continue;
            }
            let was_active = before
                .equipped
                .iter()
                .any(|(_, before_guid, was_broken, _)| before_guid == guid && !*was_broken);
            if was_active {
                continue;
            }
            let Some(item) = self
                .inventory
                .resolved_player_inventory_item_object_with_access_like_cpp(
                    &self.inventory_access,
                    *guid,
                )
            else {
                continue;
            };
            if let Some(effect_store) = self.catalogs.items.effect_store.as_ref() {
                for eff in effect_store.item_effects_for_item_id_like_cpp(item.object().entry()) {
                    if eff.trigger_type != 1 || eff.spell_id <= 0 {
                        continue;
                    }
                    if eff.chr_specialization_id != 0
                        && Some(u32::from(eff.chr_specialization_id)) != primary_spec
                    {
                        continue;
                    }
                    if !self
                        .inventory
                        .represented_equip_spell_fits_shapeshift_with_access_like_cpp(
                            &self.modifier_access,
                            spell_store,
                            form_store,
                            eff.spell_id as u32,
                            #[cfg(any(test, feature = "test-fixtures"))]
                            self.fixtures.shapeshift_form,
                        )
                    {
                        continue;
                    }
                    self.apply_permanent_aura_with_update_like_cpp(
                        player_guid,
                        eff.spell_id,
                        *guid,
                    );
                }
            }
            for (slot_idx, ench) in item.data().enchantments.iter().enumerate() {
                if ench.id == 0 {
                    continue;
                }
                let Some(ench_slot) =
                    <EnchantmentSlot as num_traits::FromPrimitive>::from_usize(slot_idx)
                else {
                    continue;
                };
                let Some(effects) = u32::try_from(ench.id)
                    .ok()
                    .and_then(|id| self.catalogs.apply_enchantment_effect_refs(id))
                else {
                    continue;
                };
                let tmpl = self.catalogs.item_storage_template(item.object().entry());
                let suffix = self
                    .catalogs
                    .apply_enchantment_random_suffix_ref(item.data().random_properties_id);
                let actions = self
                    .owner
                    .mutate_canonical_player_like_cpp(|player| {
                        player.apply_enchantment_effect_actions_for_enchantment(
                            &item,
                            tmpl.as_ref(),
                            ench_slot,
                            ench.id,
                            suffix,
                            true,
                            &effects,
                        )
                    })
                    .unwrap_or_default();
                for action in actions {
                    if let ApplyEnchantmentEffectAction::CastEquipSpell {
                        spell_id,
                        item_guid,
                    } = action
                        && let Ok(sid) = i32::try_from(spell_id)
                    {
                        self.apply_permanent_aura_with_update_like_cpp(player_guid, sid, item_guid);
                    }
                }
            }
        }

        // 3. Reconcile `ItemSet` bonus auras (`before` vs `after`).
        let after_item_set_spells = self.collect_active_item_set_spells_like_cpp(true);
        for &spell_id in &before.active_item_set_spells {
            if !after_item_set_spells.contains(&spell_id) {
                self.remove_matching_auras_with_update_like_cpp(player_guid, |a| {
                    a.spell_id == spell_id
                });
            }
        }
        for &spell_id in &after_item_set_spells {
            self.apply_permanent_aura_with_update_like_cpp(player_guid, spell_id, player_guid);
        }
    }
}
