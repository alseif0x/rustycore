//! Selection-identity and combat-log ordering helpers for native creature combat.

use super::super::*;

/// Bind same-tick respawns to the exact live records inserted into the current
/// selection by the lifecycle phase. Their zero identity is an insertion
/// marker, not an identity that can safely cross the later awaited callbacks.
pub(super) fn capture_new_selection_record_identities_like_cpp(
    manager: &wow_map::MapManager,
    selection: &mut [AdmittedCreatureExecutionObjectLikeCpp],
) -> Result<(), &'static str> {
    for object in selection
        .iter_mut()
        .filter(|object| object.record_identity == 0)
    {
        if manager.map_incarnation_like_cpp(wow_map::MapKey::new(object.map_id, object.instance_id))
            != Some(object.incarnation)
        {
            return Err("Respawned Creature Map incarnation changed");
        }
        let Some(record_identity) = manager
            .find_map(object.map_id, object.instance_id)
            .and_then(|map| {
                map.map().with_creature_like_cpp(
                    object.creature_guid,
                    super::super::admission::canonical_creature_record_identity_like_cpp,
                )
            })
        else {
            return Err("Respawned Creature selection record is unavailable");
        };
        object.record_identity = record_identity;
    }
    Ok(())
}

/// Revalidate one pending swing's attacker against the exact record selected
/// for this phase. This check is repeated after every awaited combat callback
/// before the executor can continue against that Creature GUID.
pub(super) fn selected_creature_record_is_current_like_cpp(
    manager: &wow_map::MapManager,
    selection: &[AdmittedCreatureExecutionObjectLikeCpp],
    map_id: u16,
    instance_id: u32,
    creature_guid: wow_core::ObjectGuid,
) -> bool {
    let Some(object) = selection.iter().find(|object| {
        object.map_id == u32::from(map_id)
            && object.instance_id == instance_id
            && object.creature_guid == creature_guid
    }) else {
        return false;
    };
    if manager.map_incarnation_like_cpp(wow_map::MapKey::new(object.map_id, object.instance_id))
        != Some(object.incarnation)
    {
        return false;
    }
    manager
        .find_map(object.map_id, object.instance_id)
        .and_then(|map| {
            map.map().with_creature_like_cpp(
                object.creature_guid,
                super::super::admission::canonical_creature_record_identity_like_cpp,
            )
        })
        .is_some_and(|identity| identity == object.record_identity)
}

type PrimaryPlayerResidenceLikeCpp = (wow_map::PlayerHandle, wow_map::MapKey, u64, u64);

pub(super) fn primary_creature_record_identity_is_current_like_cpp(
    manager: &wow_map::MapManager,
    map_id: u16,
    instance_id: u32,
    creature_guid: wow_core::ObjectGuid,
    expected_identity: u64,
) -> bool {
    manager
        .find_map(u32::from(map_id), instance_id)
        .and_then(|managed| {
            managed.map().with_creature_like_cpp(
                creature_guid,
                super::super::admission::canonical_creature_record_identity_like_cpp,
            )
        })
        == Some(expected_identity)
}

pub(super) fn selected_swing_and_primary_residence_are_current_like_cpp(
    manager: &wow_map::MapManager,
    admission: &AdmittedCreatureExecutionLikeCpp,
    selection: &[AdmittedCreatureExecutionObjectLikeCpp],
    swing: &super::super::creature_melee_tick::PendingCreatureSwingLikeCpp,
    primary_player: Option<PrimaryPlayerResidenceLikeCpp>,
    primary_creature_identity: Option<u64>,
) -> bool {
    if manager.tick_coordination_like_cpp()
        != wow_map::MapTickCoordinationStateLikeCpp::AwaitingSessions(admission.tick_epoch)
        || admission.maps.iter().any(|map| {
            manager.map_incarnation_like_cpp(wow_map::MapKey::new(map.map_id, map.instance_id))
                != Some(map.incarnation)
        })
        || !selected_creature_record_is_current_like_cpp(
            manager,
            selection,
            swing.map_id,
            swing.instance_id,
            swing.attacker_guid,
        )
    {
        return false;
    }
    if swing.victim_guid.is_player() {
        primary_player.is_some_and(|(handle, map_key, map_incarnation, residence_revision)| {
            manager.current_player_admission_like_cpp(handle.guid())
                == Some((handle, residence_revision))
                && manager.map_incarnation_like_cpp(map_key) == Some(map_incarnation)
                && manager.player_active_residence_revision_like_cpp(handle)
                    == Some((map_key, residence_revision))
        })
    } else {
        let Some(expected_identity) = primary_creature_identity else {
            return false;
        };
        primary_creature_record_identity_is_current_like_cpp(
            manager,
            swing.map_id,
            swing.instance_id,
            swing.victim_guid,
            expected_identity,
        )
    }
}

pub(super) fn split_log_event_like_cpp(
    source_guid: wow_core::ObjectGuid,
    map_id: u16,
    instance_id: u32,
    packet_bytes: Vec<u8>,
) -> wow_world_core::runtime_plan::RuntimeEvent {
    wow_world_core::runtime_plan::RuntimeEvent {
        source_guid,
        recipients: wow_world_core::runtime_plan::RecipientRule::MapBroadcastVisible {
            map_id,
            instance_id,
        },
        packet_bytes,
    }
}

pub(super) fn ordered_combat_events_like_cpp(
    events: Vec<wow_world_core::runtime_plan::RuntimeEvent>,
    admission: &AdmittedCreatureExecutionLikeCpp,
    map_id: u16,
    instance_id: u32,
) -> Result<MapPlayerCombatCall, &'static str> {
    let producer_map_key = wow_map::MapKey::new(u32::from(map_id), instance_id);
    let producer_map_incarnation = admission
        .maps
        .iter()
        .find(|map| map.map_id == producer_map_key.map_id && map.instance_id == instance_id)
        .map(|map| map.incarnation)
        .ok_or("Ordered combat event Map was not admitted")?;
    Ok(MapPlayerCombatCall::RuntimeEvents {
        events,
        producer_map_key,
        producer_map_incarnation,
    })
}

pub(super) fn attach_matching_attack_start_like_cpp(
    outcome: &mut AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    command: &mut CommittedMapCreatureMelee,
) {
    if let Some((attack_start, attack_start_events)) = take_committed_attack_start_like_cpp(
        &mut outcome.aggro_committed_starts,
        &mut outcome.aggro.plan,
        command.command.attacker_guid,
        command.command.victim_guid,
        command.command.map_id,
        command.command.instance_id,
    ) {
        command.attack_start = Some(attack_start);
        command.attack_start_events = attack_start_events;
    }
}

pub(super) fn split_damage_state_after_entry_like_cpp(
    state: &mut super::super::creature_melee_tick::MeleeSwingStateLikeCpp,
    remaining_damage: u32,
    absorbed: u32,
) {
    if absorbed == 0 {
        return;
    }
    state.absorbed_damage = state.absorbed_damage.saturating_add(absorbed);
    state.hit_info &= !(wow_packet::packets::combat::HIT_INFO_FULL_ABSORB
        | wow_packet::packets::combat::HIT_INFO_PARTIAL_ABSORB);
    state.hit_info |= if remaining_damage == 0 {
        wow_packet::packets::combat::HIT_INFO_FULL_ABSORB
    } else {
        wow_packet::packets::combat::HIT_INFO_PARTIAL_ABSORB
    };
    if let Some((info, _, _)) = state.creature_victim_presentation.as_mut() {
        *info &= !(wow_packet::packets::combat::HIT_INFO_FULL_ABSORB
            | wow_packet::packets::combat::HIT_INFO_PARTIAL_ABSORB);
        *info |= if remaining_damage == 0 {
            wow_packet::packets::combat::HIT_INFO_FULL_ABSORB
        } else {
            wow_packet::packets::combat::HIT_INFO_PARTIAL_ABSORB
        };
    }
}

/// Move one aggro start onto its admitted hit/death call and remove only that
/// start's duplicate deferred wire event. Other aggro events keep their order
/// and existing delivery path.
pub(super) fn take_committed_attack_start_like_cpp(
    starts: &mut Vec<wow_world_core::session::mailbox::CreatureAttackStartLikeCppCommand>,
    aggro_plan: &mut wow_world_core::runtime_plan::RuntimePlan,
    attacker_guid: wow_core::ObjectGuid,
    victim_guid: wow_core::ObjectGuid,
    map_id: u16,
    instance_id: u32,
) -> Option<(
    wow_world_core::session::mailbox::CreatureAttackStartLikeCppCommand,
    Vec<wow_world_core::runtime_plan::RuntimeEvent>,
)> {
    let start_index = starts.iter().position(|start| {
        start.attacker_guid == attacker_guid
            && start.victim_guid == victim_guid
            && start.map_id == map_id
            && start.instance_id == instance_id
    })?;
    let mut start = starts.remove(start_index);
    use wow_packet::ServerPacket as _;
    let packet_bytes = wow_packet::packets::combat::AttackStart {
        attacker: start.attacker_guid,
        victim: start.victim_guid,
    }
    .to_bytes();
    let start_event_index = aggro_plan.events.iter().position(|event| {
        event.source_guid == start.attacker_guid && event.packet_bytes == packet_bytes
    });
    let mut attack_start_events = Vec::new();
    if let Some(start_event_index) = start_event_index {
        let mut retained = Vec::with_capacity(aggro_plan.events.len());
        for (index, event) in aggro_plan.events.drain(..).enumerate() {
            if index <= start_event_index && event.source_guid == start.attacker_guid {
                attack_start_events.push(event);
            } else {
                retained.push(event);
            }
        }
        aggro_plan.events = retained;
    }
    // The Session rail sends the packet prelude to the victim before the
    // melee prefix; the root runtime synchronously publishes these original
    // events to the other observers. With no matching plan event, Session
    // uses its fallback AttackStart delivery path.
    start.packet_already_broadcast = !attack_start_events.is_empty();
    Some((start, attack_start_events))
}
