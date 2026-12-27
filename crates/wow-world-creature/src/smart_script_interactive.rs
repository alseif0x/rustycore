// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live C++ `SmartAI`/`SmartGameObjectAI` interactive event dispatchers:
//! - `SmartAI::OnGossipHello` (`SmartAI.cpp:747-752`) &
//!   `SmartGameObjectAI::OnGossipHello` / `OnReportUse` (`SmartAI.cpp:1017-1022, 1050-1055`,
//!   `SMART_EVENT_GOSSIP_HELLO = 64`),
//! - `SmartAI::OnGossipSelect` (`SmartAI.cpp:754-759`) &
//!   `SmartGameObjectAI::OnGossipSelect` (`SmartAI.cpp:1025-1030`,
//!   `SMART_EVENT_GOSSIP_SELECT = 62`),
//! - `SmartAI::ReceiveEmote` (`SmartAI.cpp:635-638`, `ChatHandler.cpp:726-728`,
//!   `SMART_EVENT_RECEIVE_EMOTE = 22`).

use std::collections::HashMap;

use wow_ai::{SmartActionOutput, SmartEventContext, SmartScriptRuntime, SmartScriptStore};
use wow_core::ObjectGuid;
use wow_entities::PhaseShift;
use wow_packet::ServerPacket;
use wow_packet::packets::gossip::GossipComplete;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_core::session::{
    SessionCore, SharedCanonicalMapManager, SmartGossipHookOutcomeLikeCpp,
};

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::creature_text_lifecycle::deliver_creature_text_packets_like_cpp;
use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::smart_script_actions::execute_map_smart_actions_like_cpp;
use crate::smart_script_pending_casts::{
    append_executed_smart_cast_deliveries_like_cpp, execute_smart_pending_casts_like_cpp,
};
use crate::smart_script_runtime::{
    SmartScriptTickSummaryLikeCpp, apply_smart_action_to_creature, build_event_context,
};

/// Result summary of one interactive (`OnGossipHello`, `OnReportUse`,
/// `OnGossipSelect`, or `ReceiveEmote`) SmartAI dispatch.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct InteractiveSmartAiDispatchSummaryLikeCpp {
    pub events_processed: usize,
    pub actions_executed: usize,
    pub casts_executed: usize,
    pub packets_delivered: usize,
    pub state_mutations: usize,
    pub gossip_outcome: SmartGossipHookOutcomeLikeCpp,
}

#[derive(Debug, Clone, Copy)]
enum InteractiveSmartEventKindLikeCpp {
    GossipHello { report_use: bool },
    GossipSelect { menu_id: u32, order_index: u32 },
    ReceiveEmote { text_emote_id: u32 },
    PassengerBoarded { seat_id: i8, apply: bool },
}

impl InteractiveSmartEventKindLikeCpp {
    fn allows_gameobject(self) -> bool {
        !matches!(
            self,
            Self::ReceiveEmote { .. } | Self::PassengerBoarded { .. }
        )
    }

    fn var0(self) -> u32 {
        match self {
            Self::GossipHello { report_use } => u32::from(report_use),
            Self::GossipSelect { menu_id, .. } => menu_id,
            Self::ReceiveEmote { text_emote_id } => text_emote_id,
            Self::PassengerBoarded { seat_id, .. } => u32::from(seat_id as u8),
        }
    }

    fn var1(self) -> u32 {
        match self {
            Self::GossipHello { .. }
            | Self::ReceiveEmote { .. }
            | Self::PassengerBoarded { .. } => 0,
            Self::GossipSelect { order_index, .. } => order_index,
        }
    }

    fn dispatch(
        self,
        rt: &mut SmartScriptRuntime,
        player_guid: ObjectGuid,
        ctx: &SmartEventContext,
        store: &SmartScriptStore,
    ) -> Vec<SmartActionOutput> {
        match self {
            Self::GossipHello { report_use } => {
                rt.on_gossip_hello_like_cpp(player_guid, report_use, ctx, Some(store))
            }
            Self::GossipSelect {
                menu_id,
                order_index,
            } => rt.on_gossip_select_like_cpp(player_guid, menu_id, order_index, ctx, Some(store)),
            Self::ReceiveEmote { text_emote_id } => {
                rt.on_receive_emote_like_cpp(player_guid, text_emote_id, ctx, Some(store))
            }
            Self::PassengerBoarded { seat_id, apply } => {
                rt.on_passenger_boarded_like_cpp(player_guid, seat_id, apply, ctx, Some(store))
            }
        }
    }
}

fn capture_gossip_action_like_cpp(
    action: &SmartActionOutput,
    gossip_outcome: &mut SmartGossipHookOutcomeLikeCpp,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) -> bool {
    match action {
        SmartActionOutput::CloseGossip => {
            gossip_outcome.close_gossip = true;
            summary.actions_executed += 1;
            true
        }
        SmartActionOutput::SendGossipMenu {
            menu_id, option_id, ..
        } => {
            // C++ `SmartScript.cpp:1935-1938`: `SMART_ACTION_SEND_GOSSIP_MENU`
            // overrides default gossip (`SetGossipReturn(true)`).
            gossip_outcome.gossip_return = true;
            gossip_outcome.send_gossip_menu = Some((*menu_id, *option_id));
            summary.actions_executed += 1;
            true
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch_interactive_smart_ai_like_cpp(
    map_id: u16,
    instance_id: u32,
    source_guid: ObjectGuid,
    player_guid: ObjectGuid,
    kind: InteractiveSmartEventKindLikeCpp,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> InteractiveSmartAiDispatchSummaryLikeCpp {
    let mut out = InteractiveSmartAiDispatchSummaryLikeCpp::default();
    let valid_source = source_guid.is_any_type_creature()
        || (kind.allows_gameobject() && source_guid.is_game_object());
    if !valid_source || catalogs.smart_scripts.is_empty() {
        return out;
    }

    let recipients = registry.creature_text_recipients(&group_for_player);
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let mut executed_casts = Vec::new();
    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();

    {
        let Ok(mut map_guard) = manager.lock() else {
            return out;
        };
        let store = catalogs.smart_scripts.as_ref();
        if let Ok(mut state) = catalogs.smart_runtime_state.lock() {
            if let Some(managed_map) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                let diff_id = managed_map.difficulty() as u32;
                if source_guid.is_any_type_creature() {
                    let cond_filter = managed_map
                        .map()
                        .get_typed_creature(source_guid)
                        .and_then(|c| {
                            let holders = store.get_script_for_creature(c.entry(), c.spawn_id());
                            let cond_ctx =
                                wow_world_core::session::FullPlayerConditionContextLikeCpp {
                                    area_table_store: catalogs.area_table_store.as_deref(),
                                    quest_store: catalogs.quest_store.as_deref(),
                                    faction_store: catalogs.faction_store.as_deref(),
                                    player_condition_store: catalogs
                                        .player_condition_store
                                        .as_deref(),
                                    active_expansion: catalogs.server_expansion,
                                    server_expansion: catalogs.server_expansion,
                                    ..Default::default()
                                };
                            wow_world_core::session::build_smart_event_condition_filter_on_map_like_cpp(
                                catalogs.condition_store.as_deref(),
                                managed_map.map(),
                                holders,
                                source_guid,
                                &[Some(player_guid), None],
                                &cond_ctx,
                            )
                        });
                    let _ =
                        managed_map
                            .map_mut()
                            .with_creature_mut_like_cpp(source_guid, |creature| {
                                let entry = creature.entry();
                                let spawn_id = creature.spawn_id();
                                if let Some((rt, newly_created)) = state.ensure_runtime(
                                    (map_id, instance_id, source_guid),
                                    entry,
                                    spawn_id,
                                    store,
                                ) {
                                    let mut ctx = build_event_context(
                                        creature,
                                        Some(player_guid),
                                        kind.var0(),
                                        kind.var1(),
                                        diff_id,
                                    );
                                    ctx.condition_filter = cond_filter.clone();
                                    let mut actions = if newly_created {
                                        rt.on_initialize(Some(store), &ctx)
                                    } else {
                                        Vec::new()
                                    };
                                    let event_actions = kind.dispatch(rt, player_guid, &ctx, store);
                                    if !event_actions.is_empty() {
                                        out.events_processed += 1;
                                    }
                                    actions.extend(event_actions);
                                    for action in actions {
                                        if capture_gossip_action_like_cpp(
                                            &action,
                                            &mut out.gossip_outcome,
                                            &mut summary,
                                        ) {
                                            continue;
                                        }
                                        apply_smart_action_to_creature(
                                            creature,
                                            map_id,
                                            instance_id,
                                            source_guid,
                                            action,
                                            catalogs,
                                            &recipients,
                                            None,
                                            &mut deliveries,
                                            &mut summary,
                                        );
                                    }
                                }
                            });
                } else if source_guid.is_game_object()
                    && let Some((entry, spawn_id)) = managed_map
                        .map()
                        .get_typed_game_object(source_guid)
                        .map(|go| (go.world().object().entry(), go.spawn_id()))
                    && let Some((rt, newly_created)) = state.ensure_gameobject_runtime(
                        (map_id, instance_id, source_guid),
                        entry,
                        spawn_id,
                        store,
                    )
                {
                    let ctx = SmartEventContext {
                        invoker: Some(player_guid),
                        is_player_invoker: player_guid.is_player(),
                        var0: kind.var0(),
                        var1: kind.var1(),
                        difficulty_id: diff_id,
                        ..SmartEventContext::default()
                    };
                    let mut actions = if newly_created {
                        rt.on_initialize(Some(store), &ctx)
                    } else {
                        Vec::new()
                    };
                    let event_actions = kind.dispatch(rt, player_guid, &ctx, store);
                    if !event_actions.is_empty() {
                        out.events_processed += 1;
                    }
                    actions.extend(event_actions);
                    for action in actions {
                        if capture_gossip_action_like_cpp(
                            &action,
                            &mut out.gossip_outcome,
                            &mut summary,
                        ) {
                            continue;
                        }
                        summary.actions_executed += 1;
                        summary
                            .deferred_actions
                            .push((map_id, instance_id, source_guid, action));
                    }
                }
            }

            if !summary.deferred_actions.is_empty() {
                let admitted: Vec<(u16, u32, ObjectGuid)> = if source_guid.is_any_type_creature() {
                    vec![(map_id, instance_id, source_guid)]
                } else {
                    Vec::new()
                };
                execute_map_smart_actions_like_cpp(
                    &mut map_guard,
                    &mut state,
                    &admitted,
                    catalogs,
                    &recipients,
                    None,
                    &mut deliveries,
                    &mut summary,
                );
            }
            drop(state);
        }

        if !summary.pending_spawn_group_actions.is_empty()
            && let Some(hook) = catalogs.spawn_group_hook.as_deref()
        {
            for req in &summary.pending_spawn_group_actions.clone() {
                if let Some(map_entry) =
                    map_guard.find_map_mut(u32::from(req.map_id), req.instance_id)
                    && hook(
                        map_entry.map_mut(),
                        req.group_id,
                        req.spawn,
                        req.spawn_flags,
                    )
                {
                    summary.state_mutations += 1;
                    summary.mark_visibility_dirty_like_cpp(req.map_id, req.instance_id);
                }
            }
        }

        if !summary.pending_casts.is_empty() {
            executed_casts = execute_smart_pending_casts_like_cpp(
                &mut map_guard,
                &summary.pending_casts,
                catalogs.spell_store.as_deref(),
                catalogs.spell_duration_store.as_deref(),
                catalogs.difficulty_store.as_deref(),
            );
            for r in &recipients {
                if !r.is_in_world {
                    continue;
                }
                if let Some(map_entry) = map_guard.find_map(u32::from(r.map_id), r.instance_id)
                    && let Some(player) = map_entry.map().get_typed_player(r.guid)
                {
                    recipient_phases.insert(r.guid, player.unit().world().phase_shift().clone());
                }
            }
        }
    }

    if !executed_casts.is_empty() {
        append_executed_smart_cast_deliveries_like_cpp(
            &executed_casts,
            &recipients,
            &recipient_phases,
            catalogs.spell_x_spell_visual_store.as_deref(),
            catalogs.difficulty_store.as_deref(),
            &mut deliveries,
        );
    }

    // For ReceiveEmote (whose caller is not a gossip handler), deliver any
    // `SMART_ACTION_CLOSE_GOSSIP` directly to the invoking player outside locks.
    if matches!(kind, InteractiveSmartEventKindLikeCpp::ReceiveEmote { .. })
        && out.gossip_outcome.close_gossip
        && let Some(r) = recipients
            .iter()
            .find(|r| r.guid == player_guid && r.is_in_world)
    {
        deliveries.push(CreatureTextDeliveryLikeCpp {
            registration: r.registration,
            recipient_guid: r.guid,
            packet_bytes: GossipComplete {
                suppress_sound: false,
            }
            .to_bytes(),
            realm: false,
        });
    }

    out.casts_executed = executed_casts.len();
    out.actions_executed = summary.actions_executed;
    out.state_mutations = summary.state_mutations;
    out.packets_delivered = deliver_creature_text_packets_like_cpp(&deliveries, registry);

    if !summary.pending_game_event_controls.is_empty()
        && let Some(hook) = catalogs.game_event_control_hook.as_deref()
    {
        for &(start, event_id) in &summary.pending_game_event_controls {
            if hook(start, event_id) {
                out.state_mutations += 1;
            }
        }
    }
    if !summary.pending_conversation_script_events.is_empty() {
        let conv_registry = wow_world_core::session::global_conversation_script_registry_like_cpp();
        for ev in &summary.pending_conversation_script_events {
            conv_registry.dispatch_like_cpp(ev);
        }
    }
    for &(dirty_map_id, dirty_instance_id) in &summary.visibility_dirty_maps {
        for r in &recipients {
            if r.is_in_world && r.map_id == dirty_map_id && r.instance_id == dirty_instance_id {
                let _ = registry.request_current_visibility_refresh(
                    r.registration,
                    dirty_map_id,
                    dirty_instance_id,
                );
            }
        }
    }
    out
}

/// Dispatch live C++ `SmartAI::OnGossipHello` / `SmartGameObjectAI::OnGossipHello`
/// (`report_use == false`) or `SmartGameObjectAI::OnReportUse` (`report_use == true`).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_gossip_hello_smart_ai_like_cpp(
    map_id: u16,
    instance_id: u32,
    source_guid: ObjectGuid,
    player_guid: ObjectGuid,
    report_use: bool,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> InteractiveSmartAiDispatchSummaryLikeCpp {
    dispatch_interactive_smart_ai_like_cpp(
        map_id,
        instance_id,
        source_guid,
        player_guid,
        InteractiveSmartEventKindLikeCpp::GossipHello { report_use },
        catalogs,
        manager,
        registry,
        group_for_player,
    )
}

/// Dispatch live C++ `SmartAI::OnGossipSelect` / `SmartGameObjectAI::OnGossipSelect`
/// with `(menu_id, order_index)`.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_gossip_select_smart_ai_like_cpp(
    map_id: u16,
    instance_id: u32,
    source_guid: ObjectGuid,
    player_guid: ObjectGuid,
    menu_id: u32,
    order_index: u32,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> InteractiveSmartAiDispatchSummaryLikeCpp {
    dispatch_interactive_smart_ai_like_cpp(
        map_id,
        instance_id,
        source_guid,
        player_guid,
        InteractiveSmartEventKindLikeCpp::GossipSelect {
            menu_id,
            order_index,
        },
        catalogs,
        manager,
        registry,
        group_for_player,
    )
}

/// Dispatch live C++ `SmartAI::ReceiveEmote(player, text_emote_id)` for a
/// canonical in-world creature.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_receive_emote_smart_ai_like_cpp(
    map_id: u16,
    instance_id: u32,
    target_creature_guid: ObjectGuid,
    player_guid: ObjectGuid,
    text_emote_id: u32,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> InteractiveSmartAiDispatchSummaryLikeCpp {
    dispatch_interactive_smart_ai_like_cpp(
        map_id,
        instance_id,
        target_creature_guid,
        player_guid,
        InteractiveSmartEventKindLikeCpp::ReceiveEmote { text_emote_id },
        catalogs,
        manager,
        registry,
        group_for_player,
    )
}

fn dispatch_from_session_core_like_cpp(
    core: &SessionCore,
    source_guid: ObjectGuid,
    kind: InteractiveSmartEventKindLikeCpp,
) -> InteractiveSmartAiDispatchSummaryLikeCpp {
    let valid_source = source_guid.is_any_type_creature()
        || (kind.allows_gameobject() && source_guid.is_game_object());
    if !valid_source {
        return Default::default();
    }
    let (Some(player_guid), Some(manager), Some(registry), Some(catalogs)) = (
        core.player_guid,
        core.canonical_map_manager.as_ref(),
        core.player_registry.as_deref(),
        crate::live_creature_text_catalogs_like_cpp(),
    ) else {
        return Default::default();
    };
    let (map_id, instance_id) = core.current_runtime_map_key_like_cpp();
    let group_snapshots = core
        .group_registry()
        .map(|reg| reg.snapshots())
        .unwrap_or_default();
    dispatch_interactive_smart_ai_like_cpp(
        map_id,
        instance_id,
        source_guid,
        player_guid,
        kind,
        catalogs,
        manager,
        registry,
        |p_guid| {
            group_snapshots
                .iter()
                .find(|group| group.members.contains(&p_guid))
                .map(|group| ObjectGuid::create_group(group.group_guid))
        },
    )
}

pub(crate) fn dispatch_gossip_hello_smart_ai_from_session_core_hook_like_cpp(
    core: &SessionCore,
    source_guid: ObjectGuid,
    report_use: bool,
) -> SmartGossipHookOutcomeLikeCpp {
    dispatch_from_session_core_like_cpp(
        core,
        source_guid,
        InteractiveSmartEventKindLikeCpp::GossipHello { report_use },
    )
    .gossip_outcome
}

pub(crate) fn dispatch_gossip_select_smart_ai_from_session_core_hook_like_cpp(
    core: &SessionCore,
    source_guid: ObjectGuid,
    menu_id: u32,
    order_index: u32,
) -> SmartGossipHookOutcomeLikeCpp {
    dispatch_from_session_core_like_cpp(
        core,
        source_guid,
        InteractiveSmartEventKindLikeCpp::GossipSelect {
            menu_id,
            order_index,
        },
    )
    .gossip_outcome
}

pub(crate) fn dispatch_receive_emote_smart_ai_from_session_core_hook_like_cpp(
    core: &SessionCore,
    target_guid: ObjectGuid,
    text_emote_id: u32,
) {
    let _ = dispatch_from_session_core_like_cpp(
        core,
        target_guid,
        InteractiveSmartEventKindLikeCpp::ReceiveEmote { text_emote_id },
    );
}

/// Dispatch live `SmartAI::PassengerBoarded(passenger, seat_id, apply)` (`27` / `28`)
/// for a canonical vehicle creature on `(map_id, instance_id)`.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_passenger_boarded_smart_ai_like_cpp(
    map_id: u16,
    instance_id: u32,
    vehicle_creature_guid: ObjectGuid,
    passenger_guid: ObjectGuid,
    seat_id: i8,
    apply: bool,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> InteractiveSmartAiDispatchSummaryLikeCpp {
    dispatch_interactive_smart_ai_like_cpp(
        map_id,
        instance_id,
        vehicle_creature_guid,
        passenger_guid,
        InteractiveSmartEventKindLikeCpp::PassengerBoarded { seat_id, apply },
        catalogs,
        manager,
        registry,
        group_for_player,
    )
}

pub(crate) fn dispatch_passenger_boarded_smart_ai_from_session_core_hook_like_cpp(
    core: &SessionCore,
    vehicle_guid: ObjectGuid,
    passenger_guid: ObjectGuid,
    seat_id: i8,
    apply: bool,
) {
    if !vehicle_guid.is_any_type_creature() || passenger_guid.is_empty() {
        return;
    }
    let (Some(manager), Some(registry), Some(catalogs)) = (
        core.canonical_map_manager.as_ref(),
        core.player_registry.as_deref(),
        crate::live_creature_text_catalogs_like_cpp(),
    ) else {
        return;
    };
    let (map_id, instance_id) = core.current_runtime_map_key_like_cpp();
    let group_snapshots = core
        .group_registry()
        .map(|reg| reg.snapshots())
        .unwrap_or_default();
    let _ = dispatch_passenger_boarded_smart_ai_like_cpp(
        map_id,
        instance_id,
        vehicle_guid,
        passenger_guid,
        seat_id,
        apply,
        catalogs,
        manager,
        registry,
        |p_guid| {
            group_snapshots
                .iter()
                .find(|group| group.members.contains(&p_guid))
                .map(|group| ObjectGuid::create_group(group.group_guid))
        },
    );
}
