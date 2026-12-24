// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! World-side adapter for the application corpse registrar (#1263 F5 deferred
//! families).
//!
//! The four `MiscHandler.cpp` death/corpse opcodes left the legacy inventory
//! path for `wow_world_entities::register_corpse_handlers_like_cpp`. This
//! adapter lends that registrar the same `WorldSession` operations with the
//! same catalog destructuring the legacy closures used; the alive/ghost state,
//! the resurrection request, the teleport/transfer path and every publication
//! stay in those operations.

use wow_core::ObjectGuid;
use wow_handler::HandlerFuture;
use wow_packet::packets::instance::InstanceEncounterInCombatResurrection;
use wow_packet::{ServerPacket, WorldPacket};
use wow_world_entities::CorpseHandlerHostLikeCpp;
use wow_world_instances::{
    CombatResurrectionUseOutcomeLikeCpp, instance_script_try_use_combat_resurrection_like_cpp,
};

use crate::session::{SessionHandlerCatalogsLikeCpp, WorldSession};

/// C++ `WorldSession::HandleResurrectResponse` (`MiscHandler.cpp:461-473`):
/// when `resurrecter` is a player currently on the same map instance and an encounter is
/// `InProgress`, reject if no combat-resurrection charges remain (leaving `_resurrectionData`
/// intact), otherwise decrement one charge and broadcast
/// `SMSG_INSTANCE_ENCOUNTER_IN_COMBAT_RESURRECTION` (`0x27BB`) to the whole instance.
/// Non-nesting lock order: `MapManager` is dropped before `INSTANCE_SCRIPT_REGISTRY`.
fn try_consume_combat_resurrection_for_resurrecter_like_cpp(
    session: &WorldSession,
    resurrecter: ObjectGuid,
) -> bool {
    if !resurrecter.is_player() {
        return true;
    }
    let Some(key) = session.core.current_canonical_player_map_key_like_cpp() else {
        return true;
    };
    let (Ok(map_id), instance_id) = (u16::try_from(key.map_id), key.instance_id) else {
        return true;
    };
    if instance_id == 0 {
        return true;
    }
    let same_instance_resurrecter = session
        .core
        .canonical_map_manager
        .as_ref()
        .and_then(|mgr| mgr.lock().ok())
        .is_some_and(|guard| {
            guard
                .find_map(key.map_id, instance_id)
                .and_then(|entry| entry.map().get_typed_player(resurrecter))
                .is_some()
        });
    if !same_instance_resurrecter {
        return true;
    }
    match instance_script_try_use_combat_resurrection_like_cpp(map_id, instance_id) {
        CombatResurrectionUseOutcomeLikeCpp::NotApplicable => true,
        CombatResurrectionUseOutcomeLikeCpp::NoCharges => false,
        CombatResurrectionUseOutcomeLikeCpp::Consumed => {
            let bytes = InstanceEncounterInCombatResurrection.to_bytes();
            session
                .core
                .packet_publication_access_like_cpp()
                .broadcast_packet_to_map_instance_like_cpp(map_id, instance_id, &bytes);
            true
        }
    }
}

impl CorpseHandlerHostLikeCpp<SessionHandlerCatalogsLikeCpp> for WorldSession {
    fn handle_resurrect_response_with_catalogs_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a SessionHandlerCatalogsLikeCpp,
        pkt: WorldPacket,
    ) -> HandlerFuture<'a, ()> {
        Box::pin(async move {
            wow_world_entities::handle_resurrect_response_with_combat_res_gate_like_cpp(
                self,
                resurrection_operation_catalogs(catalogs),
                pkt,
                try_consume_combat_resurrection_for_resurrecter_like_cpp,
            )
            .await
        })
    }

    fn handle_repop_request_with_catalogs_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a SessionHandlerCatalogsLikeCpp,
        pkt: WorldPacket,
    ) -> HandlerFuture<'a, ()> {
        Box::pin(async move {
            wow_world_entities::handle_repop_request(
                self,
                corpse_lifecycle_catalogs_like_cpp(catalogs),
                pkt,
            )
            .await
        })
    }

    fn handle_reclaim_corpse_with_catalogs_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a SessionHandlerCatalogsLikeCpp,
        pkt: WorldPacket,
    ) -> HandlerFuture<'a, ()> {
        Box::pin(async move {
            wow_world_entities::handle_reclaim_corpse(
                self,
                corpse_lifecycle_catalogs_like_cpp(catalogs),
                pkt,
            )
            .await
        })
    }

    fn handle_request_cemetery_list_with_catalogs_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a SessionHandlerCatalogsLikeCpp,
        pkt: WorldPacket,
    ) -> HandlerFuture<'a, ()> {
        Box::pin(async move {
            wow_world_entities::handle_request_cemetery_list_with_catalog_like_cpp(
                self,
                catalogs.graveyards.as_ref(),
                pkt,
            )
            .await
        })
    }
}

/// The catalogs the death/corpse lifecycle borrows from the handler view.
pub(crate) fn corpse_lifecycle_catalogs_like_cpp(
    catalogs: &SessionHandlerCatalogsLikeCpp,
) -> wow_world_entities::CorpseLifecycleCatalogsLikeCpp<'_> {
    wow_world_entities::CorpseLifecycleCatalogsLikeCpp {
        item_guid_generator: catalogs.id_generators.item.as_ref(),
        creature_spawns: catalogs.creature_spawns.as_ref(),
        graveyards: catalogs.graveyards.as_ref(),
    }
}

fn resurrection_operation_catalogs(
    catalogs: &SessionHandlerCatalogsLikeCpp,
) -> wow_world_entities::ResurrectionOperationCatalogs<'_> {
    wow_world_entities::ResurrectionOperationCatalogs {
        item_guid_generator: catalogs.id_generators.item.as_ref(),
        creature_spawns: catalogs.creature_spawns.as_ref(),
        graveyards: Some(catalogs.graveyards.as_ref()),
    }
}

impl wow_world_entities::CorpseHostLikeCpp for WorldSession {
    fn send_player_power_update_like_cpp(
        &self,
        guid: wow_core::ObjectGuid,
        power: wow_constants::PowerType,
        value: i32,
    ) {
        wow_world_entities::send_player_power_update_like_cpp(self, guid, power, value);
    }
    fn remove_pet_for_repop_like_cpp(
        &mut self,
        catalogs: wow_world_entities::CorpseLifecycleCatalogsLikeCpp<'_>,
    ) -> impl std::future::Future<Output = Result<(), &'static str>> + Send {
        async move {
            let result = wow_world_application::remove_pet_not_in_slot_like_cpp(
                self,
                catalogs.resurrection(),
            )
            .await;
            if let Err(reason) = result
                && self
                    .lifecycle
                    .durable_loot_money_persistence_tracker_like_cpp()
                    .is_indeterminate_like_cpp()
            {
                self.core.kick(reason);
            }
            result
        }
    }

    fn teleport_to_with_options_like_cpp(
        &mut self,
        catalogs: wow_world_entities::ResurrectionOperationCatalogs<'_>,
        new_map: u32,
        new_pos: wow_core::Position,
        options: wow_world_core::session::movement_protocol::TeleportToOptionsLikeCpp,
    ) -> impl std::future::Future<Output = ()> + Send {
        wow_world_entities::teleport_to_with_options_and_resurrection(
            self, new_map, new_pos, options, catalogs,
        )
    }

    fn pending_teleport_like_cpp(&self) -> Option<(u32, wow_core::Position)> {
        self.lifecycle
            .pending_teleport_like_cpp(crate::session::hub_ref(self))
    }

    fn map_corpse_persistence_port_like_cpp(
        &self,
    ) -> Option<std::sync::Arc<dyn wow_persistence::MapCorpsePersistencePortLikeCpp>> {
        self.lifecycle
            .map_corpse_persistence_port_like_cpp()
            .map(std::sync::Arc::clone)
    }

    fn remove_auras_due_to_spell_like_cpp(&mut self, spell_id: i32) -> Result<usize, &'static str> {
        let slots = self
            .core
            .with_owned_player_like_cpp(|player| {
                let auras = &player.unit().subsystems().auras;
                match auras.ordered_slots_for_spell_removal(spell_id) {
                    Ok(slots) => Ok(slots),
                    // Keep strict ordering check for selected-lifetime spells (Ghost/Wisp/Sickness),
                    // while allowing general Unit::RemoveAurasDueToSpell (e.g. liquid auras).
                    Err(err) if matches!(spell_id, 8_326 | 20_584 | 15_007) => Err(err),
                    Err(_) => {
                        let mut matching: Vec<u8> = auras
                            .runtime_applications_like_cpp()
                            .values()
                            .filter(|aura| aura.spell_id == spell_id)
                            .map(|aura| aura.slot)
                            .collect();
                        matching.sort_unstable();
                        Ok(matching)
                    }
                }
            })
            .ok_or("Canonical Player aura owner is unavailable")??;
        let removed = slots.len();
        for slot in slots {
            let _ = self
                .player_aura_application_cx_like_cpp()
                .remove_aura_like_cpp(slot)?;
        }
        Ok(removed)
    }

    fn finish_player_non_alive_state_like_cpp(&mut self) -> Result<(), &'static str> {
        wow_world_application::finish_player_non_alive_state_like_cpp(self)
    }

    fn force_player_visibility_with_catalogs_like_cpp<'a>(
        &'a mut self,
        creature_spawns: &'a wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    ) -> impl std::future::Future<Output = bool> + Send + 'a {
        wow_world_application::force_player_visibility_with_catalogs_like_cpp(self, creature_spawns)
    }

    fn apply_spirit_healer_durability_loss(&mut self) {
        let before = wow_world_application::snapshot_equipped_items_like_cpp(self);
        wow_world_inventory::apply_spirit_healer_durability_loss(self);
        wow_world_application::sync_live_equipped_item_auras_and_sets_like_cpp(self, &before);
    }

    fn player_has_spell_like_cpp(&self, spell_id: i32) -> bool {
        self.core
            .with_owned_player_like_cpp(|player| {
                player
                    .spell_runtime_like_cpp()
                    .known_spells_like_cpp()
                    .contains(&spell_id)
            })
            .unwrap_or(false)
    }

    fn cast_all_obtain_spells_like_cpp<'a>(
        &'a mut self,
        catalogs: wow_world_entities::ResurrectionOperationCatalogs<'a>,
    ) -> impl std::future::Future<Output = Result<(), &'static str>> + Send + 'a {
        async move {
            Box::pin(wow_world_spell::cast_all_obtain_spells_like_cpp(
                self,
                catalogs.item_guid_generator,
                catalogs.creature_spawns,
            ))
            .await
        }
    }

    fn cast_triggered_self_spell_like_cpp(
        &mut self,
        catalogs: wow_world_entities::ResurrectionOperationCatalogs<'_>,
        spell_id: i32,
        sickness_remaining_ms: Option<u32>,
        original_caster_guid: Option<wow_core::ObjectGuid>,
    ) -> impl std::future::Future<Output = bool> + Send {
        async move {
            let Some(player_guid) = self.player_guid() else {
                return false;
            };
            // C++ `CastSpell(this, spellId, true)` is TRIGGERED_FULL_MASK; the
            // non-client triggered cast carries CAST_FLAG_PENDING.
            wow_world_spell::execute_server_triggered_spell_like_cpp(
                self,
                catalogs.item_guid_generator,
                catalogs.creature_spawns,
                spell_id,
                player_guid,
                wow_entities::SpellCastMetadata {
                    cast_flags: 0x0000_0001,
                    trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
                    resurrection_sickness_remaining_ms: sickness_remaining_ms,
                    original_caster_guid,
                    ..wow_entities::SpellCastMetadata::default()
                },
            )
            .await
            .inspect_err(|reason| {
                tracing::warn!(
                    account = self.core.account_id,
                    spell_id,
                    reason = *reason,
                    "Triggered self spell execution failed"
                )
            })
            .is_ok()
        }
    }

    fn player_logout_with_save_like_cpp(&self) -> bool {
        // Rust's logout finalization always runs the Player save, so a
        // logging-out Player is C++ `m_playerLogout && m_playerSave`.
        self.lifecycle.player_logout_like_cpp()
    }

    fn is_logging_out_for_repop(&self) -> bool {
        self.lifecycle.is_logging_out_like_cpp()
    }

    fn save_player_after_corpse_bones_like_cpp(
        &mut self,
        item_guid_generator: &wow_core::ObjectGuidGenerator,
    ) -> impl std::future::Future<Output = wow_world_entities::ResurrectionSaveOutcome> + Send {
        async move {
            match wow_world_lifecycle::save_current_player_to_db_with_generator_like_cpp(
                self,
                item_guid_generator,
            )
            .await
            {
                wow_world_lifecycle::PlayerSaveOutcomeLikeCpp::Applied => {
                    wow_world_entities::ResurrectionSaveOutcome::Applied
                }
                wow_world_lifecycle::PlayerSaveOutcomeLikeCpp::Deferred => {
                    wow_world_entities::ResurrectionSaveOutcome::Deferred
                }
                wow_world_lifecycle::PlayerSaveOutcomeLikeCpp::Unavailable
                | wow_world_lifecycle::PlayerSaveOutcomeLikeCpp::Failed
                | wow_world_lifecycle::PlayerSaveOutcomeLikeCpp::Quarantined => {
                    wow_world_entities::ResurrectionSaveOutcome::Unresolved
                }
            }
        }
    }

    fn graveyard_conditions_meet_like_cpp(
        &mut self,
        conditions_ref: &wow_data::ConditionsReference,
    ) -> bool {
        WorldSession::graveyard_conditions_meet_like_cpp(self, conditions_ref)
    }

    #[cfg(test)]
    fn represented_resurrection_requested_by_like_cpp(
        &self,
        resurrecter: wow_core::ObjectGuid,
    ) -> bool {
        crate::handlers::test_support::session_helpers::rep_res_requested_by(self, resurrecter)
    }

    fn teleport_to(
        &mut self,
        new_map: u32,
        new_pos: wow_core::Position,
    ) -> impl std::future::Future<Output = ()> + Send {
        WorldSession::teleport_to(self, new_map, new_pos)
    }
}
