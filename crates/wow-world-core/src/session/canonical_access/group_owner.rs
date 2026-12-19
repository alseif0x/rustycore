// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical Player group membership queries for difficulty and visibility.

use crate::session::mailbox::{
    ApplyGroupJoinLikeCppCommand, ApplyGroupRemovalLikeCppCommand, SessionCommand,
};
use crate::session::state::SessionCore;
use wow_core::ObjectGuid;
use wow_entities::{AppliedAuraRef, PlayerGroupState};
use wow_social::group::GroupRegistry;
use wow_social::group::{
    GROUP_CATEGORY_INSTANCE_LIKE_CPP, GROUP_TYPE_NONE_LIKE_CPP, GROUP_TYPE_NORMAL_LIKE_CPP,
};
use wow_social::lfg_group::LfgGroupMakeOutcomeLikeCpp;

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

    /// Synchronize local & remote `PlayerGroupState`, apply `LFG_SPELL_DUNGEON_COOLDOWN`
    /// (`71328`) as an `AppliedAuraRef` on online random-queue members, and deliver
    /// `ApplyGroupRemovalLikeCpp` / `ApplyGroupJoinLikeCpp` session commands (`#743`)
    /// strictly outside `GLOBAL_LFG_MANAGER` and with non-nesting locks
    /// (`PlayerRegistry` snapshot -> `MapManager` -> `PlayerRegistry` command delivery).
    pub fn sync_lfg_group_and_apply_cooldown_like_cpp(
        &self,
        outcome: &LfgGroupMakeOutcomeLikeCpp,
        random_cooldown_players: &[ObjectGuid],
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
        // apply `LFG_SPELL_DUNGEON_COOLDOWN` (`AppliedAuraRef`, matching `lfg_rewards.rs` clear).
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
                        if local_needs_cooldown
                            && let Some(pg) = local_player_guid
                        {
                            let auras = &mut player.unit_mut().subsystems_mut().auras;
                            if !auras.has_aura_spell_like_cpp(lfg_cooldown_spell_id) {
                                auras.add_applied(AppliedAuraRef {
                                    spell_id: lfg_cooldown_spell_id,
                                    caster_guid: pg,
                                    slot: 0,
                                    effect_mask: 0x01,
                                });
                            }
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
                    {
                        let auras = &mut player.unit_mut().subsystems_mut().auras;
                        if !auras.has_aura_spell_like_cpp(lfg_cooldown_spell_id) {
                            auras.add_applied(AppliedAuraRef {
                                spell_id: lfg_cooldown_spell_id,
                                caster_guid: guid,
                                slot: 0,
                                effect_mask: 0x01,
                            });
                        }
                    }
                }
            }
        }

        if local_group_synced {
            self.core
                .sync_player_registry_party_member_party_type_like_cpp();
        }
        let Some(registry) = self.core.player_registry() else {
            return;
        };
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
                    }),
                );
            } else {
                registry.mark_group_state_reconciliation_like_cpp(member_guid);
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
