// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Group and party delivery owned by the Social boundary (#1263 F5).
//!
//! These are the session-independent group projections, fan-out helpers and
//! packet builders that `handlers/group` used to hold. They take the registry
//! and group snapshots directly; the two helpers that need the `WorldSession`
//! itself stay in the World facade.

use std::{sync::Arc, time::Duration};

use tracing::warn;
use wow_constants::PowerType;
use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::party::{
    GroupNewLeader, PartyDifficultySettings, PartyLootSettings, PartyMemberAuraState,
    PartyMemberFullState, PartyMemberPetStats, PartyPlayerInfo, PartyUpdate, RaidMarker,
    RaidMarkersChanged, ReadyCheckCompleted, ReadyCheckResponse, ReadyCheckStarted,
    RoleChangedInform, RolePollInform, SendRaidTargetUpdateAll, SendRaidTargetUpdateSingle,
};
use wow_persistence::{SocialPartyInviteLookupOutcomeLikeCpp, SocialPersistencePortLikeCpp};
use wow_social::group::{
    GroupInfo, GroupRegistry, MEMBER_FLAG_ASSISTANT_LIKE_CPP, ReadyCheckEventLikeCpp,
};
use wow_world_core::phasing::party_member_phase_states_like_cpp;
use wow_world_core::session::directory::{
    PlayerDirectorySendError, PlayerRegistration, PlayerRegistry,
};
use wow_world_core::session::mailbox::{
    SendPartyUpdateLikeCppCommand, SendRealmPacketLikeCppCommand, SessionCommand,
};
use wow_world_core::session::{AFLAG_SCALABLE_LIKE_CPP, PLAYER_FLAGS_GHOST_LIKE_CPP};

pub const PARTY_REALM_COMMAND_TIMEOUT_LIKE_CPP: Duration = Duration::from_millis(250);

/// Canonical represented group lookup matching C++ `Player::GetGroup` semantics.
///
/// C++ anchor: `Player::GetGroup(Optional<uint8> partyIndex)` at
/// `/home/server/woltk-trinity-legacy/src/server/game/Entities/Player/Player.cpp:23429-23444`.
///
/// 1. Validates `cached_group_guid` against canonical `GroupRegistry` membership
///    and represented `PartyIndex`/`GroupCategory`: the cached group must exist,
///    `sender_guid` must be a current member, and the represented category must
///    match when `party_index` is present.
/// 2. If cache is missing, stale, or category-mismatched, scans `GroupRegistry`
///    for a group containing `sender_guid` that also matches `party_index`.
/// 3. Returns `None` when `sender_guid` is not a member of any represented group
///    matching the requested category.
///
/// Boundary: RustyCore currently represents HOME groups only by default.
/// `PartyIndex=Some(1)` / INSTANCE, original-group, BG and BF group ownership do
/// not fall back to HOME and remain unsupported until real state exists.
pub fn current_group_guid_like_cpp(
    group_reg: &GroupRegistry,
    cached_group_guid: Option<u64>,
    sender_guid: ObjectGuid,
    party_index: Option<u8>,
) -> Option<u64> {
    // 1. Validate cache: group must exist, sender must be a member, and category must match.
    if let Some(gid) = cached_group_guid {
        if let Some(group) = group_reg.get(&gid) {
            if group.members.contains(&sender_guid)
                && group.matches_party_index_like_cpp(party_index)
            {
                return Some(gid);
            }
        }
    }
    // 2. Fallback: scan for any group containing sender in the requested category.
    group_reg
        .snapshots()
        .into_iter()
        .find(|group| {
            group.members.contains(&sender_guid) && group.matches_party_index_like_cpp(party_index)
        })
        .map(|group| group.group_guid)
}

pub fn party_member_full_state_like_cpp(
    target_guid: ObjectGuid,
    registry: Option<&PlayerRegistry>,
) -> PartyMemberFullState {
    let Some(entry) = registry.and_then(|registry| registry.party_member(target_guid)) else {
        return PartyMemberFullState {
            member_guid: target_guid,
            for_enemy: false,
            status: 0,
            power_type: 0,
            current_health: 0,
            max_health: 0,
            current_power: 0,
            max_power: 0,
            level: 0,
            spec_id: 0,
            zone_id: 0,
            position_x: 0,
            position_y: 0,
            position_z: 0,
            vehicle_seat: 0,
            party_type: [0; 2],
            phases: Default::default(),
            auras: Vec::new(),
            pet_stats: None,
            dungeon_score: Default::default(),
        };
    };

    let pos = entry.position;
    // Represented subset of C++ `PartyMemberFullState::Initialize(Player*)`.
    // Remaining unsupported runtime-owned fields stay explicit instead of
    // being guessed here.
    let mut status = 1u16; // MEMBER_STATUS_ONLINE
    if entry.is_pvp {
        status |= 0x0002; // MEMBER_STATUS_PVP
    }
    if !entry.is_alive {
        if entry.is_ghost {
            status |= 0x0008; // MEMBER_STATUS_GHOST
        } else {
            status |= 0x0004; // MEMBER_STATUS_DEAD
        }
    }
    if entry.is_ffa_pvp {
        status |= 0x0010; // MEMBER_STATUS_PVP_FFA
    }
    if entry.is_afk {
        status |= 0x0040; // MEMBER_STATUS_AFK
    }
    if entry.is_dnd {
        status |= 0x0080; // MEMBER_STATUS_DND
    }
    if entry.in_vehicle {
        status |= 0x0200; // MEMBER_STATUS_VEHICLE
    }

    PartyMemberFullState {
        member_guid: target_guid,
        for_enemy: false,
        status,
        power_type: entry.power_type,
        current_health: i32::try_from(entry.current_health).unwrap_or(i32::MAX),
        max_health: i32::try_from(entry.max_health).unwrap_or(i32::MAX),
        current_power: entry.current_power,
        max_power: entry.max_power,
        level: entry.level as u16,
        spec_id: entry.spec_id.min(u32::from(u16::MAX)) as u16,
        zone_id: entry.zone_id.min(u32::from(u16::MAX)) as u16,
        position_x: pos.x as i16,
        position_y: pos.y as i16,
        position_z: pos.z as i16,
        vehicle_seat: entry.party_member_vehicle_seat,
        party_type: entry.party_member_party_type,
        phases: entry.party_member_phase_states.clone(),
        auras: entry.party_member_auras.clone(),
        pet_stats: entry.party_member_pet_stats.clone(),
        dungeon_score: Default::default(),
    }
}

fn party_member_visible_auras_from_unit_like_cpp(
    unit: &wow_entities::Unit,
) -> Vec<PartyMemberAuraState> {
    let auras = &unit.subsystems().auras;
    let mut visible: Vec<_> = auras.visible_auras.iter().collect();
    visible.sort_by_key(|(slot, _)| **slot);
    visible
        .into_iter()
        .map(|(slot, aura_ref)| {
            let active_flags = auras
                .applied_auras
                .iter()
                .filter(|applied| applied.aura_ref() == *aura_ref)
                .fold(0u32, |mask, applied| mask | applied.effect_mask);
            let application = auras.visible_aura_applications_like_cpp.get(slot);
            let flags = application.map_or(0, |application| application.flags);
            let points = application
                .filter(|_| flags & AFLAG_SCALABLE_LIKE_CPP != 0)
                .map(|application| {
                    application
                        .effect_amounts
                        .iter()
                        .filter(|effect| {
                            effect.effect_index < u32::BITS as u8
                                && active_flags & (1u32 << effect.effect_index) != 0
                        })
                        .map(|effect| effect.amount as f32)
                        .collect()
                })
                .unwrap_or_default();
            PartyMemberAuraState {
                spell_id: i32::try_from(aura_ref.spell_id).unwrap_or(i32::MAX),
                flags: flags.min(u32::from(u16::MAX)) as u16,
                active_flags,
                points,
            }
        })
        .collect()
}

/// Build `SMSG_PARTY_MEMBER_FULL_STATE` (`0x2759`, `CONNECTION_TYPE_REALM`) directly from a
/// canonical `Player` (`WorldPackets::Party::PartyMemberFullState::Initialize(Player const*)`,
/// `PartyPackets.cpp:580-706`).
#[must_use]
pub fn party_member_full_state_from_player_like_cpp(
    player: &wow_entities::Player,
    party_type: [u8; 2],
) -> PartyMemberFullState {
    let unit = player.unit();
    let gs = player.gameplay_state();

    let mut status = 0x0001u16; // MEMBER_STATUS_ONLINE
    if unit.is_pvp_like_cpp() {
        status |= 0x0002; // MEMBER_STATUS_PVP
    }
    if !unit.is_alive() {
        if player.has_player_flag(PLAYER_FLAGS_GHOST_LIKE_CPP) {
            status |= 0x0008; // MEMBER_STATUS_GHOST
        } else {
            status |= 0x0004; // MEMBER_STATUS_DEAD
        }
    }
    if unit.is_ffa_pvp_like_cpp() {
        status |= 0x0010; // MEMBER_STATUS_PVP_FFA
    }
    if player.is_afk_like_cpp() {
        status |= 0x0040; // MEMBER_STATUS_AFK
    }
    if player.is_dnd_like_cpp() {
        status |= 0x0080; // MEMBER_STATUS_DND
    }
    if unit.subsystems().vehicle.vehicle_guid.is_some() || gs.vehicle_seat_flags.is_some() {
        status |= 0x0200; // MEMBER_STATUS_VEHICLE
    }

    let power_type = unit.data().display_power;
    let power = wow_entities::represented_power_type_from_u8_like_cpp(power_type)
        .unwrap_or(PowerType::Mana);
    let current_power = u16::try_from(player.get_power(power).max(0)).unwrap_or(u16::MAX);
    let max_power = u16::try_from(player.get_max_power(power).max(0)).unwrap_or(u16::MAX);

    let local_zone = gs.world_local.zone_id_like_cpp();
    let raw_zone_id = if local_zone != 0 {
        local_zone
    } else {
        unit.world().zone_id()
    };
    let pos = unit.world().position();
    let vehicle_seat = gs
        .vehicle_seat_id
        .and_then(|seat| i32::try_from(seat).ok())
        .unwrap_or(0);
    let phases = party_member_phase_states_like_cpp(unit.world().phase_shift()).unwrap_or_default();
    let auras = party_member_visible_auras_from_unit_like_cpp(unit);
    let pet_stats = gs.pet_guid.map(|pet_guid| {
        let stable_info = gs
            .pet_lifecycle
            .stable
            .current_pet_index
            .and_then(|idx| gs.pet_lifecycle.stable.active_pets.get(idx as usize))
            .and_then(Option::as_ref);
        let health = stable_info
            .map(|info| i32::try_from(info.health).unwrap_or(i32::MAX))
            .unwrap_or(0);
        PartyMemberPetStats {
            guid: pet_guid,
            model_id: stable_info
                .map(|info| i32::try_from(info.display_id).unwrap_or(i32::MAX))
                .unwrap_or(0),
            current_health: health,
            max_health: health,
            auras: Vec::new(),
            name: stable_info
                .map(|info| info.name.clone())
                .unwrap_or_default(),
        }
    });

    PartyMemberFullState {
        member_guid: player.guid(),
        for_enemy: false,
        status,
        power_type,
        current_health: i32::try_from(unit.data().health).unwrap_or(i32::MAX),
        max_health: i32::try_from(unit.data().max_health).unwrap_or(i32::MAX),
        current_power,
        max_power,
        level: u16::from(player.level_like_cpp()),
        spec_id: player
            .primary_specialization_id_like_cpp()
            .min(u32::from(u16::MAX)) as u16,
        zone_id: raw_zone_id.min(u32::from(u16::MAX)) as u16,
        position_x: pos.x as i16,
        position_y: pos.y as i16,
        position_z: pos.z as i16,
        vehicle_seat,
        party_type,
        phases,
        auras,
        pet_stats,
        dungeon_score: Default::default(),
    }
}

/// C++ `Player::GetFactionGroupForRace` (`Player.cpp:6297-6304`) fallback when
/// `ChrRacesStore`/`FactionTemplateStore` are not passed directly:
/// `FACTION_MASK_PLAYER | FACTION_MASK_ALLIANCE` (`3`) for Alliance races,
/// `FACTION_MASK_PLAYER | FACTION_MASK_HORDE` (`5`) for Horde races, and `1`
/// (`FACTION_MASK_PLAYER`) for unknown races (`DBCEnums.h:908-912`).
const fn faction_group_for_race_fallback_like_cpp(race: u8) -> u8 {
    match race {
        // Human, Dwarf, Night Elf, Gnome, Draenei, Worgen, Pandaren (Alliance)
        1 | 3 | 4 | 7 | 11 | 22 | 25 => 3,
        // Orc, Undead, Tauren, Troll, Goblin, Blood Elf, Pandaren (Horde)
        2 | 5 | 6 | 8 | 9 | 10 | 26 => 5,
        _ => 1,
    }
}

pub fn party_player_info_like_cpp(
    group: &GroupInfo,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
) -> Option<PartyPlayerInfo> {
    let slot = group.member_slot_like_cpp(guid);
    if let Some(entry) = registry.social_recipient(guid) {
        let race = if entry.race == 0 {
            slot.map(|slot| slot.race).unwrap_or_default()
        } else {
            entry.race
        };
        return Some(PartyPlayerInfo {
            guid,
            name: if entry.player_name.is_empty() {
                slot.map(|slot| slot.name.clone()).unwrap_or_default()
            } else {
                entry.player_name.clone()
            },
            class: if entry.class == 0 {
                slot.map(|slot| slot.class).unwrap_or_default()
            } else {
                entry.class
            },
            subgroup: slot.map(|slot| slot.subgroup).unwrap_or_default(),
            flags: slot.map(|slot| slot.flags).unwrap_or_default(),
            roles_assigned: slot.map(|slot| slot.roles).unwrap_or_default(),
            faction_group: faction_group_for_race_fallback_like_cpp(race),
            connected: true,
        });
    }

    // C++ `Group::SendUpdateToPlayer` (`Group.cpp:852-874`): serialize offline
    // members from `m_memberSlots` with `Connected = false`.
    let slot = slot?;
    Some(PartyPlayerInfo {
        guid,
        name: slot.name.clone(),
        class: slot.class,
        subgroup: slot.subgroup,
        flags: slot.flags,
        roles_assigned: slot.roles,
        faction_group: faction_group_for_race_fallback_like_cpp(slot.race),
        connected: false,
    })
}

fn party_update_like_cpp(
    group: &GroupInfo,
    player_list: Vec<PartyPlayerInfo>,
    my_index: i32,
    sequence_num: i32,
    leader_faction_group: u8,
    include_group_settings: bool,
) -> PartyUpdate {
    PartyUpdate {
        party_flags: group.group_flags,
        party_index: group.group_category_like_cpp(),
        party_type: 1,
        my_index,
        party_guid: group.group_guid,
        sequence_num,
        leader_guid: group.leader_guid,
        leader_faction_group,
        player_list,
        loot_settings: include_group_settings.then(|| PartyLootSettings {
            method: group.loot_method,
            loot_master: if group.loot_method == 2 {
                group.master_looter_guid
            } else {
                ObjectGuid::EMPTY
            },
            threshold: group.loot_threshold,
        }),
        difficulty_settings: include_group_settings.then(|| PartyDifficultySettings {
            dungeon_difficulty_id: group.dungeon_difficulty_id,
            raid_difficulty_id: group.raid_difficulty_id,
            legacy_raid_difficulty_id: group.legacy_raid_difficulty_id,
        }),
    }
}

/// Publish the initial C++ `Group::SendUpdateToPlayer` projection after login
/// map insertion. The logging-in member receives its packet directly because
/// its session has not reached `LoggedIn`; other connected members receive the
/// existing incarnation-bound command without a full-state packet tail.
pub fn send_initial_group_update_after_login_like_cpp(
    social: &mut crate::SessionSocialLimits,
    hub: &mut wow_world_core::session::HubMut<'_>,
) {
    let Some(current_guid) = hub.core.player_guid() else {
        return;
    };
    let Some(group_registry) = hub.core.directory.group_registry.as_ref().cloned() else {
        return;
    };
    let Some(Some(group_guid)) = hub
        .core
        .player_group_owner_access_like_cpp()
        .canonical_group_guid_like_cpp()
    else {
        return;
    };
    let Some(group) = group_registry.get(&group_guid) else {
        return;
    };
    if group.group_guid != group_guid || !group.members.contains(&current_guid) {
        return;
    }
    let Some(my_index) = group
        .member_slots
        .iter()
        .position(|slot| slot.guid == current_guid)
        .and_then(|index| i32::try_from(index).ok())
    else {
        return;
    };
    let Some(leader_slot) = group
        .member_slots
        .iter()
        .find(|slot| slot.guid == group.leader_guid)
    else {
        return;
    };

    let player_registry = hub.core.player_registry.as_ref().map(Arc::clone);
    let (player_list, leader_faction_group) = {
        let catalogs = hub.catalogs;
        let faction_group_for_race = |race: u8| {
            catalogs
                .chr
                .races_store
                .as_ref()
                .and_then(|store| store.get(u32::from(race)))
                .and_then(|race| u32::try_from(race.faction_id).ok())
                .and_then(|faction_id| {
                    catalogs
                        .factions
                        .template_store
                        .as_ref()
                        .and_then(|store| store.get(faction_id))
                })
                .map(|template| template.faction_group)
                .unwrap_or(1)
        };
        let players: Vec<PartyPlayerInfo> = group
            .member_slots
            .iter()
            .map(|slot| PartyPlayerInfo {
                guid: slot.guid,
                name: slot.name.clone(),
                class: slot.class,
                faction_group: faction_group_for_race(slot.race),
                subgroup: slot.subgroup,
                flags: slot.flags,
                roles_assigned: slot.roles,
                connected: slot.guid == current_guid
                    || player_registry
                        .as_ref()
                        .is_some_and(|registry| registry.social_recipient(slot.guid).is_some()),
            })
            .collect();
        (players, faction_group_for_race(leader_slot.race))
    };
    let remote_recipients = group
        .member_slots
        .iter()
        .enumerate()
        .filter(|(_, slot)| slot.guid != current_guid)
        .filter_map(|(index, slot)| {
            let registry = player_registry.as_ref()?;
            registry.social_recipient(slot.guid)?;
            let registration = registry.control_address(slot.guid)?.registration();
            Some((slot.guid, i32::try_from(index).ok()?, registration))
        })
        .collect::<Vec<_>>();

    let Some(sequence_num) =
        social.next_group_update_sequence_number_like_cpp(hub, group.group_category)
    else {
        return;
    };
    let include_group_settings = group.member_slots.len() > 1;
    let current_update = party_update_like_cpp(
        &group,
        player_list.clone(),
        my_index,
        sequence_num,
        leader_faction_group,
        include_group_settings,
    );
    hub.core.send_packet_realm(&current_update);

    if let Some(registry) = player_registry.as_ref() {
        for (recipient, recipient_index, registration) in remote_recipients {
            let command = SendPartyUpdateLikeCppCommand {
                recipient,
                party_update: party_update_like_cpp(
                    &group,
                    player_list.clone(),
                    recipient_index,
                    0,
                    leader_faction_group,
                    include_group_settings,
                ),
                member_full_state_packets: Vec::new(),
            };
            if registry
                .try_send_current_command(
                    registration,
                    SessionCommand::SendPartyUpdateLikeCpp(command),
                )
                .is_err()
            {
                warn!(member = %recipient, "failed to queue login party update for remote session");
            }
        }
    }
}

/// Sends `PartyUpdate` + `PartyMemberFullState` to every member of `group`.
///
/// Each member gets a `PartyUpdate` where their own `my_index` reflects their
/// position in the member list.  A `PartyMemberFullState` is then sent for
/// every *other* member.
pub fn send_party_update(group: &GroupInfo, registry: &PlayerRegistry, _vra: u32) {
    // Pre-build the full PlayerList (ALL members including offline slots,
    // matching C++ `Group::SendUpdateToPlayer`, `Group.cpp:850-874`).
    let all_players: Vec<PartyPlayerInfo> = group
        .members
        .iter()
        .filter_map(|&guid| party_player_info_like_cpp(group, registry, guid))
        .collect();
    let leader_faction_group = all_players
        .iter()
        .find(|info| info.guid == group.leader_guid)
        .map(|info| info.faction_group)
        .unwrap_or_else(|| {
            group
                .member_slot_like_cpp(group.leader_guid)
                .map(|slot| faction_group_for_race_fallback_like_cpp(slot.race))
                .unwrap_or(1)
        });

    for &member_guid in &group.members {
        let member_entry = match registry.control_address(member_guid) {
            Some(e) => e,
            None => continue,
        };
        let my_idx = all_players
            .iter()
            .position(|info| info.guid == member_guid)
            .and_then(|idx| i32::try_from(idx).ok())
            .unwrap_or(-1);

        let update = party_update_like_cpp(
            group,
            all_players.clone(),
            my_idx,
            0,
            leader_faction_group,
            true,
        );

        let mut member_full_state_packets = Vec::new();
        for &other_guid in &group.members {
            if other_guid == member_guid {
                continue;
            }
            if registry.party_member(other_guid).is_some() {
                let full_state = party_member_full_state_like_cpp(other_guid, Some(registry));
                member_full_state_packets.push(full_state.to_bytes());
            }
        }

        let command = SendPartyUpdateLikeCppCommand {
            recipient: member_guid,
            party_update: update,
            member_full_state_packets,
        };
        #[cfg(not(any(test, feature = "test-fixtures")))]
        if registry
            .try_send_current_command(
                member_entry.registration(),
                SessionCommand::SendPartyUpdateLikeCpp(command),
            )
            .is_err()
        {
            warn!(member = %member_guid, "failed to queue party update for remote session");
        }
        #[cfg(any(test, feature = "test-fixtures"))]
        {
            registry
                .send_current_command_blocking_timeout(
                    member_entry.registration(),
                    SessionCommand::SendPartyUpdateLikeCpp(command),
                    Duration::from_secs(1),
                )
                .expect("test session dispatcher accepts PartyUpdate command");
        }
    }
}

pub async fn send_group_new_leader_like_cpp(
    group: &GroupInfo,
    registry: &PlayerRegistry,
    new_leader_name: &str,
) {
    let packet = GroupNewLeader {
        party_index: group.group_category_like_cpp() as i8,
        name: new_leader_name.to_string(),
    }
    .to_bytes();

    let recipients = registry.group_presences_in_order(&group.members);
    for recipient in recipients {
        let _ = send_realm_packet_to_player_like_cpp(
            registry,
            recipient.registration,
            recipient.guid,
            packet.clone(),
        )
        .await;
    }
}

pub fn first_connected_group_member_like_cpp(
    group: &GroupInfo,
    registry: &PlayerRegistry,
) -> Option<ObjectGuid> {
    group
        .members
        .iter()
        .copied()
        .find(|member_guid| registry.group_presence(*member_guid).is_some())
}

pub fn sender_can_start_ready_check_like_cpp(group: &GroupInfo, sender_guid: ObjectGuid) -> bool {
    group.leader_guid == sender_guid
        || group
            .member_slot_like_cpp(sender_guid)
            .is_some_and(|slot| (slot.flags & MEMBER_FLAG_ASSISTANT_LIKE_CPP) != 0)
}

pub async fn target_social_ignores_inviter_like_cpp(
    port: Option<std::sync::Arc<dyn SocialPersistencePortLikeCpp>>,
    target_guid: ObjectGuid,
    inviter_guid: ObjectGuid,
    inviter_account_id: u32,
) -> bool {
    let Some(port) = port else {
        return false;
    };

    match port
        .party_invite_target_ignores_like_cpp(
            target_guid.counter(),
            inviter_guid.counter(),
            inviter_account_id,
        )
        .await
    {
        SocialPartyInviteLookupOutcomeLikeCpp::Resolved(ignores) => ignores,
        SocialPartyInviteLookupOutcomeLikeCpp::Failed { reason } => {
            warn!(
                error = %reason,
                target = ?target_guid,
                inviter = ?inviter_guid,
                "PartyInvite social ignore lookup failed"
            );
            false
        }
    }
}

pub async fn target_social_has_inviter_friend_like_cpp(
    port: Option<std::sync::Arc<dyn SocialPersistencePortLikeCpp>>,
    target_guid: ObjectGuid,
    inviter_guid: ObjectGuid,
) -> bool {
    let Some(port) = port else {
        return false;
    };

    match port
        .party_invite_target_has_friend_like_cpp(target_guid.counter(), inviter_guid.counter())
        .await
    {
        SocialPartyInviteLookupOutcomeLikeCpp::Resolved(has_friend) => has_friend,
        SocialPartyInviteLookupOutcomeLikeCpp::Failed { reason } => {
            warn!(
                error = %reason,
                target = ?target_guid,
                inviter = ?inviter_guid,
                "PartyInvite social friend lookup failed"
            );
            false
        }
    }
}

pub fn connected_group_members_like_cpp(
    group: &GroupInfo,
    registry: &PlayerRegistry,
) -> Vec<ObjectGuid> {
    group
        .members
        .iter()
        .copied()
        .filter(|member_guid| registry.group_presence(*member_guid).is_some())
        .collect()
}

pub fn send_ready_check_events_like_cpp(
    events: &[ReadyCheckEventLikeCpp],
    group: &GroupInfo,
    registry: &PlayerRegistry,
) {
    let recipients = registry.group_presences_in_order(&group.members);

    for event in events {
        let bytes = match *event {
            ReadyCheckEventLikeCpp::Started {
                party_index,
                party_guid,
                initiator_guid,
                duration_ms,
            } => ReadyCheckStarted {
                party_index,
                party_guid,
                initiator_guid,
                duration_ms,
            }
            .to_bytes(),
            ReadyCheckEventLikeCpp::Response {
                party_guid,
                player,
                is_ready,
            } => ReadyCheckResponse {
                party_guid,
                player,
                is_ready,
            }
            .to_bytes(),
            ReadyCheckEventLikeCpp::Completed {
                party_index,
                party_guid,
            } => ReadyCheckCompleted {
                party_index,
                party_guid,
            }
            .to_bytes(),
        };

        for recipient in &recipients {
            let _ = registry.send_current_realm_packet(recipient.registration, bytes.clone());
        }
    }
}

pub fn connected_group_member_txs_like_cpp(
    group: &GroupInfo,
    registry: &PlayerRegistry,
) -> Vec<PlayerRegistration> {
    registry
        .group_presences_in_order(&group.members)
        .into_iter()
        .map(|recipient| recipient.registration)
        .collect()
}

pub fn send_group_packet_bytes_like_cpp(
    registry: &PlayerRegistry,
    bytes: Vec<u8>,
    recipients: &[PlayerRegistration],
) {
    let route_realm = bytes
        .get(0..2)
        .and_then(|head| wow_packet::WorldPacket::from_bytes(head).server_opcode())
        .is_some_and(|op| {
            !matches!(
                op,
                wow_constants::ServerOpcodes::None | wow_constants::ServerOpcodes::Max
            ) && !op.is_instance_connection_like_cpp()
        });
    for recipient in recipients {
        if route_realm {
            let _ = registry.send_current_realm_packet(*recipient, bytes.clone());
        } else {
            let _ = registry.send_current_packet(*recipient, bytes.clone());
        }
    }
}

/// Queue a realm-routed packet on the target's owning session.
///
/// Legacy C++ routes party-control packets through REALM
/// (`Opcodes.cpp:1826-1832`). This path receives only the target command
/// sender, so the target session performs the final realm-socket routing.
pub async fn send_realm_packet_to_player_like_cpp(
    registry: &PlayerRegistry,
    registration: PlayerRegistration,
    recipient: ObjectGuid,
    packet_bytes: Vec<u8>,
) -> bool {
    let command = SessionCommand::SendRealmPacketLikeCpp(SendRealmPacketLikeCppCommand {
        recipient,
        packet_bytes,
    });
    match registry
        .send_current_command_timeout(registration, command, PARTY_REALM_COMMAND_TIMEOUT_LIKE_CPP)
        .await
    {
        Ok(()) => {
            // Test fixtures run a real command dispatcher on another task/thread.
            // Yielding here lets that receiver perform the same session-local
            // routing before packet assertions without adding a wrong-socket
            // production fallback.
            #[cfg(any(test, feature = "test-fixtures"))]
            tokio::task::yield_now().await;
            true
        }
        Err(
            error @ (PlayerDirectorySendError::Disconnected
            | PlayerDirectorySendError::StaleRegistration),
        ) => {
            warn!(recipient = %recipient, ?error, "realm-routed party command target stale or closed");
            false
        }
        Err(PlayerDirectorySendError::Full) => {
            warn!(recipient = %recipient, "timed out queueing realm-routed party packet");
            false
        }
    }
}

/// Queue the actual invite dialog without treating bounded-channel pressure as
/// an offline player.
///
/// C++ `HandlePartyInviteOpcode` stores the `GroupInvite` and then calls
/// `invitedPlayer->SendDirectMessage`; it does not turn a busy socket queue into
/// `ERR_BAD_PLAYER_NAME_S`. Rust therefore waits until the owning session drains
/// capacity or disconnects. Other existing group notifications keep their
/// finite timeout in [`send_realm_packet_to_player_like_cpp`]; this stronger
/// delivery rule is intentionally scoped to the invite state transition.
pub async fn send_realm_party_invite_to_player_like_cpp(
    registry: &PlayerRegistry,
    registration: PlayerRegistration,
    recipient: ObjectGuid,
    packet_bytes: Vec<u8>,
) -> bool {
    let command = SessionCommand::SendRealmPacketLikeCpp(SendRealmPacketLikeCppCommand {
        recipient,
        packet_bytes,
    });
    match registry.send_current_command(registration, command).await {
        Ok(()) => {
            #[cfg(any(test, feature = "test-fixtures"))]
            tokio::task::yield_now().await;
            true
        }
        Err(error) => {
            warn!(recipient = %recipient, ?error, "realm-routed party invite target stale or closed");
            false
        }
    }
}

pub fn role_changed_inform_like_cpp(
    party_index: u8,
    from: ObjectGuid,
    changed_unit: ObjectGuid,
    old_role: u8,
    new_role: u8,
) -> Vec<u8> {
    RoleChangedInform {
        party_index,
        from,
        changed_unit,
        old_role,
        new_role,
    }
    .to_bytes()
}

pub fn role_poll_inform_like_cpp(party_index: i8, from: ObjectGuid) -> Vec<u8> {
    RolePollInform { party_index, from }.to_bytes()
}

pub fn raid_target_update_single_like_cpp(
    party_index: u8,
    symbol: u8,
    target: ObjectGuid,
    changed_by: ObjectGuid,
) -> Vec<u8> {
    SendRaidTargetUpdateSingle {
        party_index,
        target,
        changed_by,
        symbol,
    }
    .to_bytes()
}

pub fn raid_target_update_all_like_cpp(group: &GroupInfo) -> Vec<u8> {
    SendRaidTargetUpdateAll {
        party_index: group.group_category_like_cpp(),
        target_icons: group.target_icon_list_like_cpp(),
    }
    .to_bytes()
}

pub fn raid_markers_changed_like_cpp(group: &GroupInfo) -> Vec<u8> {
    RaidMarkersChanged {
        party_index: group.group_category_like_cpp(),
        active_markers: group.active_raid_markers_mask_like_cpp(),
        raid_markers: group
            .raid_marker_list_like_cpp()
            .into_iter()
            .map(|marker| RaidMarker {
                transport_guid: marker.transport_guid,
                map_id: marker.map_id,
                position: marker.position,
            })
            .collect(),
    }
    .to_bytes()
}

pub async fn queue_visible_gameobjects_or_spellclicks_refresh_like_cpp(
    group: &GroupInfo,
    registry: &PlayerRegistry,
    local_guid: ObjectGuid,
) {
    let recipients: Vec<_> = registry
        .group_presences_in_order(&group.members)
        .into_iter()
        .filter(|member| member.guid != local_guid)
        .collect();

    for member in recipients {
        match registry
            .send_current_command_timeout(
                member.registration,
                SessionCommand::RefreshVisibleGameobjectsOrSpellClicksLikeCpp,
                PARTY_REALM_COMMAND_TIMEOUT_LIKE_CPP,
            )
            .await
        {
            Ok(()) => {}
            Err(error) => warn!(
                member = %member.guid,
                ?error,
                "failed to queue visible gameobject refresh command"
            ),
        }
    }
}
