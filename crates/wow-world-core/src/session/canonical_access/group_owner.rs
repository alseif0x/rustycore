// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical Player group membership queries for difficulty and visibility.

use std::time::Instant;

use crate::session::mailbox::{
    ApplyGroupJoinLikeCppCommand, ApplyGroupRemovalLikeCppCommand, SessionCommand,
};
use crate::session::state::SessionCore;
use wow_constants::UnitFlags;
use wow_constants::movement::MovementFlag;
use wow_core::{ObjectGuid, Position};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, PlayerBattlegroundEntryPointLikeCpp, PlayerGroupState,
    capture_battleground_entry_point_like_cpp,
    resolve_battleground_entry_point_for_return_like_cpp,
};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_social::group::GroupRegistry;
use wow_social::group::{
    GROUP_CATEGORY_INSTANCE_LIKE_CPP, GROUP_TYPE_NONE_LIKE_CPP, GROUP_TYPE_NORMAL_LIKE_CPP,
};
use wow_social::lfg_group::{LfgGroupDungeonSnapshotLikeCpp, LfgGroupMakeOutcomeLikeCpp};

/// C++ `LFG_SPELL_DUNGEON_COOLDOWN` (`71328`) default duration (`15` minutes in ms).
const LFG_DUNGEON_COOLDOWN_DURATION_MS_LIKE_CPP: i32 = 900_000;
/// C++ 3.4.3 `AFLAG_DURATION (0x0004) | AFLAG_NEGATIVE (0x0010)` (`SpellAuraDefines.h:36-38`).
const LFG_DUNGEON_COOLDOWN_AURA_FLAGS_LIKE_CPP: u16 = 0x0014;
/// C++ `UNIT_STATE_JUMPING` (`Unit.h:267`).
const UNIT_STATE_JUMPING_LIKE_CPP: u32 = 0x0004_0000;
/// C++ GM Freeze aura (`LFGMgr.cpp:1428`).
const GM_FREEZE_SPELL_ID_LIKE_CPP: u32 = 9454;

/// Snapshot of canonical `Player` gates checked by C++ `LFGMgr::TeleportPlayer`
/// (`LFGMgr.cpp:1365-1436`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LfgTeleportPlayerGateSnapshotLikeCpp {
    pub is_alive: bool,
    pub is_falling_or_jumping: bool,
    pub in_vehicle: bool,
    pub is_charmed: bool,
    pub has_gm_freeze_aura: bool,
    pub current_map_id: u32,
}

/// Combined gate, return-point, and fellow-member destination preparation
/// returned by [`PlayerGroupOwnerAccessLikeCpp::prepare_lfg_teleport_like_cpp`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LfgTeleportPrepLikeCpp {
    pub gates: LfgTeleportPlayerGateSnapshotLikeCpp,
    pub return_location: Option<PlayerBattlegroundEntryPointLikeCpp>,
    pub captured_entry_point: Option<PlayerBattlegroundEntryPointLikeCpp>,
    pub member_pos_in_dungeon: Option<Position>,
}

fn clear_lfg_cooldown_aura_from_player_like_cpp(
    player: &mut wow_entities::Player,
    player_guid: ObjectGuid,
    spell_id: u32,
) -> Option<Vec<u8>> {
    let auras = &mut player.unit_mut().subsystems_mut().auras;
    let _ = auras.remove_auras_due_to_spell_like_cpp(spell_id, ObjectGuid::EMPTY, 0);
    let slots: Vec<u8> = auras
        .runtime_applications_like_cpp()
        .iter()
        .filter_map(|(&slot, app)| (app.spell_id == spell_id as i32).then_some(slot))
        .collect();
    if slots.is_empty() {
        return None;
    }
    let mut cleared = Vec::with_capacity(slots.len());
    for slot in slots {
        let _ = auras.remove_runtime_application_like_cpp(slot);
        cleared.push(AuraInfoLikeCpp {
            slot,
            aura_data: None,
        });
    }
    Some(
        AuraUpdate {
            unit_guid: player_guid,
            update_all: false,
            auras: cleared,
        }
        .to_bytes(),
    )
}

fn apply_lfg_aura_on_player_like_cpp(
    player: &mut wow_entities::Player,
    player_guid: ObjectGuid,
    spell_id: u32,
    duration_ms: i32,
) -> Option<Vec<u8>> {
    let cast_level = u16::try_from(player.level_like_cpp()).unwrap_or(80);
    let auras = &mut player.unit_mut().subsystems_mut().auras;
    if auras.has_aura_spell_like_cpp(spell_id)
        || auras
            .runtime_applications_like_cpp()
            .values()
            .any(|app| app.spell_id == spell_id as i32)
    {
        return None;
    }
    let slot = (0u8..=254u8)
        .find(|s| !auras.runtime_applications_like_cpp().contains_key(s))
        .unwrap_or(0);
    auras.add_applied(AppliedAuraRef {
        spell_id,
        caster_guid: player_guid,
        slot,
        effect_mask: 0x01,
    });
    auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
        spell_id: spell_id as i32,
        difficulty_id: 0,
        caster_guid: player_guid,
        slot,
        duration_total: duration_ms,
        duration_remaining: duration_ms,
        stack_count: 1,
        aura_flags: u32::from(LFG_DUNGEON_COOLDOWN_AURA_FLAGS_LIKE_CPP),
        effect_mask: 0x01,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    });
    Some(
        AuraUpdate {
            unit_guid: player_guid,
            update_all: false,
            auras: vec![AuraInfoLikeCpp {
                slot,
                aura_data: Some(AuraDataInfoLikeCpp {
                    cast_id: ObjectGuid::EMPTY,
                    spell_id: spell_id as i32,
                    spell_visual_id: 0,
                    flags: LFG_DUNGEON_COOLDOWN_AURA_FLAGS_LIKE_CPP,
                    active_flags: 0x01,
                    caster_guid: player_guid,
                    cast_level,
                    applications: 1,
                    duration_ms: Some(duration_ms),
                    remaining_ms: Some(duration_ms),
                    points: Vec::new(),
                }),
            }],
        }
        .to_bytes(),
    )
}

pub struct PlayerGroupOwnerAccessLikeCpp<'a> {
    core: &'a SessionCore,
}

impl SessionCore {
    pub fn player_group_owner_access_like_cpp(&self) -> PlayerGroupOwnerAccessLikeCpp<'_> {
        PlayerGroupOwnerAccessLikeCpp { core: self }
    }
}

impl PlayerGroupOwnerAccessLikeCpp<'_> {
    /// `None` means the canonical Player did not resolve; `Some(None)` means
    /// it resolved and has no group membership.
    pub fn canonical_group_guid_like_cpp(&self) -> Option<Option<u64>> {
        self.core.with_owned_player_like_cpp(|player| {
            player
                .gameplay_state()
                .group
                .as_ref()
                .map(|group| group.group_guid.counter() as u64)
        })
    }

    /// Return the current Player group identity and authoritative registry
    /// members for update-field visibility. The Player-owned guid is only a
    /// lookup candidate; registry membership decides whether it is current.
    pub fn party_group_for_values_update_like_cpp(&self) -> Option<(u64, Vec<ObjectGuid>)> {
        let player_guid = self.core.player_guid()?;
        let group_guid = self.canonical_group_guid_like_cpp().flatten()?;
        let registry = self.core.group_registry()?;
        authoritative_current_group_members_like_cpp(registry, group_guid, player_guid)
    }

    /// Create or convert the canonical `GroupRegistry` entry for an accepted
    /// LFG proposal (`LFGMgr::MakeNewGroup`, `LFGMgr.cpp:945-1036`).
    /// Callers must drop `GLOBAL_LFG_MANAGER` before invoking this method.
    pub fn make_or_update_lfg_group_like_cpp(
        &self,
        group_guid: u64,
        ordered_members: &[(ObjectGuid, u8)],
        dungeon_difficulty_id: u32,
        actual_dungeon_id: u32,
    ) -> Option<LfgGroupMakeOutcomeLikeCpp> {
        self.core
            .group_registry()?
            .make_or_update_lfg_group_like_cpp(
                group_guid,
                ordered_members,
                dungeon_difficulty_id,
                actual_dungeon_id,
            )
    }

    /// Look up the player's current LFG group metadata (`group_guid`, `dungeon->Entry()`,
    /// `dungeon_finished`, and member list) from canonical `GroupRegistry`
    /// (`LFGMgr::TeleportPlayer`, `LFGMgr.cpp:1366-1370, 1408-1420`; `JoinLfg` `isContinue`,
    /// `LFGMgr.cpp:416-423`).
    pub fn lfg_group_dungeon_entry_for_player_like_cpp(
        &self,
        player_guid: ObjectGuid,
    ) -> Option<LfgGroupDungeonSnapshotLikeCpp> {
        self.core
            .group_registry()?
            .lfg_group_dungeon_entry_for_player_like_cpp(player_guid)
    }

    /// Apply an LFG status aura (e.g. `LFG_SPELL_DUNGEON_DESERTER` `71041` on voluntary
    /// LFG leave, `LFGScripts.cpp:190-191`) on the session's own canonical `Player` and
    /// send `SMSG_AURA_UPDATE` strictly after releasing the `MapManager` lock.
    pub fn apply_lfg_aura_on_owned_player_like_cpp(&self, spell_id: u32, duration_ms: i32) -> bool {
        let Some(player_guid) = self.core.player_guid() else {
            return false;
        };
        let packet = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                apply_lfg_aura_on_player_like_cpp(player, player_guid, spell_id, duration_ms)
            })
            .flatten();
        if let Some(bytes) = packet {
            self.core.send_raw_packet(&bytes);
            true
        } else {
            false
        }
    }

    /// Single brief `MapManager` pass for C++ `LFGMgr::TeleportPlayer`
    /// (`LFGMgr.cpp:1373-1433`): reads canonical gates and return point, locates
    /// any fellow LFG group member already on `dungeon_map_id` when `!from_opcode`,
    /// and when entering a dungeon (gates clear & `current_map_id != dungeon_map_id`)
    /// captures `SetBattlegroundEntryPoint` (if `!IsDungeon()`) and calls
    /// `FinishTaxiFlight` before releasing the `MapManager` lock.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_lfg_teleport_like_cpp(
        &self,
        player_guid: ObjectGuid,
        dungeon_map_id: u32,
        members: &[ObjectGuid],
        teleport_out: bool,
        from_opcode: bool,
        map_store: Option<&wow_data::MapStore>,
    ) -> Option<LfgTeleportPrepLikeCpp> {
        let handle = self.core.player_handle_like_cpp?;
        let manager = self.core.canonical_map_manager.as_ref()?;
        let mut guard = manager.lock().ok()?;
        let mut member_pos_in_dungeon: Option<Position> = None;
        if !teleport_out && !from_opcode && !members.is_empty() {
            guard.do_for_all_maps(|managed| {
                if member_pos_in_dungeon.is_some() || managed.map().map_id() != dungeon_map_id {
                    return;
                }
                for &m_guid in members {
                    if m_guid == player_guid {
                        continue;
                    }
                    if let Some(member) = managed.map().get_typed_player(m_guid) {
                        member_pos_in_dungeon = Some(member.unit().world().position());
                        break;
                    }
                }
            });
        }
        guard.with_player_mut_like_cpp(handle, |player| {
            let unit = player.unit();
            let sub = unit.subsystems();
            let has_gm_freeze_aura = sub
                .auras
                .has_aura_spell_like_cpp(GM_FREEZE_SPELL_ID_LIKE_CPP)
                || sub
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|app| app.spell_id == GM_FREEZE_SPELL_ID_LIKE_CPP as i32);
            let gates = LfgTeleportPlayerGateSnapshotLikeCpp {
                is_alive: unit.is_alive(),
                is_falling_or_jumping: unit
                    .movement_flags_like_cpp()
                    .contains(MovementFlag::FALLING)
                    || unit.has_unit_state(UNIT_STATE_JUMPING_LIKE_CPP),
                in_vehicle: sub.vehicle.vehicle_guid.is_some(),
                is_charmed: sub.control.charmed_guid.is_some(),
                has_gm_freeze_aura,
                current_map_id: unit.world().map_id(),
            };
            let return_location = resolve_battleground_entry_point_for_return_like_cpp(player);
            if teleport_out && gates.current_map_id == dungeon_map_id && return_location.is_some() {
                // C++ `Player::TeleportToBGEntryPoint` (`Player.cpp:1483-1492`):
                // schedule delayed mount and taxi restore before starting teleport.
                player.gameplay_state_mut().delayed_operations |=
                    wow_entities::DELAYED_BG_MOUNT_RESTORE_LIKE_CPP
                        | wow_entities::DELAYED_BG_TAXI_RESTORE_LIKE_CPP;
            } else if !teleport_out
                && gates.is_alive
                && !gates.is_falling_or_jumping
                && !gates.in_vehicle
                && !gates.is_charmed
                && !gates.has_gm_freeze_aura
                && gates.current_map_id != dungeon_map_id
            {
                let (current_is_dungeon, current_is_bg_or_arena) = map_store
                    .and_then(|s| s.get(gates.current_map_id).copied())
                    .map_or((false, false), |entry| {
                        (entry.is_dungeon(), entry.is_battleground_or_arena())
                    });
                // C++ `LFGMgr.cpp:1423-1424`: preserve original open-world return
                // point when chaining directly from one dungeon into another.
                if !current_is_dungeon
                    && let Some(entry_point) = capture_battleground_entry_point_like_cpp(
                        player,
                        current_is_dungeon,
                        current_is_bg_or_arena,
                    )
                {
                    player.gameplay_state_mut().bg_entry_point = Some(entry_point);
                }
                // C++ `LFGMgr.cpp:1426`: `player->FinishTaxiFlight()`.
                if player.gameplay_state().taxi.is_in_flight_like_cpp()
                    || !player
                        .gameplay_state()
                        .taxi
                        .destinations_like_cpp()
                        .is_empty()
                {
                    let taxi_flags = (UnitFlags::REMOVE_CLIENT_CONTROL | UnitFlags::ON_TAXI).bits();
                    player.cleanup_after_taxi_flight_like_cpp(taxi_flags);
                }
            }
            let captured_entry_point = if !teleport_out {
                player.gameplay_state().bg_entry_point
            } else {
                None
            };
            LfgTeleportPrepLikeCpp {
                gates,
                return_location,
                captured_entry_point,
                member_pos_in_dungeon,
            }
        })
    }

    /// Clear `DELAYED_BG_MOUNT_RESTORE | DELAYED_BG_TAXI_RESTORE` if a scheduled
    /// `TeleportToBGEntryPoint` teleport failed before initiating transfer.
    pub fn clear_delayed_bg_restore_operations_like_cpp(&self) {
        let _ = self.core.with_owned_player_mut_like_cpp(|player| {
            player.gameplay_state_mut().delayed_operations &=
                !(wow_entities::DELAYED_BG_MOUNT_RESTORE_LIKE_CPP
                    | wow_entities::DELAYED_BG_TAXI_RESTORE_LIKE_CPP);
        });
    }

    /// Snapshot canonical `Player` gates for C++ `LFGMgr::TeleportPlayer`
    /// (`LFGMgr.cpp:1365-1436`) under a single brief `MapManager` lock.
    pub fn lfg_teleport_player_gate_snapshot_like_cpp(
        &self,
    ) -> Option<LfgTeleportPlayerGateSnapshotLikeCpp> {
        self.core.with_owned_player_like_cpp(|player| {
            let unit = player.unit();
            let sub = unit.subsystems();
            let has_gm_freeze_aura = sub
                .auras
                .has_aura_spell_like_cpp(GM_FREEZE_SPELL_ID_LIKE_CPP)
                || sub
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|app| app.spell_id == GM_FREEZE_SPELL_ID_LIKE_CPP as i32);
            LfgTeleportPlayerGateSnapshotLikeCpp {
                is_alive: unit.is_alive(),
                is_falling_or_jumping: unit
                    .movement_flags_like_cpp()
                    .contains(MovementFlag::FALLING)
                    || unit.has_unit_state(UNIT_STATE_JUMPING_LIKE_CPP),
                in_vehicle: sub.vehicle.vehicle_guid.is_some(),
                is_charmed: sub.control.charmed_guid.is_some(),
                has_gm_freeze_aura,
                current_map_id: unit.world().map_id(),
            }
        })
    }

    /// Synchronize local & remote `PlayerGroupState`, apply `LFG_SPELL_DUNGEON_COOLDOWN`
    /// (`71328`) as both an `AppliedAuraRef` and a visible `AuraApplicationLikeCpp`
    /// with `SMSG_AURA_UPDATE` delivery on online random-queue members, and deliver
    /// `ApplyGroupRemovalLikeCpp` / `ApplyGroupJoinLikeCpp` session commands (`#743`)
    /// strictly outside `GLOBAL_LFG_MANAGER` and with non-nesting locks
    /// (`PlayerRegistry` snapshot -> `MapManager` -> packet & command delivery).
    pub fn sync_lfg_group_and_apply_cooldown_like_cpp(
        &self,
        outcome: &LfgGroupMakeOutcomeLikeCpp,
        random_cooldown_players: &[ObjectGuid],
        teleport_players: &[ObjectGuid],
        lfg_cooldown_spell_id: u32,
    ) {
        let local_player_guid = self.core.player_guid();
        let mut cooldown_targets: Vec<(ObjectGuid, u16, u32)> = Vec::new();
        if let Some(registry) = self.core.player_registry() {
            for &guid in random_cooldown_players {
                if let Some((map_id, instance_id)) = registry.map_key_for_player_like_cpp(guid) {
                    cooldown_targets.push((guid, map_id, instance_id));
                }
            }
        }

        // Single brief `MapManager` pass: update local player's `PlayerGroupState` and
        // apply visible `LFG_SPELL_DUNGEON_COOLDOWN` (`71328`), collecting `AuraUpdate` bytes
        // for emission strictly after the `MapManager` lock drops.
        let local_group_state = local_player_guid.and_then(|pg| {
            let slot = outcome.group.member_slot_like_cpp(pg)?;
            Some(PlayerGroupState {
                group_guid: ObjectGuid::create_group(outcome.group.group_guid),
                leader_guid: outcome.group.leader_guid,
                role_mask: slot.roles,
                subgroup: slot.subgroup,
            })
        });
        let local_needs_cooldown = lfg_cooldown_spell_id != 0
            && local_player_guid.is_some_and(|pg| random_cooldown_players.contains(&pg));
        let mut local_group_synced = false;
        let mut local_cooldown_packet: Option<Vec<u8>> = None;
        let mut remote_cooldown_packets: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
        if let Some(manager) = self.core.canonical_map_manager.as_ref()
            && let Ok(mut guard) = manager.lock()
        {
            let mut local_cooldown_applied = false;
            if let Some(handle) = self.core.player_handle_like_cpp
                && let Some(local_state) = local_group_state
            {
                local_group_synced = guard
                    .with_player_mut_like_cpp(handle, |player| {
                        player.set_group_like_cpp(Some(local_state));
                        if local_needs_cooldown && let Some(pg) = local_player_guid {
                            local_cooldown_packet = apply_lfg_aura_on_player_like_cpp(
                                player,
                                pg,
                                lfg_cooldown_spell_id,
                                LFG_DUNGEON_COOLDOWN_DURATION_MS_LIKE_CPP,
                            );
                            local_cooldown_applied = true;
                        }
                    })
                    .is_some();
            }
            if lfg_cooldown_spell_id != 0 {
                for (guid, map_id, instance_id) in cooldown_targets {
                    if local_cooldown_applied && Some(guid) == local_player_guid {
                        continue;
                    }
                    if let Some(map_entry) = guard.find_map_mut(u32::from(map_id), instance_id)
                        && let Some(player) = map_entry.map_mut().get_typed_player_mut(guid)
                        && let Some(bytes) = apply_lfg_aura_on_player_like_cpp(
                            player,
                            guid,
                            lfg_cooldown_spell_id,
                            LFG_DUNGEON_COOLDOWN_DURATION_MS_LIKE_CPP,
                        )
                    {
                        if Some(guid) == local_player_guid {
                            local_cooldown_packet = Some(bytes);
                        } else {
                            remote_cooldown_packets.push((guid, bytes));
                        }
                    }
                }
            }
        }

        if let Some(bytes) = local_cooldown_packet {
            self.core.send_raw_packet(&bytes);
        }
        if local_group_synced {
            self.core
                .sync_player_registry_party_member_party_type_like_cpp();
        }
        let Some(registry) = self.core.player_registry() else {
            return;
        };
        for (guid, bytes) in remote_cooldown_packets {
            if let Some(addr) = registry.control_address(guid) {
                let _ = registry.try_send_current_packet(addr.registration(), bytes);
            }
        }
        for &(outsider_guid, old_group_guid, old_category) in &outcome.disbanded_previous_outsiders
        {
            if let Some(addr) = registry.control_address(outsider_guid) {
                let _ = registry.deliver_group_state_command_like_cpp(
                    addr.registration(),
                    SessionCommand::ApplyGroupRemovalLikeCpp(ApplyGroupRemovalLikeCppCommand {
                        group_guid: old_group_guid,
                        category: old_category,
                        party_type: GROUP_TYPE_NONE_LIKE_CPP,
                        send_group_destroyed: true,
                        send_group_uninvite: false,
                        refresh_visible_gameobjects_or_spellclicks: false,
                        lfg_teleport_out_dungeon_map_id: None,
                    }),
                );
            } else {
                registry.mark_group_state_reconciliation_like_cpp(outsider_guid);
            }
        }
        for &member_guid in &outcome.group.members {
            if local_group_synced && Some(member_guid) == local_player_guid {
                continue;
            }
            let subgroup = outcome.group.member_group_like_cpp(member_guid);
            if let Some(addr) = registry.control_address(member_guid) {
                let _ = registry.deliver_group_state_command_like_cpp(
                    addr.registration(),
                    SessionCommand::ApplyGroupJoinLikeCpp(ApplyGroupJoinLikeCppCommand {
                        group_guid: outcome.group.group_guid,
                        category: GROUP_CATEGORY_INSTANCE_LIKE_CPP,
                        party_type: GROUP_TYPE_NORMAL_LIKE_CPP,
                        subgroup,
                        refresh_visible_gameobjects_or_spellclicks: false,
                        lfg_teleport_on_join: teleport_players.contains(&member_guid),
                    }),
                );
            } else {
                registry.mark_group_state_reconciliation_like_cpp(member_guid);
            }
        }
    }

    /// Snapshot LFG party members from `PlayerRegistry` (strictly non-nesting:
    /// `DashMap` copy -> drop -> `MapManager` read). Returns `None` when no
    /// `PlayerRegistry` is bound on the session.
    pub fn lfg_member_directory_snapshots_like_cpp(
        &self,
        guids: &[ObjectGuid],
        item_stats_store: Option<&wow_data::ItemStatsStore>,
        map_store: Option<&wow_data::MapStore>,
    ) -> Option<
        Vec<(
            ObjectGuid,
            Option<crate::session::directory::PlayerLfgDirectorySnapshotLikeCpp>,
        )>,
    > {
        Some(
            self.core
                .player_registry()?
                .lfg_member_directory_snapshots_like_cpp(guids, item_stats_store, map_store),
        )
    }

    /// Remove `LFG_SPELL_DUNGEON_COOLDOWN` (`71328`) from the session's own canonical
    /// `Player` and emit `SMSG_AURA_UPDATE` strictly outside `MapManager`
    /// (`LFGScripts.cpp:192-193` on `GROUP_REMOVEMETHOD_KICK_LFG`).
    pub fn clear_lfg_cooldown_aura_on_owned_player_like_cpp(
        &self,
        lfg_cooldown_spell_id: u32,
    ) -> bool {
        if lfg_cooldown_spell_id == 0 {
            return false;
        }
        let Some(player_guid) = self.core.player_guid() else {
            return false;
        };
        let packet_bytes = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                clear_lfg_cooldown_aura_from_player_like_cpp(
                    player,
                    player_guid,
                    lfg_cooldown_spell_id,
                )
            })
            .flatten();
        let Some(bytes) = packet_bytes else {
            return false;
        };
        self.core.send_raw_packet(&bytes);
        true
    }

    /// Remove a vote-kicked member from canonical `GroupRegistry`
    /// (`Group::RemoveMember(victim, GROUP_REMOVEMETHOD_KICK_LFG)`), electing an
    /// online replacement leader when needed strictly outside `GLOBAL_LFG_MANAGER`.
    pub fn remove_member_lfg_kick_like_cpp(
        &self,
        group_guid: u64,
        victim_guid: ObjectGuid,
        member_candidates: &[ObjectGuid],
    ) -> Option<wow_social::lfg_group::LfgKickGroupOutcomeLikeCpp> {
        let connected_members: Vec<ObjectGuid> = member_candidates
            .iter()
            .copied()
            .filter(|&g| {
                g != victim_guid
                    && self
                        .core
                        .player_registry()
                        .is_some_and(|reg| reg.group_presence(g).is_some())
            })
            .collect();
        self.core.group_registry()?.remove_member_lfg_kick_like_cpp(
            group_guid,
            victim_guid,
            &connected_members,
        )
    }

    /// Deliver `ApplyGroupRemovalLikeCppCommand` to `victim_guid` if connected, or mark
    /// offline reconciliation in `PlayerRegistry`.
    pub fn deliver_lfg_kick_removal_command_like_cpp(
        &self,
        victim_guid: ObjectGuid,
        command: ApplyGroupRemovalLikeCppCommand,
    ) {
        if let Some(reg) = self.core.player_registry() {
            if let Some(target) = reg.group_presence(victim_guid) {
                let _ = reg.deliver_group_state_command_like_cpp(
                    target.registration,
                    SessionCommand::ApplyGroupRemovalLikeCpp(command),
                );
            } else {
                reg.mark_group_state_reconciliation_like_cpp(victim_guid);
            }
        }
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn owner_handle_absent_like_cpp(&self) -> bool {
        self.core.player_handle_like_cpp.is_none()
    }
}

fn authoritative_current_group_members_like_cpp(
    registry: &GroupRegistry,
    group_guid: u64,
    player_guid: ObjectGuid,
) -> Option<(u64, Vec<ObjectGuid>)> {
    let group = registry.get(&group_guid)?;
    (group.group_guid == group_guid && group.members.contains(&player_guid))
        .then_some((group_guid, group.members))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_social::group::GroupInfo;

    #[test]
    fn group_membership_requires_current_registry_authority() {
        let registry = GroupRegistry::new();
        let viewer = ObjectGuid::create_player(1, 7101);
        let party_member = ObjectGuid::create_player(1, 7102);
        let unrelated = ObjectGuid::create_player(1, 7103);
        let mut group = GroupInfo::new(viewer);
        group.members.push(party_member);
        let group_guid = group.group_guid;
        registry.register_group_like_cpp(group_guid, group);

        let (active_group_guid, members) =
            authoritative_current_group_members_like_cpp(&registry, group_guid, viewer)
                .expect("current group membership");
        assert_eq!(active_group_guid, group_guid);
        assert!(members.contains(&party_member));
        assert!(!members.contains(&unrelated));

        let stale_viewer = ObjectGuid::create_player(1, 7104);
        assert!(
            authoritative_current_group_members_like_cpp(&registry, group_guid, stale_viewer)
                .is_none()
        );
    }

    #[test]
    fn current_instance_group_is_eligible_for_party_visibility() {
        let registry = GroupRegistry::new();
        let viewer = ObjectGuid::create_player(1, 7201);
        let group = GroupInfo::new(viewer);
        let group_guid = group.group_guid;
        registry.register_group_like_cpp(group_guid, group);
        let mut snapshot = registry.get(&group_guid).unwrap();
        snapshot.group_category = wow_social::group::GROUP_CATEGORY_INSTANCE_LIKE_CPP;
        registry.register_group_like_cpp(group_guid, snapshot);

        let (active_group_guid, members) =
            authoritative_current_group_members_like_cpp(&registry, group_guid, viewer)
                .expect("current instance group membership remains visible");
        assert_eq!(active_group_guid, group_guid);
        assert_eq!(members, vec![viewer]);
    }
}
