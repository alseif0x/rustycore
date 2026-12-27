// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Selected canonical authority for aura-removal transitions.

#[path = "aura_removal/area_aura_strip.rs"]
mod area_aura_strip;
#[path = "aura_removal/aura_refresh.rs"]
mod aura_refresh;
mod mount_control;
mod pet_control;
mod read_views;
mod stats;
mod threat;
pub use aura_refresh::{
    SelectedAuraEffectRefresh, SelectedAuraKind, SelectedAuraRefresh,
    selected_aura_refreshes_timers,
};
pub use mount_control::AuraMountControlAccessLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use mount_control::AuraMountControlFixtureRefsLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use pet_control::AuraDismountPetFixtureRefsLikeCpp;
pub use read_views::{AuraConditionAccessBuilderLikeCpp, AuraNpcAccessBuilderLikeCpp};
pub use stats::AuraStatsAccessBuilderLikeCpp;

/// Delivery decision returned by [`PlayerAuraRemovalAccessLikeCpp::allocate_scene_for_aura_like_cpp`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AllocatedSceneDeliveryLikeCpp {
    SendNow {
        scene_instance_id: u32,
        location: [f32; 4],
        transport_guid: wow_core::ObjectGuid,
    },
    QueuedDelayed(u32),
}

/// C++ `SceneMgr::TriggerDelayedScenes` (`SceneMgr.cpp:241-247`, `Player.cpp:23660`):
/// drain queued `_delayedScenes` from the canonical `Player` under one brief `MapManager`
/// lock, drop the lock, and send each `SMSG_PLAY_SCENE` on the instance connection.
pub fn trigger_delayed_scenes_for_core_like_cpp(core: &SessionCore) -> usize {
    let delayed = core
        .with_owned_player_mut_like_cpp(|player| {
            player
                .gameplay_state_mut()
                .scenes
                .take_delayed_scenes_like_cpp()
        })
        .unwrap_or_default();
    if delayed.is_empty() {
        return 0;
    }
    let count = delayed.len();
    let publication = core.packet_publication_access_like_cpp();
    for scene in delayed {
        publication.send_packet(&wow_packet::packets::world_services::PlayScene {
            scene_id: scene.scene_id as i32,
            playback_flags: scene.playback_flags,
            scene_instance_id: scene.scene_instance_id,
            scene_script_package_id: scene.scene_script_package_id as i32,
            transport_guid: scene.transport_guid,
            location: scene.location,
            encrypted: scene.encrypted,
        });
    }
    count
}

use crate::session::SessionCore;
#[cfg(any(test, feature = "test-fixtures"))]
use std::collections::HashMap;
use wow_constants::UnitFlags;
use wow_entities::{AuraApplicationLikeCpp, AuraCastProvenanceLikeCpp, AuraSubsystem};

#[cfg(any(test, feature = "test-fixtures"))]
pub struct AuraRemovalFixtureRefsLikeCpp<'a> {
    complete: &'a mut bool,
    tombstoned: &'a mut bool,
    visible: &'a mut HashMap<u8, AuraApplicationLikeCpp>,
    threat: &'a mut HashMap<u8, wow_entities::AuraThreatSnapshotLikeCpp>,
    mount_display: &'a mut i32,
    mounted: &'a mut bool,
    unit_flags: &'a mut UnitFlags,
    object_scale: &'a f32,
}

#[cfg(any(test, feature = "test-fixtures"))]
impl<'a> AuraRemovalFixtureRefsLikeCpp<'a> {
    pub fn new(
        complete: &'a mut bool,
        tombstoned: &'a mut bool,
        visible: &'a mut HashMap<u8, AuraApplicationLikeCpp>,
        threat: &'a mut HashMap<u8, wow_entities::AuraThreatSnapshotLikeCpp>,
        mount_display: &'a mut i32,
        mounted: &'a mut bool,
        unit_flags: &'a mut UnitFlags,
        object_scale: &'a f32,
    ) -> Self {
        Self {
            complete,
            tombstoned,
            visible,
            threat,
            mount_display,
            mounted,
            unit_flags,
            object_scale,
        }
    }
}

/// Borrows the canonical owner and the existing selected fixture fields.
/// Each operation drops its canonical guard before returning to application.
pub struct PlayerAuraRemovalAccessLikeCpp<'a> {
    core: &'a SessionCore,
    #[cfg(any(test, feature = "test-fixtures"))]
    fixtures: AuraRemovalFixtureRefsLikeCpp<'a>,
}

impl SessionCore {
    pub fn spell_has_attribute_with_stores_like_cpp(
        &self,
        spell_store: Option<&wow_data::SpellStore>,
        difficulty_store: Option<&wow_data::DifficultyStore>,
        spell_id: i32,
        attribute_word: usize,
        attribute: u32,
    ) -> bool {
        let Some(spell_store) = spell_store else {
            return false;
        };
        spell_store.has_attribute_for_difficulty_like_cpp(
            spell_id,
            self.current_map_difficulty_id_like_cpp(),
            difficulty_store,
            attribute_word,
            attribute,
        )
    }
    pub fn player_aura_removal_access_like_cpp<'a>(
        &'a self,
        #[cfg(any(test, feature = "test-fixtures"))] fixtures: AuraRemovalFixtureRefsLikeCpp<'a>,
    ) -> PlayerAuraRemovalAccessLikeCpp<'a> {
        PlayerAuraRemovalAccessLikeCpp {
            core: self,
            #[cfg(any(test, feature = "test-fixtures"))]
            fixtures,
        }
    }
}

impl PlayerAuraRemovalAccessLikeCpp<'_> {
    pub fn session_core_like_cpp(&self) -> &SessionCore {
        self.core
    }

    pub fn set_no_reagent_cost_mask_like_cpp(&self, mask: [u32; 4]) -> Option<()> {
        self.core.with_owned_player_mut_like_cpp(|player| {
            player.set_no_reagent_cost_mask_like_cpp(mask);
        })
    }

    pub fn mutate_owned_player_unit_like_cpp<R>(
        &self,
        f: impl FnOnce(&mut wow_entities::Unit) -> R,
    ) -> Option<R> {
        self.core
            .with_owned_player_mut_like_cpp(|player| f(player.unit_mut()))
    }

    pub fn set_visible_aura_update_pending(&self, slot: u8, pending: bool) -> Option<()> {
        self.core.with_owned_player_mut_like_cpp(|player| {
            let visible_auras_to_update = &mut player
                .unit_mut()
                .subsystems_mut()
                .auras
                .visible_auras_to_update;
            if pending {
                visible_auras_to_update.insert(slot);
            } else {
                visible_auras_to_update.remove(&slot);
            };
        })
    }

    pub fn set_ghost_aura(&self, ghost: bool) -> bool {
        self.core
            .with_owned_player_mut_like_cpp(|player| {
                if ghost {
                    player.set_player_flag(crate::session::PLAYER_FLAGS_GHOST_LIKE_CPP);
                } else {
                    player.remove_player_flag(crate::session::PLAYER_FLAGS_GHOST_LIKE_CPP);
                }
                let visibility = if ghost { 0x2 } else { 0x1 };
                player
                    .unit_mut()
                    .set_server_side_ghost_visibility_like_cpp(visibility);
                player
                    .unit_mut()
                    .set_server_side_ghost_visibility_detect_like_cpp(visibility);
            })
            .is_some()
    }

    pub fn player_shape_display_state(&self) -> Option<(u8, u8, u32, u32, u32)> {
        self.core.with_owned_player_like_cpp(|player| {
            let unit = player.unit();
            (
                player.race_like_cpp(),
                player.data().native_sex,
                u32::from(unit.shapeshift_form_id_like_cpp()),
                unit.subsystems().auras.transform_spell_like_cpp().max(0) as u32,
                u32::try_from(unit.data().native_display_id).unwrap_or_default(),
            )
        })
    }

    pub fn set_player_display_model(&self, display_id: u32) -> Option<bool> {
        self.core.with_owned_player_mut_like_cpp(|player| {
            if u32::try_from(player.unit().data().display_id).unwrap_or_default() == display_id {
                return false;
            }
            player.unit_mut().set_display_id(display_id, false);
            true
        })
    }

    pub fn has_canonical_died_state_like_cpp(&self) -> Option<bool> {
        self.core.mutate_canonical_player_like_cpp(|player| {
            player
                .unit()
                .has_unit_state(wow_constants::UnitState::DIED.bits())
        })
    }

    pub fn clear_canonical_died_state_like_cpp(&self) -> Option<()> {
        self.core.mutate_canonical_player_like_cpp(|player| {
            player
                .unit_mut()
                .clear_unit_state(wow_constants::UnitState::DIED.bits());
        })
    }

    pub fn mutate_player_spell_history_like_cpp<R>(
        &self,
        f: impl FnOnce(&mut wow_entities::SpellHistory) -> R,
    ) -> Option<R> {
        self.core.with_owned_player_mut_like_cpp(|player| {
            f(&mut player.unit_mut().subsystems_mut().spells.history)
        })
    }

    pub fn mutate_creature_spell_history_like_cpp<R>(
        &self,
        creature_guid: wow_core::ObjectGuid,
        f: impl FnOnce(&mut wow_entities::SpellHistory) -> R,
    ) -> Option<R> {
        let manager = self.core.canonical_map_manager.as_ref()?;
        let (map_id, instance_id) = self.core.current_runtime_map_key_like_cpp();
        let mut guard = manager.lock().ok()?;
        let managed = guard.find_map_mut(u32::from(map_id), instance_id)?;
        managed
            .map_mut()
            .with_creature_mut_like_cpp(creature_guid, |creature| {
                f(&mut creature.unit_mut().subsystems_mut().spells.history)
            })
    }

    pub fn inventory_valuation_access_like_cpp(
        &self,
    ) -> crate::session::InventoryValuationAccessLikeCpp<'_> {
        self.core.inventory_valuation_access_like_cpp()
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn registry_hydration_access_like_cpp(
        &self,
    ) -> crate::session::PlayerRegistryHydrationAccessLikeCpp<'_> {
        self.core.player_registry_hydration_access_like_cpp()
    }

    pub fn aura_difficulty_like_cpp(&self) -> u8 {
        self.core.current_map_difficulty_id_like_cpp()
    }

    pub fn aura_cast_level_like_cpp(
        &self,
        #[cfg(any(test, feature = "test-fixtures"))] fixture_level: &u8,
    ) -> u8 {
        self.core.player_level_with_fixture_like_cpp(
            #[cfg(any(test, feature = "test-fixtures"))]
            fixture_level,
        )
    }

    pub fn aura_cast_map_id_like_cpp(&self) -> u16 {
        self.core.player_map_id_like_cpp()
    }

    pub fn inventory_access_like_cpp(&self) -> crate::session::OwnedInventoryAccessLikeCpp<'_> {
        self.core.owned_inventory_access_like_cpp()
    }

    pub fn item_modifiers_access_like_cpp(
        &self,
    ) -> crate::session::OwnedItemModifiersAccessLikeCpp<'_> {
        self.core.owned_item_modifiers_access_like_cpp()
    }

    pub fn spell_has_attribute_like_cpp(
        &self,
        spell_store: Option<&wow_data::SpellStore>,
        difficulty_store: Option<&wow_data::DifficultyStore>,
        spell_id: i32,
        attribute_word: usize,
        attribute: u32,
    ) -> bool {
        self.core.spell_has_attribute_with_stores_like_cpp(
            spell_store,
            difficulty_store,
            spell_id,
            attribute_word,
            attribute,
        )
    }
    pub fn player_guid_like_cpp(&self) -> Option<wow_core::ObjectGuid> {
        self.core.player_guid()
    }

    pub fn is_logged_in_like_cpp(&self) -> bool {
        self.core.state == crate::session::SessionState::LoggedIn
    }

    pub fn packet_publication_like_cpp(
        &self,
    ) -> crate::session::PacketPublicationAccessLikeCpp<'_> {
        self.core.packet_publication_access_like_cpp()
    }

    pub fn spell_acquisition_access_like_cpp(
        &self,
    ) -> crate::session::OwnedSpellAcquisitionAccessLikeCpp<'_> {
        self.core.owned_spell_acquisition_access_like_cpp()
    }

    pub fn aura_effects_by_spell_aura_type_like_cpp(
        &self,
        spell_store: Option<&wow_data::SpellStore>,
        aura_type: i32,
    ) -> Option<Vec<(i32, i32)>> {
        let visible_auras = self.visible_auras_snapshot_like_cpp()?;
        let spell_store = spell_store?;
        Some(
            crate::session::player_aura_effects_by_spell_aura_type_like_cpp(
                &visible_auras,
                spell_store,
                aura_type,
            ),
        )
    }

    pub fn autoattack_damage_multiplier_like_cpp(
        &self,
        spell_store: Option<&wow_data::SpellStore>,
    ) -> f32 {
        let (Some(auras), Some(spell_store)) =
            (self.visible_auras_snapshot_like_cpp(), spell_store)
        else {
            return 1.0;
        };
        SessionCore::represented_autoattack_damage_multiplier_from_snapshot_like_cpp(
            &auras,
            spell_store,
        )
    }

    pub fn apply_attack_speed_multipliers_like_cpp(&self, multipliers: [f32; 3], autoattack: f32) {
        let _ = self.core.mutate_canonical_player_like_cpp(|player| {
            player
                .unit_mut()
                .apply_attack_time_multipliers_like_cpp(multipliers);
            player
                .unit_mut()
                .set_mod_autoattack_damage_pct_like_cpp(autoattack);
        });
    }

    pub fn player_class_like_cpp(
        &self,
        #[cfg(any(test, feature = "test-fixtures"))] fixture: &u8,
    ) -> u8 {
        self.core.player_class_with_fixture_like_cpp(
            #[cfg(any(test, feature = "test-fixtures"))]
            fixture,
        )
    }

    pub fn calculate_display_power_type_like_cpp(
        &self,
        class_power: wow_constants::PowerType,
        aura_power: Option<u8>,
    ) -> Option<wow_constants::PowerType> {
        self.core.canonical_player_snapshot_like_cpp(|player| {
            player
                .unit()
                .calculate_display_power_type_like_cpp(class_power, aura_power)
        })
    }

    pub fn sync_calculated_display_power_like_cpp(
        &self,
        power: Option<wow_constants::PowerType>,
    ) -> bool {
        self.core.sync_calculated_display_power_like_cpp(power)
    }

    pub fn set_shapeshift_form_like_cpp(
        &self,
        form_id: u32,
        consumer_test: bool,
        #[cfg(any(test, feature = "test-fixtures"))] fixture_form: &mut u32,
    ) -> bool {
        self.core.set_shapeshift_form_with_fixture_like_cpp(
            form_id,
            consumer_test,
            #[cfg(any(test, feature = "test-fixtures"))]
            fixture_form,
        )
    }
    pub fn aura_subsystem_snapshot_like_cpp(&self) -> Option<AuraSubsystem> {
        self.core
            .player_aura_subsystem_snapshot_with_fixture_refs_like_cpp(
                #[cfg(any(test, feature = "test-fixtures"))]
                self.fixtures.complete,
                #[cfg(any(test, feature = "test-fixtures"))]
                self.fixtures.tombstoned,
                #[cfg(any(test, feature = "test-fixtures"))]
                self.fixtures.visible,
                #[cfg(any(test, feature = "test-fixtures"))]
                self.fixtures.threat,
            )
    }

    pub fn visible_auras_snapshot_like_cpp(
        &self,
    ) -> Option<std::collections::HashMap<u8, AuraApplicationLikeCpp>> {
        self.aura_subsystem_snapshot_like_cpp()
            .map(|auras| auras.runtime_applications_like_cpp().clone())
    }

    pub fn player_aura_authority_ready_like_cpp(&self) -> Option<bool> {
        self.aura_subsystem_snapshot_like_cpp().map(|auras| {
            auras.persisted_player_aura_authority_complete_like_cpp()
                && !auras.spell_hit_aura_authority_tombstoned_like_cpp()
        })
    }

    pub fn player_has_visible_aura_spell_like_cpp(&self, spell_id: i32) -> Option<bool> {
        self.aura_subsystem_snapshot_like_cpp().map(|auras| {
            auras
                .runtime_applications_like_cpp()
                .values()
                .any(|aura| aura.spell_id == spell_id)
        })
    }

    pub fn resolved_player_mounted_like_cpp(&self) -> Option<bool> {
        self.player_unit_presentation_snapshot_like_cpp()
            .map(|(flags, _, _)| flags.contains(UnitFlags::MOUNT))
    }

    pub fn player_unit_presentation_snapshot_like_cpp(&self) -> Option<(UnitFlags, i32, f32)> {
        let canonical = self.core.with_owned_player_like_cpp(|player| {
            (
                player.unit().unit_flags_like_cpp(),
                player.unit().data().mount_display_id,
                player.unit().world().object().scale(),
            )
        });
        #[cfg(any(test, feature = "test-fixtures"))]
        let canonical = if canonical.is_none() && self.core.player_handle_like_cpp.is_none() {
            Some((
                *self.fixtures.unit_flags,
                *self.fixtures.mount_display,
                *self.fixtures.object_scale,
            ))
        } else {
            canonical
        };
        canonical
    }

    pub fn set_player_mount_presentation_like_cpp(
        &mut self,
        display_id: i32,
        mounted: bool,
    ) -> bool {
        let canonical = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.set_mount_presentation_like_cpp(
                    u32::try_from(display_id).unwrap_or(0),
                    mounted,
                );
            })
            .is_some();
        #[cfg(any(test, feature = "test-fixtures"))]
        let mut canonical = canonical;
        #[cfg(any(test, feature = "test-fixtures"))]
        if !canonical
            && self.core.player_handle_like_cpp.is_none()
            && let Some(guid) = self.core.player_guid()
        {
            canonical = self
                .core
                .mutate_canonical_player_by_guid_like_cpp(guid, |player| {
                    player.set_mount_presentation_like_cpp(
                        u32::try_from(display_id).unwrap_or(0),
                        mounted,
                    );
                })
                .is_some();
        }
        #[cfg(any(test, feature = "test-fixtures"))]
        if canonical || self.core.player_handle_like_cpp.is_none() {
            *self.fixtures.mount_display = display_id;
            *self.fixtures.mounted = mounted;
            if mounted {
                self.fixtures.unit_flags.insert(UnitFlags::MOUNT);
            } else {
                self.fixtures.unit_flags.remove(UnitFlags::MOUNT);
            }
            return true;
        }
        canonical
    }

    /// Retained fixture mutation seam: reconstruct, invoke once, then mirror
    /// the same existing fields. It does not expose a borrowed subsystem.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn mutate_player_aura_subsystem_like_cpp<R>(
        &mut self,
        mutate: impl FnOnce(&mut AuraSubsystem) -> R,
    ) -> Option<R> {
        let mut mutate = Some(mutate);
        if self.core.player_handle_like_cpp.is_none() {
            let mut auras = self.aura_subsystem_snapshot_like_cpp()?;
            let result =
                mutate
                    .take()
                    .expect("test Player aura mutation executes once")(&mut auras);
            *self.fixtures.complete = auras.persisted_player_aura_authority_complete_like_cpp();
            *self.fixtures.tombstoned = auras.spell_hit_aura_authority_tombstoned_like_cpp();
            *self.fixtures.visible = auras.runtime_applications_like_cpp().clone();
            self.fixtures.threat.clear();
            for slot in 0..=u8::MAX {
                if let Some(snapshot) = auras.threat_snapshot_like_cpp(slot) {
                    self.fixtures.threat.insert(slot, snapshot.clone());
                }
            }
            return Some(result);
        }
        self.core.with_owned_player_mut_like_cpp(|player| {
            mutate.take().expect("Player aura mutation executes once")(
                &mut player.unit_mut().subsystems_mut().auras,
            )
        })
    }

    pub fn remove_player_visible_aura_like_cpp(
        &mut self,
        slot: u8,
    ) -> Option<AuraApplicationLikeCpp> {
        let canonical = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.remove_player_visible_aura_like_cpp(slot)
            })
            .flatten();
        #[cfg(any(test, feature = "test-fixtures"))]
        if canonical.is_none() && self.core.player_handle_like_cpp.is_none() {
            return self
                .mutate_player_aura_subsystem_like_cpp(|auras| {
                    auras.remove_runtime_application_like_cpp(slot)
                })
                .flatten();
        }
        canonical
    }

    pub fn insert_player_visible_aura_canonical_like_cpp(
        &self,
        aura: AuraApplicationLikeCpp,
        provenance: AuraCastProvenanceLikeCpp,
    ) -> bool {
        let slot = aura.slot;
        self.core
            .with_owned_player_mut_like_cpp(|player| {
                player.insert_player_visible_aura_like_cpp(aura);
                player
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .set_aura_cast_provenance_like_cpp(slot, provenance);
            })
            .is_some()
    }

    pub fn player_handle_absent_like_cpp(&self) -> bool {
        self.core.player_handle_like_cpp.is_none()
    }

    pub fn apply_transform_canonical_like_cpp(
        &self,
        spell_id: i32,
        new_is_positive: bool,
        current_is_positive: Option<bool>,
    ) -> bool {
        self.core
            .with_owned_player_mut_like_cpp(|player| {
                player
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .apply_transform_aura_like_cpp(spell_id, new_is_positive, current_is_positive);
            })
            .is_some()
    }

    pub fn remove_transform_canonical_like_cpp(&self, spell_id: i32) -> bool {
        self.core
            .with_owned_player_mut_like_cpp(|player| {
                player
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .remove_transform_aura_like_cpp(spell_id);
            })
            .is_some()
    }

    /// Allocate a standalone scene instance on the owned canonical `Player` for
    /// `AuraEffect::HandlePlayScene` (`SpellAuraEffects.cpp:6110-6123`, `SceneMgr.cpp:66-76`).
    /// When `is_logged_in_like_cpp()` is true, returns `SendNow` after dropping `MapManager`;
    /// otherwise pushes a `DelayedPlaySceneLikeCpp` payload onto `PlayerSceneStateLikeCpp`
    /// (`_delayedScenes`) and returns `QueuedDelayed`. Vehicles and `IgnoreTransport` (`0x20`)
    /// are skipped for `transport_guid`.
    pub fn allocate_scene_for_aura_like_cpp(
        &self,
        scene_id: u32,
        playback_flags: u32,
        scene_package_id: u32,
        encrypted: bool,
        script_id: u32,
    ) -> Option<AllocatedSceneDeliveryLikeCpp> {
        let send_now = self.is_logged_in_like_cpp();
        self.core.with_owned_player_mut_like_cpp(|player| {
            let pos = player.unit().world().position();
            let on_vehicle_unit = player.unit().subsystems().vehicle.vehicle_guid.is_some();
            let gs = player.gameplay_state_mut();
            let on_vehicle = on_vehicle_unit
                || gs.vehicle_seat_flags.is_some()
                || gs.vehicle_seat_id.is_some()
                || gs
                    .transport
                    .as_ref()
                    .is_some_and(|t| t.vehicle_id.is_some());
            let ignore_transport =
                (playback_flags & wow_entities::SCENE_FLAG_IGNORE_TRANSPORT_LIKE_CPP) != 0;
            let transport_guid = if on_vehicle || ignore_transport {
                wow_core::ObjectGuid::EMPTY
            } else {
                gs.transport
                    .as_ref()
                    .map_or(wow_core::ObjectGuid::EMPTY, |t| t.guid)
            };
            let location = [pos.x, pos.y, pos.z, pos.orientation];
            let scene_instance_id = gs.scenes.allocate_template_like_cpp(
                scene_id,
                playback_flags,
                scene_package_id,
                encrypted,
                script_id,
            );
            if send_now {
                AllocatedSceneDeliveryLikeCpp::SendNow {
                    scene_instance_id,
                    location,
                    transport_guid,
                }
            } else {
                gs.scenes
                    .push_delayed_like_cpp(wow_entities::DelayedPlaySceneLikeCpp {
                        scene_id,
                        playback_flags,
                        scene_instance_id,
                        scene_script_package_id: scene_package_id,
                        transport_guid,
                        location,
                        encrypted,
                    });
                AllocatedSceneDeliveryLikeCpp::QueuedDelayed(scene_instance_id)
            }
        })
    }

    /// Invoke C++ `ScriptMgr::OnSceneStart` / `SmartScene` strictly outside `MapManager`
    /// (`SceneMgr.cpp:78`).
    pub fn dispatch_scene_start_like_cpp(
        &self,
        catalogs: crate::session::SceneScriptCatalogViewLikeCpp<'_>,
        scene_instance_id: u32,
        scene_id: u32,
        scene_package_id: u32,
        playback_flags: u32,
        encrypted: bool,
        script_id: u32,
    ) {
        let Some(player_guid) = self.core.player_guid() else {
            return;
        };
        let _ = crate::session::dispatch_scene_script_event_like_cpp(
            self.core,
            catalogs,
            crate::session::global_scene_script_registry_like_cpp(),
            &crate::session::SceneScriptEventLikeCpp {
                kind: crate::session::SceneScriptEventKindLikeCpp::Start,
                player_guid,
                scene_instance_id,
                scene_id,
                scene_package_id,
                playback_flags,
                encrypted,
                script_id,
                trigger_name: None,
            },
        );
    }

    /// Cancel all active standalone scene instances matching `scene_id` on the owned
    /// canonical `Player` (`SceneMgr::CancelSceneBySceneId`, `SceneMgr.cpp:178-188`),
    /// returning their removed `scene_instance_id`s after dropping the `MapManager` guard.
    pub fn cancel_scenes_by_id_for_aura_like_cpp(&self, scene_id: u32) -> Vec<u32> {
        self.core
            .with_owned_player_mut_like_cpp(|player| {
                player
                    .gameplay_state_mut()
                    .scenes
                    .cancel_by_scene_id_like_cpp(scene_id)
            })
            .unwrap_or_default()
    }

    /// Apply or remove `(spell_category_id, aura_amount)` entries in the owned canonical `Player`'s
    /// `category_cooldown_mods` (`Player::{Add,Remove}SpellCategoryCooldownMod`,
    /// `Player.cpp:28597-28645`). Stores negated `mod_cooldown = -amount`, never erases on add,
    /// and shift-removes on remove when `mod_cooldown + amount == 0` (`UpdateField.h:186-200`).
    /// Returns `(player_guid, map_id, full_snapshot)` only when mutated, after dropping `MapManager`.
    pub fn apply_category_cooldown_mods_like_cpp(
        &self,
        deltas: &[(i32, i32)],
        apply: bool,
    ) -> Option<(wow_core::ObjectGuid, u16, Vec<(i32, i32)>)> {
        if deltas.is_empty() {
            return None;
        }
        let snapshot = self.core.with_owned_player_mut_like_cpp(|player| {
            let mods = &mut player.gameplay_state_mut().category_cooldown_mods;
            let mut changed = false;
            for &(spell_category_id, amount) in deltas {
                let idx = mods.iter().position(|(id, _)| *id == spell_category_id);
                if apply {
                    match idx {
                        Some(i) => mods[i].1 = mods[i].1.wrapping_sub(amount),
                        None => mods.push((spell_category_id, amount.wrapping_neg())),
                    }
                    changed = true;
                } else if let Some(i) = idx {
                    let next = mods[i].1.wrapping_add(amount);
                    if next == 0 {
                        mods.remove(i);
                    } else {
                        mods[i].1 = next;
                    }
                    changed = true;
                }
            }
            changed.then(|| mods.clone())
        })??;
        let guid = self.core.player_guid()?;
        Some((guid, self.core.current_map_id, snapshot))
    }

    /// Apply or remove `(faction_id, rank_raw)` forced reputation overrides on the owned canonical
    /// `Player` (`AuraEffect::HandleForceReaction`, `SpellAuraEffects.cpp:4998-5018`) and return
    /// the refreshed `SMSG_SET_FORCED_REACTIONS` packet snapshot after dropping `MapManager`.
    pub fn apply_force_reactions_like_cpp(
        &self,
        changes: &[(u32, i32)],
        apply: bool,
    ) -> Option<wow_packet::packets::reputation::SetForcedReactions> {
        if changes.is_empty() {
            return None;
        }
        self.core.with_owned_player_mut_like_cpp(|player| {
            let mut mgr = wow_progression::ReputationMgrMutLikeCpp::borrowing_mut_like_cpp(
                player.reputation_mut_like_cpp(),
            );
            let mut mutated = false;
            for &(faction_id, rank_raw) in changes {
                if faction_id == 0 {
                    continue;
                }
                let Some(rank) = u8::try_from(rank_raw)
                    .ok()
                    .and_then(wow_constants::reputation::ReputationRankLikeCpp::from_u8_like_cpp)
                else {
                    continue;
                };
                mgr.apply_force_reaction_like_cpp(faction_id, rank, apply);
                mutated = true;
            }
            mutated.then(|| crate::session::set_forced_reactions_packet_like_cpp(&mgr))
        })?
    }

    /// Snapshot current canonical player GUID, health/max_health, and primary powers for
    /// initial `468`/`328`/`396` `AURA_EFFECT_HANDLE_REAL` evaluation.
    pub fn current_player_vitals_snapshot_like_cpp(
        &self,
    ) -> Option<(
        wow_core::ObjectGuid,
        u64,
        u64,
        [(wow_constants::PowerType, i32, i32); 5],
    )> {
        let guid = self.core.player_guid()?;
        self.core.with_owned_player_mut_like_cpp(|player| {
            let unit = player.unit();
            let powers = [
                wow_constants::PowerType::Mana,
                wow_constants::PowerType::Rage,
                wow_constants::PowerType::Focus,
                wow_constants::PowerType::Energy,
                wow_constants::PowerType::RunicPower,
            ]
            .map(|p| (p, unit.get_power(p), unit.get_max_power(p)));
            (guid, unit.data().health, unit.data().max_health, powers)
        })
    }

    /// Update canonical health/power trigger watch booleans and enqueue any initial
    /// `468`/`328`/`396` apply triggers (`PendingAuraTriggerSpellLikeCpp`).
    pub fn sync_vital_trigger_watches_and_queue_initial_like_cpp(
        &self,
        watch_health: bool,
        watch_power: bool,
        initial_triggers: Vec<wow_entities::PendingAuraTriggerSpellLikeCpp>,
    ) {
        let _ = self.core.with_owned_player_mut_like_cpp(|player| {
            let auras = &mut player.unit_mut().subsystems_mut().auras;
            auras.set_vital_trigger_watches_like_cpp(watch_health, watch_power);
            for item in initial_triggers {
                auras.push_pending_aura_trigger_spell_like_cpp(item);
            }
        });
    }

    /// Snapshot the current zone's restored `(weather_id, intensity)` after removing
    /// `SPELL_AURA_FORCE_WEATHER` (`331`, `Map::SendZoneWeather`, `Map.cpp:3851-3861`).
    /// Falls back to `(WEATHER_STATE_FINE, 0.0)` when the zone has no active weather override
    /// so the client is never left stuck in forced weather.
    pub fn zone_weather_restore_snapshot_like_cpp(&self) -> Option<(u32, f32)> {
        let key = self.core.current_canonical_player_map_key_like_cpp()?;
        let player_guid = self.core.player_guid()?;
        let manager = self.core.canonical_map_manager.as_ref()?.lock().ok()?;
        let map = manager.find_map(key.map_id, key.instance_id)?.map();
        let zone_id = map
            .get_typed_player(player_guid)
            .map(|p| {
                let local_zone = p.gameplay_state().world_local.zone_id_like_cpp();
                if local_zone != 0 {
                    local_zone
                } else {
                    p.unit().world().zone_id()
                }
            })
            .unwrap_or(0);
        if zone_id != 0
            && let Some((weather_id, intensity)) = map.effective_zone_weather_like_cpp(zone_id)
        {
            return Some((weather_id, intensity));
        }
        Some((wow_packet::packets::misc::WEATHER_STATE_FINE, 0.0))
    }
}

impl SessionCore {
    pub fn sync_calculated_display_power_like_cpp(
        &self,
        power: Option<wow_constants::PowerType>,
    ) -> bool {
        let Some(power) = power else {
            return false;
        };
        let Some(player_guid) = self.player_guid() else {
            return false;
        };
        let current = u8::try_from(power as i8).unwrap_or(0);
        let changed = self
            .mutate_canonical_player_like_cpp(|player| {
                if player.unit().data().display_power == current {
                    return false;
                }
                player.unit_mut().set_display_power(power);
                true
            })
            .unwrap_or(false);
        if !changed {
            return false;
        }
        let mut mask = wow_entities::UpdateMask::new(wow_entities::UNIT_DATA_DISPLAY_POWER_BIT + 1);
        mask.set(wow_entities::UNIT_DATA_DISPLAY_POWER_BIT);
        let update = wow_entities::PlayerValuesUpdate {
            changed_object_type_mask: 0,
            object_data: None,
            unit_data: Some(wow_entities::UnitDataUpdate {
                mask,
                aura_state: 0,
                aura_state_per_caster: Vec::new(),
                values: wow_entities::UnitDataValues {
                    display_power: current,
                    ..Default::default()
                },
            }),
            player_data: None,
            active_player_data: None,
            derived_stats: None,
        };
        if let Some(packet) = crate::entity_update_bridge::player_values_update_to_update_object(
            player_guid,
            self.player_map_id_like_cpp(),
            &update,
        ) {
            self.send_packet(&packet);
        }
        true
    }
    pub fn set_shapeshift_form_with_fixture_like_cpp(
        &self,
        form_id: u32,
        consumer_test: bool,
        #[cfg(any(test, feature = "test-fixtures"))] fixture_form: &mut u32,
    ) -> bool {
        let canonical = self
            .with_owned_player_mut_like_cpp(|player| {
                player
                    .unit_mut()
                    .set_shapeshift_form_id_like_cpp(u8::try_from(form_id).unwrap_or(0));
                player.set_shapeshift_form_id_like_cpp(form_id);
            })
            .is_some();
        #[cfg(any(test, feature = "test-fixtures"))]
        if consumer_test && (canonical || self.player_handle_like_cpp.is_none()) {
            *fixture_form = form_id;
            return true;
        }
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let _ = consumer_test;
        canonical
    }
}

impl crate::session::HubMut<'_> {
    pub fn player_aura_removal_access_like_cpp(&mut self) -> PlayerAuraRemovalAccessLikeCpp<'_> {
        self.core.player_aura_removal_access_like_cpp(
            #[cfg(any(test, feature = "test-fixtures"))]
            AuraRemovalFixtureRefsLikeCpp::new(
                &mut self.fixtures.auras.player_aura_authority_complete_like_cpp,
                &mut self
                    .fixtures
                    .auras
                    .player_spell_hit_aura_authority_tombstoned_like_cpp,
                &mut self.fixtures.auras.visible_auras,
                &mut self.fixtures.auras.canonical_threat_aura_snapshots_like_cpp,
                &mut self.fixtures.vehicles.player_mount_display_id_like_cpp,
                &mut self.fixtures.vehicles.player_mounted_like_cpp,
                &mut self.fixtures.presentation.player_unit_flags_like_cpp,
                &self.fixtures.presentation.player_object_scale_like_cpp,
            ),
        )
    }
}
