// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::PlayerAuraRemovalAccessLikeCpp;
use wow_core::ObjectGuid;

impl PlayerAuraRemovalAccessLikeCpp<'_> {
    pub fn threat_aura_snapshot_from_stores_like_cpp(
        spell_store: Option<&wow_data::SpellStore>,
        difficulty_store: Option<&wow_data::DifficultyStore>,
        spell_id: i32,
        difficulty: u8,
        effect_mask: u32,
        selected_sickness: bool,
        exact_selected_effects: bool,
        represented_effect_amounts: &[wow_entities::RepresentedAuraEffectAmountLikeCpp],
    ) -> wow_entities::AuraThreatSnapshotLikeCpp {
        let interrupt_flags = spell_store
            .and_then(|store| {
                store.aura_interrupt_flags_for_difficulty_like_cpp(
                    spell_id,
                    difficulty,
                    difficulty_store,
                )
            })
            .unwrap_or([0; 2]);
        let effects = spell_store
            .and_then(|store| {
                if exact_selected_effects {
                    wow_data::spell::resolve_spell_effect_rows(
                        store,
                        spell_id,
                        difficulty,
                        difficulty_store,
                    )
                    .ok()
                } else {
                    store
                        .effects_for_difficulty_like_cpp(spell_id, difficulty, difficulty_store)
                        .map(|effects| effects.iter().collect())
                }
            })
            .map(|effects| {
                effects
                    .into_iter()
                    .filter_map(|effect| {
                        let bit = 1u32.checked_shl(effect.effect_index)?;
                        let aura_type = effect.effect_aura;
                        let selected_sickness_effect = selected_sickness
                            && matches!(
                                aura_type,
                                wow_data::spell::aura_types::SPELL_AURA_MOD_PERCENT_STAT
                                    | wow_data::spell::aura_types::SPELL_AURA_MOD_DAMAGE_PERCENT_DONE
                                    | wow_data::spell::aura_types::SPELL_AURA_NO_PVP_CREDIT
                            );
                        (effect_mask & bit != 0
                            && (!exact_selected_effects
                                || effect.effect
                                    != wow_data::spell::spell_effect_types::SPELL_EFFECT_NONE)
                            && (selected_sickness_effect
                                || matches!(
                                    aura_type,
                                    wow_data::spell::aura_types::SPELL_AURA_MOD_THREAT
                                        | wow_data::spell::aura_types::SPELL_AURA_SCHOOL_IMMUNITY
                                        | wow_data::spell::aura_types::SPELL_AURA_DAMAGE_IMMUNITY
                                        | wow_data::spell::aura_types::SPELL_AURA_MOD_CONFUSE
                                        | wow_data::spell::aura_types::SPELL_AURA_MOD_STUN
                                        | wow_data::spell::aura_types::SPELL_AURA_GHOST
                                        | wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_SPEED
                                        | wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_SWIM_SPEED
                                        | wow_data::spell::aura_types::SPELL_AURA_TRANSFORM
                                        | wow_data::spell::aura_types::SPELL_AURA_MOD_SHAPESHIFT
                                        | wow_data::spell::aura_types::SPELL_AURA_PREVENTS_FLEEING
                                        | wow_data::spell::aura_types::SPELL_AURA_MOD_TOTAL_THREAT
                                        | wow_data::spell::aura_types::SPELL_AURA_MOD_FIXATE
                                        | wow_data::spell::aura_types::SPELL_AURA_SPIRIT_OF_REDEMPTION
                                        | wow_data::spell::aura_types::SPELL_AURA_PREVENT_RESURRECTION
                                        | wow_data::spell::aura_types::SPELL_AURA_SCHOOL_ABSORB
                                        | wow_data::spell::aura_types::SPELL_AURA_WATER_BREATHING
                                        | wow_data::spell::aura_types::SPELL_AURA_MANA_SHIELD
                                        | wow_data::spell::aura_types::SPELL_AURA_MOD_WATER_BREATHING
                                        | wow_data::spell::aura_types::SPELL_AURA_FORCE_BREATH_BAR
                                        | wow_data::spell::aura_types::SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN
                                )))
                        .then(|| {
                            let amount = represented_effect_amounts
                                .iter()
                                .find(|represented| {
                                    represented.effect_index == effect.effect_index as u8
                                })
                                .map_or_else(
                                    || effect.calc_value_no_caster_like_cpp(),
                                    |represented| represented.amount,
                                );
                            (bit, aura_type, amount, effect.effect_misc_value_1)
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        wow_entities::AuraThreatSnapshotLikeCpp::new(interrupt_flags, effects)
    }

    pub fn apply_player_threat_aura_for_consumer_like_cpp(
        &mut self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        slot: u8,
        effect_mask: u32,
        selected_sickness: bool,
        exact_selected_effects: bool,
        represented_effect_amounts: &[wow_entities::RepresentedAuraEffectAmountLikeCpp],
        spell_store: Option<&wow_data::SpellStore>,
        difficulty_store: Option<&wow_data::DifficultyStore>,
        consumer_test: bool,
    ) {
        let snapshot = self
            .aura_subsystem_snapshot_like_cpp()
            .and_then(|auras| auras.threat_snapshot_like_cpp(slot).cloned())
            .unwrap_or_else(|| {
                let difficulty = self.core.current_map_difficulty_id_like_cpp();
                Self::threat_aura_snapshot_from_stores_like_cpp(
                    spell_store,
                    difficulty_store,
                    spell_id,
                    difficulty,
                    effect_mask,
                    selected_sickness,
                    exact_selected_effects,
                    represented_effect_amounts,
                )
            });
        let Ok(spell_id) = u32::try_from(spell_id) else {
            return;
        };
        let _canonical = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.apply_player_threat_aura_like_cpp(
                    spell_id,
                    caster_guid,
                    slot,
                    snapshot.clone(),
                );
            })
            .is_some();
        #[cfg(any(test, feature = "test-fixtures"))]
        if consumer_test && !_canonical && self.core.player_handle_like_cpp.is_none() {
            let _ = self.mutate_player_aura_subsystem_like_cpp(|auras| {
                auras.insert_threat_snapshot_like_cpp(slot, snapshot.clone());
                let interrupt_flags = snapshot.interrupt_flags();
                for &(effect_bit, aura_type, amount, misc_value) in snapshot.effects() {
                    let aura =
                        wow_entities::AppliedAuraRef::new(spell_id, caster_guid, slot, effect_bit);
                    auras.register_applied_aura(aura, None, interrupt_flags[0], interrupt_flags[1]);
                    auras
                        .register_applied_aura_effect_like_cpp(aura, aura_type, amount, misc_value);
                }
            });
        }
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let _ = consumer_test;
    }

    pub fn remove_player_threat_aura_for_consumer_like_cpp(
        &mut self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        slot: u8,
        effect_mask: u32,
        consumer_test: bool,
    ) {
        let Ok(spell_id) = u32::try_from(spell_id) else {
            return;
        };
        let _canonical = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.remove_player_threat_aura_like_cpp(spell_id, caster_guid, slot, effect_mask);
            })
            .is_some();
        #[cfg(any(test, feature = "test-fixtures"))]
        if consumer_test && !_canonical && self.core.player_handle_like_cpp.is_none() {
            let _ = self.mutate_player_aura_subsystem_like_cpp(|auras| {
                auras.remove_threat_snapshot_like_cpp(slot);
                for effect_index in 0..u32::BITS {
                    let effect_bit = 1u32 << effect_index;
                    if effect_mask & effect_bit != 0 {
                        auras.remove_applied(wow_entities::AppliedAuraRef::new(
                            spell_id,
                            caster_guid,
                            slot,
                            effect_bit,
                        ));
                    }
                }
            });
        }
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let _ = consumer_test;
    }

    /// Synchronize C++ `AuraEffect::HandleAuraModFixate` (`128`, `SpellAuraEffects.cpp:2881-2896`)
    /// and `HandleAuraModTotalThreat` (`103`, `SpellAuraEffects.cpp:2839-2852`,
    /// `ThreatManager.cpp:755-774`) across creatures on the player's current map under ONE
    /// single brief `MapManager` lock (never nesting locks).
    pub fn sync_player_fixate_and_total_threat_on_map_like_cpp(
        &self,
        caster_guid: ObjectGuid,
        has_fixate_effect: bool,
        apply: bool,
        has_total_threat_effect: bool,
    ) {
        if !has_fixate_effect && !has_total_threat_effect {
            return;
        }
        let Some(player_guid) = self.core.player_guid() else {
            return;
        };
        let Some(handle) = self.core.player_handle_like_cpp else {
            return;
        };
        let Some(manager) = self.core.canonical_map_manager.as_ref() else {
            return;
        };
        let Ok(mut guard) = manager.lock() else {
            return;
        };
        let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
            guard.player_residence_like_cpp(handle)
        else {
            return;
        };
        let Some(map_entry) = guard.find_map_mut(key.map_id, key.instance_id) else {
            return;
        };
        let map = map_entry.map_mut();
        let (player_alive, total_threat_mod) = match map.get_typed_player(player_guid) {
            Some(player) => (
                player.unit().is_alive(),
                player
                    .unit()
                    .subsystems()
                    .auras
                    .total_aura_modifier_like_cpp(
                        wow_data::spell::aura_types::SPELL_AURA_MOD_TOTAL_THREAT,
                    ),
            ),
            None => return,
        };
        if has_fixate_effect && caster_guid.is_creature_or_vehicle() {
            if let Some(creature) = map.get_typed_creature_mut(caster_guid) {
                let creature_alive = creature.is_alive();
                let combat = &mut creature.unit_mut().subsystems_mut().combat;
                if apply {
                    if creature_alive && player_alive {
                        let _ = combat.fixate_target(Some(player_guid));
                    }
                } else if combat.fixate_guid == Some(player_guid) {
                    let _ = combat.fixate_target(None);
                }
            }
        }
        if has_total_threat_effect && (player_alive || !apply) {
            let creature_guids: Vec<ObjectGuid> = map
                .typed_combat_unit_guids_like_cpp()
                .into_iter()
                .filter(ObjectGuid::is_creature)
                .collect();
            for cguid in creature_guids {
                if let Some(creature) = map.get_typed_creature_mut(cguid) {
                    let combat = &mut creature.unit_mut().subsystems_mut().combat;
                    if combat.threat_ref(player_guid).is_some() {
                        let _ = combat.set_threat_temp_modifier(player_guid, total_threat_mod);
                    }
                }
            }
        }
    }

    /// C++ `AuraEffect::HandleSpiritOfRedemption` (`176`, `SpellAuraEffects.cpp:1692-1716`):
    /// - Apply: forces standing (`UNIT_STAND_STATE_STAND = 0`) if alive and not standing.
    /// - Remove: transitions alive player to `DeathState::JustDied` when no other `176` aura remains.
    pub fn handle_spirit_of_redemption_aura_like_cpp(&self, apply: bool) {
        let send_stand = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                if !player.unit().is_alive() {
                    return false;
                }
                if apply {
                    if player.unit().stand_state_like_cpp()
                        != wow_constants::unit::UnitStandStateType::Stand
                    {
                        player.unit_mut().set_stand_state_like_cpp(
                            wow_constants::unit::UnitStandStateType::Stand,
                        );
                        return true;
                    }
                } else if !player.unit().subsystems().auras.has_aura_type_like_cpp(
                    wow_data::spell::aura_types::SPELL_AURA_SPIRIT_OF_REDEMPTION,
                ) {
                    player
                        .unit_mut()
                        .set_death_state(wow_constants::DeathState::JustDied);
                }
                false
            })
            .unwrap_or(false);
        if send_stand {
            self.core
                .send_packet_realm(&wow_packet::packets::misc::StandStateUpdate {
                    anim_kit_id: 0,
                    stand_state: 0,
                });
        }
    }

    /// C++ `AuraEffect::HandlePreventResurrection` (`314`, `SpellAuraEffects.cpp:5338-5351`):
    /// dynamically clears `PLAYER_LOCAL_FLAG_RELEASE_TIMER (0x08)` on apply and restores it
    /// on remove when dead on a non-instanceable map and no other `314` aura remains.
    pub fn handle_prevent_resurrection_local_flag_like_cpp(
        &self,
        apply: bool,
        map_store: Option<&wow_data::map::MapStore>,
    ) {
        const PLAYER_LOCAL_FLAG_RELEASE_TIMER: u32 = 0x0000_0008;
        let map_id = u32::from(self.core.player_map_id_like_cpp());
        let non_instanceable = map_store
            .and_then(|s| s.get(map_id))
            .is_some_and(|entry| !entry.is_instanceable_like_cpp());
        let _ = self.core.with_owned_player_mut_like_cpp(|player| {
            if apply {
                player.remove_player_local_flags_like_cpp(PLAYER_LOCAL_FLAG_RELEASE_TIMER);
            } else if !player.unit().is_alive()
                && non_instanceable
                && !player.unit().subsystems().auras.has_aura_type_like_cpp(
                    wow_data::spell::aura_types::SPELL_AURA_PREVENT_RESURRECTION,
                )
            {
                player.set_player_local_flags_like_cpp(PLAYER_LOCAL_FLAG_RELEASE_TIMER);
            }
        });
    }
}
