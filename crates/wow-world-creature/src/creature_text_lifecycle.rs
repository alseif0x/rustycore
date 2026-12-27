// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Creature lifecycle talk trigger, dispatch, and packet delivery helpers,
//! split from `creature_text_runtime.rs` (`L7` / `#48`).

use std::collections::HashMap;

use wow_core::ObjectGuid;
use wow_data::SmartTalkTriggerKindLikeCpp;
use wow_entities::Creature;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::{PlayerCreatureTextRecipientLikeCpp, PlayerRegistry};

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::creature_text_runtime::{
    CreatureTextDeliveryLikeCpp, CreatureTextSpeakerLikeCpp, creature_ai_talk_like_cpp,
};

fn trigger_index_like_cpp(trigger: SmartTalkTriggerKindLikeCpp) -> usize {
    match trigger {
        SmartTalkTriggerKindLikeCpp::Spawn => 0,
        SmartTalkTriggerKindLikeCpp::Aggro => 1,
        SmartTalkTriggerKindLikeCpp::Evade => 2,
        SmartTalkTriggerKindLikeCpp::Death => 3,
    }
}

/// Fire any `smart_scripts` `SMART_ACTION_TALK` bindings for a creature
/// lifecycle event (`Spawn`, `Aggro`, `Evade`, `Death`), enforcing the
/// canonical one-shot latch so repeated evade/reset ticks never speak twice.
pub fn trigger_creature_smart_talk_like_cpp(
    creature: &mut Creature,
    speaker: &CreatureTextSpeakerLikeCpp,
    trigger: SmartTalkTriggerKindLikeCpp,
    invoker_guid: Option<ObjectGuid>,
    catalogs: &CreatureTextCatalogsLikeCpp,
    all_recipients: &[PlayerCreatureTextRecipientLikeCpp],
) -> Vec<CreatureTextDeliveryLikeCpp> {
    let spawn_id = (creature.spawn_id() != 0).then_some(creature.spawn_id());
    let bindings =
        catalogs
            .smart_talks
            .bindings_for_creature_like_cpp(speaker.entry, spawn_id, trigger);
    if bindings.is_empty() {
        return Vec::new();
    }
    if !creature
        .runtime_like_cpp_mut()
        .try_claim_talk_lifecycle_trigger_like_cpp(trigger_index_like_cpp(trigger))
    {
        return Vec::new();
    }

    let mut deliveries = Vec::new();
    for binding in bindings {
        if binding.event_chance < 100 {
            let roll = creature.runtime_like_cpp_mut().next_unit_roll_like_cpp() * 100.0;
            if roll >= f64::from(binding.event_chance) {
                continue;
            }
        }
        let whisper_target = if binding.use_talk_target {
            invoker_guid
        } else {
            invoker_guid
        };
        let outcome = creature_ai_talk_like_cpp(
            creature,
            speaker,
            binding.text_group,
            whisper_target,
            catalogs,
            all_recipients,
        );
        deliveries.extend(outcome.deliveries);
    }
    deliveries
}

/// One creature lifecycle transition eligible for `SMART_ACTION_TALK`.
#[derive(Debug, Clone, Copy)]
pub struct CreatureLifecycleTalkEventLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub creature_guid: ObjectGuid,
    pub trigger: SmartTalkTriggerKindLikeCpp,
    pub invoker_guid: Option<ObjectGuid>,
}

/// Resolve and deliver creature lifecycle talks outside map locks:
/// 1. Snapshot connected recipients from `PlayerRegistry`.
/// 2. Under a brief `MapManager` lock, resolve each creature, claim its
///    lifecycle latch, select text/emote/sound, and serialize packets.
/// 3. Release `MapManager` and deliver packets through `PlayerRegistry`.
pub fn dispatch_canonical_creature_lifecycle_talks_like_cpp(
    events: &[CreatureLifecycleTalkEventLikeCpp],
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
    creature_names: Option<&HashMap<u32, String>>,
) -> usize {
    if events.is_empty() || catalogs.texts.is_empty() || catalogs.smart_talks.is_empty() {
        return 0;
    }

    let recipients = registry.creature_text_recipients(group_for_player);
    if recipients.is_empty() {
        return 0;
    }

    let deliveries = {
        let Ok(mut guard) = manager.lock() else {
            return 0;
        };
        let mut out = Vec::new();
        for event in events {
            let Some(map) = guard.find_map_mut(u32::from(event.map_id), event.instance_id) else {
                continue;
            };
            let _ = map
                .map_mut()
                .with_creature_mut_like_cpp(event.creature_guid, |creature| {
                    let entry = creature.entry();
                    let name = creature_names
                        .and_then(|names| names.get(&entry))
                        .cloned()
                        .unwrap_or_else(|| format!("Creature {entry}"));
                    let speaker = CreatureTextSpeakerLikeCpp {
                        guid: event.creature_guid,
                        entry,
                        name,
                        gender: creature.unit().data().sex,
                        map_id: event.map_id,
                        instance_id: event.instance_id,
                        zone_id: 0,
                        area_id: 0,
                        position: creature.position(),
                    };
                    out.extend(trigger_creature_smart_talk_like_cpp(
                        creature,
                        &speaker,
                        event.trigger,
                        event.invoker_guid,
                        catalogs,
                        &recipients,
                    ));
                });
        }
        out
    };

    deliver_creature_text_packets_like_cpp(&deliveries, registry)
}

/// Deliver pre-serialized `CreatureTextMgr` packets to registered players.
pub fn deliver_creature_text_packets_like_cpp(
    deliveries: &[CreatureTextDeliveryLikeCpp],
    registry: &PlayerRegistry,
) -> usize {
    let mut delivered = 0usize;
    for delivery in deliveries {
        let res = if delivery.realm {
            registry
                .try_send_current_realm_packet(delivery.registration, delivery.packet_bytes.clone())
        } else {
            registry.try_send_current_packet(delivery.registration, delivery.packet_bytes.clone())
        };
        if res.is_ok() {
            delivered += 1;
        }
    }
    delivered
}

/// Extract spawn, aggro, evade, and death talk events from one admitted
/// creature phase tick outcome and deliver them outside all map locks (#27).
pub fn deliver_admitted_creature_lifecycle_talks_like_cpp(
    phases: &crate::AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
    lfg_group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
    creature_names: Option<&HashMap<u32, String>>,
) -> usize {
    let (mut delivered, mut smart_summary) = if !catalogs.smart_scripts.is_empty() {
        let smart_summary =
            crate::smart_script_runtime::run_admitted_creature_smart_scripts_like_cpp(
                phases,
                catalogs,
                manager,
                registry,
                &group_for_player,
                creature_names,
            );
        (smart_summary.packets_delivered, Some(smart_summary))
    } else if catalogs.texts.is_empty() || catalogs.smart_talks.is_empty() {
        (0, None)
    } else {
        let mut events = Vec::new();
        for &(map_id, instance_id, creature_guid) in &phases.lifecycle.spawned_guids_like_cpp {
            events.push(CreatureLifecycleTalkEventLikeCpp {
                map_id,
                instance_id,
                creature_guid,
                trigger: SmartTalkTriggerKindLikeCpp::Spawn,
                invoker_guid: None,
            });
        }
        for cmd in &phases.aggro_committed_starts {
            events.push(CreatureLifecycleTalkEventLikeCpp {
                map_id: cmd.map_id,
                instance_id: cmd.instance_id,
                creature_guid: cmd.attacker_guid,
                trigger: SmartTalkTriggerKindLikeCpp::Aggro,
                invoker_guid: Some(cmd.victim_guid),
            });
        }
        for cmd in &phases.aggro_committed_stops {
            events.push(CreatureLifecycleTalkEventLikeCpp {
                map_id: cmd.map_id,
                instance_id: cmd.instance_id,
                creature_guid: cmd.attacker_guid,
                trigger: SmartTalkTriggerKindLikeCpp::Evade,
                invoker_guid: Some(cmd.victim_guid),
            });
        }
        for cmd in &phases.player_melee.commands {
            if let Some(kill) = &cmd.killed_creature {
                events.push(CreatureLifecycleTalkEventLikeCpp {
                    map_id: cmd.map_id,
                    instance_id: cmd.instance_id,
                    creature_guid: kill.creature_guid,
                    trigger: SmartTalkTriggerKindLikeCpp::Death,
                    invoker_guid: Some(cmd.attacker_guid),
                });
            }
        }
        for &(map_id, instance_id, creature_guid) in &phases.lifecycle.died_guids_like_cpp {
            events.push(CreatureLifecycleTalkEventLikeCpp {
                map_id,
                instance_id,
                creature_guid,
                trigger: SmartTalkTriggerKindLikeCpp::Death,
                invoker_guid: None,
            });
        }
        let count = dispatch_canonical_creature_lifecycle_talks_like_cpp(
            &events,
            catalogs,
            manager,
            registry,
            &group_for_player,
            creature_names,
        );
        (count, None)
    };
    let mut dirty_maps = Vec::new();
    let mut all_despawned = phases.lifecycle.despawned_temp_summons_like_cpp.clone();
    let corpse_decayed_temp_summon_count = all_despawned.len();
    if phases.admitted_diff_ms > 0 {
        delivered += crate::totem_ai_tick::tick_live_totems_on_maps_like_cpp(
            catalogs,
            manager,
            registry,
            &group_for_player,
            phases.admitted_diff_ms,
            &mut dirty_maps,
        );
        delivered += crate::trap_world_tick::tick_live_traps_on_maps_like_cpp(
            catalogs,
            manager,
            registry,
            &group_for_player,
            phases.admitted_diff_ms,
            &mut dirty_maps,
        );
        delivered += crate::fishing_bobber_world_tick::tick_live_fishing_bobbers_on_maps_like_cpp(
            manager,
            registry,
            &group_for_player,
            phases.admitted_diff_ms,
            &mut dirty_maps,
        );
        delivered += crate::gameobject_world_tick::tick_live_gameobjects_on_maps_like_cpp(
            catalogs,
            manager,
            registry,
            &group_for_player,
            phases.admitted_diff_ms,
            &mut dirty_maps,
        );
        if let Some(live_terrain) = wow_world_core::terrain::live_terrain_heights_like_cpp() {
            let _ = crate::dynamic_go_collision_sync::sync_canonical_gameobjects_to_dynamic_tree_like_cpp(
                manager,
                &live_terrain,
                phases.admitted_diff_ms,
            );
        }
        delivered += crate::guardian_ai_tick::tick_live_guardians_on_maps_like_cpp(
            catalogs,
            manager,
            registry,
            &group_for_player,
            phases.admitted_diff_ms,
            &mut dirty_maps,
        );
        delivered +=
            crate::vehicle_condition_tick::tick_vehicle_template_conditions_on_maps_like_cpp(
                catalogs,
                manager,
                registry,
                phases.admitted_diff_ms,
            );
        all_despawned.extend(
            crate::smart_script_summon::tick_temporary_summons_with_entry_on_maps_like_cpp(
                manager,
                phases.admitted_diff_ms,
                &mut dirty_maps,
            ),
        );
        delivered += crate::pet_ai_world_tick::tick_live_pets_on_maps_like_cpp(
            catalogs,
            manager,
            registry,
            &group_for_player,
            phases.admitted_diff_ms,
            &mut dirty_maps,
        );
        delivered +=
            crate::escort_follower_tick::tick_escort_and_follower_creatures_on_maps_like_cpp(
                manager,
                registry,
                phases.admitted_diff_ms,
                &mut dirty_maps,
            );
        delivered +=
            crate::creature_area_aura_tick::tick_creature_owned_unit_area_auras_on_maps_like_cpp(
                catalogs,
                manager,
                registry,
                &group_for_player,
                phases.admitted_diff_ms,
            );
        delivered +=
            crate::creature_periodic_aura_tick::tick_creature_periodic_auras_on_maps_like_cpp(
                catalogs,
                manager,
                registry,
                &group_for_player,
                phases.admitted_diff_ms,
            );
        delivered += crate::creature_flee_and_evade::tick_creature_flee_and_evade_on_maps_like_cpp(
            manager,
            registry,
            phases.admitted_diff_ms,
        )
        .packets_delivered;
        let mut at_dirty = std::collections::HashSet::new();
        delivered += crate::area_trigger_world_tick::tick_area_triggers_on_maps_like_cpp(
            manager,
            registry,
            phases.admitted_diff_ms,
            &mut at_dirty,
        )
        .packets_delivered;
        let _ = crate::world_scripts::tick_world_scripts_on_maps_like_cpp(
            manager,
            phases.admitted_diff_ms,
        );
        for key in at_dirty {
            if !dirty_maps.contains(&key) {
                dirty_maps.push(key);
            }
        }
    }
    delivered += crate::creature_threat_sync::tick_creature_threat_network_sync_on_maps_like_cpp(
        manager,
        registry,
        phases.admitted_diff_ms,
    );
    delivered += crate::weather_broadcast::drain_and_broadcast_zone_weather_updates_like_cpp(
        manager,
        registry,
        catalogs.spell_store.as_deref(),
    );
    delivered += crate::transport_runtime::tick_live_transports_on_maps_like_cpp(manager, registry);
    delivered += crate::static_transport_tick::tick_static_transports_on_maps_like_cpp(
        manager,
        registry,
        phases.admitted_diff_ms,
        None,
    );
    delivered += crate::creature_formation_tick::tick_creature_formations_on_maps_like_cpp(
        phases,
        manager,
        registry,
        phases.admitted_diff_ms,
    );
    if !all_despawned.is_empty() {
        let summary_ref = smart_summary.get_or_insert_with(Default::default);
        let despawn_delivered =
            crate::smart_script_summon::dispatch_temp_summon_despawned_smart_scripts_like_cpp(
                catalogs,
                manager,
                &all_despawned,
                corpse_decayed_temp_summon_count,
                registry,
                &group_for_player,
                creature_names,
                summary_ref,
                &mut dirty_maps,
            );
        delivered += despawn_delivered;
        summary_ref.despawned_temp_summons.extend(all_despawned);
    }
    let cached: std::cell::OnceCell<Vec<PlayerCreatureTextRecipientLikeCpp>> =
        std::cell::OnceCell::new();
    let mut extra_delivered = 0usize;
    if let Some(hook) = catalogs.post_lifecycle_hook.as_ref() {
        let snapshot_recipients = || {
            cached
                .get_or_init(|| registry.creature_text_recipients(&group_for_player))
                .clone()
        };
        let extra = hook(
            catalogs,
            manager,
            &snapshot_recipients,
            &lfg_group_for_player,
            creature_names,
            phases.admitted_diff_ms,
            smart_summary.as_ref(),
            &mut dirty_maps,
        );
        if !extra.is_empty() {
            extra_delivered = deliver_creature_text_packets_like_cpp(&extra, registry);
        }
    }
    if !dirty_maps.is_empty() {
        let recipients =
            cached.get_or_init(|| registry.creature_text_recipients(&group_for_player));
        for &(map_id, instance_id) in &dirty_maps {
            for r in recipients {
                if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id {
                    let _ = registry.request_current_visibility_refresh(
                        r.registration,
                        map_id,
                        instance_id,
                    );
                }
            }
        }
    }
    delivered + extra_delivered
}
