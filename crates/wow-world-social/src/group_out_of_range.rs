// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Out-of-range group member `SMSG_PARTY_MEMBER_FULL_STATE` updates
//! (`Player.cpp:1128-1133, 23663-23673`, `Group.cpp:929-945`, `PartyPackets.cpp:240, 580`).

use std::collections::HashSet;

use wow_core::{ObjectGuid, Position};
use wow_packet::ServerPacket;
use wow_world_core::session::SessionCore;
use wow_world_core::session::directory::{
    online_who_players_from_core_like_cpp, send_realm_packet_to_guids_from_core_like_cpp,
};

use crate::group_fanout::party_member_full_state_from_player_like_cpp;

/// C++ `Player::m_groupUpdateTimer` interval (`5000 ms`, `Player.cpp:1132`).
pub const GROUP_UPDATE_INTERVAL_MS_LIKE_CPP: u32 = 5_000;
/// Default sight distance (`100.0` yards) for `Group::UpdatePlayerOutOfRange` (`Group.cpp:942`).
pub const DEFAULT_GROUP_OUT_OF_RANGE_SIGHT_DISTANCE_LIKE_CPP: f32 = 100.0;

/// C++ `Player::m_groupUpdateMask` dirty bitmask flags (`Group.h`, `Player.cpp:23665`).
pub const GROUP_UPDATE_FLAG_NONE_LIKE_CPP: u32 = 0x0000_0000;
pub const GROUP_UPDATE_FLAG_STATUS_LIKE_CPP: u32 = 0x0000_0001;
pub const GROUP_UPDATE_FLAG_CUR_HP_LIKE_CPP: u32 = 0x0000_0002;
pub const GROUP_UPDATE_FLAG_MAX_HP_LIKE_CPP: u32 = 0x0000_0004;
pub const GROUP_UPDATE_FLAG_POWER_TYPE_LIKE_CPP: u32 = 0x0000_0008;
pub const GROUP_UPDATE_FLAG_CUR_POWER_LIKE_CPP: u32 = 0x0000_0010;
pub const GROUP_UPDATE_FLAG_MAX_POWER_LIKE_CPP: u32 = 0x0000_0020;
pub const GROUP_UPDATE_FLAG_LEVEL_LIKE_CPP: u32 = 0x0000_0040;
pub const GROUP_UPDATE_FLAG_ZONE_LIKE_CPP: u32 = 0x0000_0080;
pub const GROUP_UPDATE_FLAG_POSITION_LIKE_CPP: u32 = 0x0000_0100;
pub const GROUP_UPDATE_FLAG_AURAS_LIKE_CPP: u32 = 0x0000_0200;
pub const GROUP_UPDATE_FLAG_FULL_LIKE_CPP: u32 = 0x0007_FFFF;

/// C++ `Group::UpdatePlayerOutOfRange` range predicate (`Group.cpp:942`, 2D distance).
#[must_use]
pub fn is_group_member_out_of_range_like_cpp(
    src_map_id: u16,
    src_instance_id: u32,
    src_pos: Position,
    dst_map_id: u16,
    dst_instance_id: u32,
    dst_pos: Position,
    sight_range: f32,
) -> bool {
    if src_map_id != dst_map_id || src_instance_id != dst_instance_id {
        return true;
    }
    let range = sight_range.max(0.0);
    let (dx, dy) = (src_pos.x - dst_pos.x, src_pos.y - dst_pos.y);
    (dx * dx + dy * dy) > range * range
}

/// Advance the 5s out-of-range group update timer (`Player.cpp:1128-1133, 23663-23673`,
/// `Group.cpp:929-945`) and deliver `SMSG_PARTY_MEMBER_FULL_STATE` (`0x2759`) over REALM
/// strictly outside any `MapManager` lock.
pub fn tick_out_of_range_group_member_updates_from_core_like_cpp(
    core: &SessionCore,
    diff_ms: u32,
) -> usize {
    let (Some(self_guid), Some((_, members))) = (
        core.player_guid(),
        core.player_group_owner_access_like_cpp()
            .party_group_for_values_update_like_cpp(),
    ) else {
        return 0;
    };
    if members.len() <= 1 {
        return 0;
    }
    let party_type = core.party_member_party_type_like_cpp();

    let Some((packet, src_map, src_inst, src_pos)) = core
        .with_owned_player_mut_like_cpp(|player| {
            let gs = player.gameplay_state_mut();
            gs.group_update_timer_ms_like_cpp =
                gs.group_update_timer_ms_like_cpp.saturating_add(diff_ms);
            if gs.group_update_timer_ms_like_cpp < GROUP_UPDATE_INTERVAL_MS_LIKE_CPP {
                return None;
            }
            gs.group_update_timer_ms_like_cpp = 0;
            if gs.group_update_mask_like_cpp == GROUP_UPDATE_FLAG_NONE_LIKE_CPP {
                return None;
            }
            gs.group_update_mask_like_cpp = GROUP_UPDATE_FLAG_NONE_LIKE_CPP;

            let world = player.unit().world();
            if !world.object().is_in_world() {
                return None;
            }
            let map = u16::try_from(world.map_id()).unwrap_or(core.player_map_id_like_cpp());
            let pkt = party_member_full_state_from_player_like_cpp(player, party_type);
            Some((pkt, map, world.instance_id(), world.position()))
        })
        .flatten()
    else {
        return 0;
    };

    let peers: HashSet<ObjectGuid> = members.into_iter().filter(|&g| g != self_guid).collect();
    let range = DEFAULT_GROUP_OUT_OF_RANGE_SIGHT_DISTANCE_LIKE_CPP;
    let oor = is_group_member_out_of_range_like_cpp;
    let mut recipients = Vec::new();
    for m in online_who_players_from_core_like_cpp(core) {
        if m.is_in_world
            && peers.contains(&m.guid)
            && oor(
                src_map,
                src_inst,
                src_pos,
                m.map_id,
                m.instance_id,
                m.position,
                range,
            )
        {
            recipients.push(m.guid);
        }
    }
    let ok = !recipients.is_empty()
        && send_realm_packet_to_guids_from_core_like_cpp(core, &recipients, &packet.to_bytes());
    if ok { recipients.len() } else { 0 }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use wow_constants::{DeathState, PhaseFlags, PowerType, ServerOpcodes, UnitPvpFlags};
    use wow_entities::{
        AppliedAuraRef, AuraRef, MapObjectRecord, PetStableInfo, Player, PlayerGroupState,
        VisibleAuraApplicationLikeCpp as VisApp, VisibleAuraEffectAmountLikeCpp as EffAmt,
    };
    use wow_social::group::{GroupInfo, GroupRegistry};
    use wow_world_core::session::directory::{
        PlayerDirectoryIdentityLikeCpp as DirId, PlayerDirectoryPlacementLikeCpp as DirPlace,
        PlayerRegistry, PlayerSessionRegistrationLikeCpp as DirReg,
        detached_session_phase_rail_like_cpp,
    };
    use wow_world_core::session::{
        AFLAG_SCALABLE_LIKE_CPP as SCAL, PLAYER_FLAGS_GHOST_LIKE_CPP as GHOST,
    };

    use super::*;
    use crate::test_host_support::SocialTestHost;

    type Rx = flume::Receiver<Vec<u8>>;

    fn peer(reg: &PlayerRegistry, guid: ObjectGuid, map_id: u16, x: f32) -> Rx {
        let ((tx, rx), (command_tx, _crx)) = (flume::unbounded(), flume::bounded(8));
        let acc = guid.counter() as u32;
        let identity = DirId::new(format!("P{acc}"), acc, 0, 1, 1, 0, 2);
        let position = Position::new(x, 0.0, 0.0, 0.0);
        let placement = DirPlace {
            map_id,
            instance_id: 0,
            position,
            is_in_world: true,
            level: 80,
            is_alive: true,
        };
        let entry = DirReg {
            identity,
            placement,
            active_loot_rolls: Vec::new(),
            realm_send_tx: tx.clone(),
            send_tx: tx,
            command_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Default::default(),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Default::default(),
            visibility_refresh_pending_like_cpp: Default::default(),
        };
        reg.register_or_replace(guid, entry, Default::default());
        rx
    }

    #[test]
    fn party_member_full_state_and_5s_out_of_range_tick_match_cpp() {
        let o = Position::new(10.0, 20.0, 5.0, 0.0);
        let near = Position::new(110.0, 20.0, 500.0, 0.0);
        let far = Position::new(110.5, 20.0, 5.0, 0.0);
        let oor = is_group_member_out_of_range_like_cpp;
        assert!(!oor(0, 0, o, 0, 0, near, 100.0) && oor(0, 0, o, 0, 0, far, 100.0));
        assert!(oor(0, 0, o, 0, 42, o, 100.0) && oor(0, 0, o, 1, 0, o, 100.0));
        let [g_self, g_near, g_far, g_xmap] =
            [1001, 1002, 1003, 1004].map(|i| ObjectGuid::create_player(1, i));
        let pet_guid = ObjectGuid::create_creature_like_cpp(1, 0, 700, 99);
        let mut p = Player::new(Some(1), false);
        p.set_power_index(PowerType::Mana, Some(0));
        p.set_primary_specialization(62);
        p.set_zone_id_like_cpp(1519);
        p.toggle_afk_like_cpp();
        p.toggle_dnd_like_cpp();
        p.set_vehicle_seat_like_cpp(Some(1), Some(42));
        let u = p.unit_mut();
        u.set_level(80);
        u.set_death_state(DeathState::Alive);
        u.set_max_health(20_000);
        u.set_health(15_432);
        u.set_display_power(PowerType::Mana);
        u.set_max_power(PowerType::Mana, 18_000);
        u.set_power(PowerType::Mana, 9_000);
        u.replace_all_pvp_flags_like_cpp(UnitPvpFlags::PVP | UnitPvpFlags::FFA_PVP);
        let w = u.world_mut();
        w.object_mut().create(g_self);
        w.set_map(0, 0).unwrap();
        w.relocate(Position::new(123.7, -45.2, 12.9, 0.0));
        w.phase_shift_mut()
            .add_phase_like_cpp(169, PhaseFlags::NONE, 1);
        let a = &mut u.subsystems_mut().auras;
        a.visible_auras.insert(0, AuraRef::new(1459, g_self));
        a.applied_auras
            .push(AppliedAuraRef::new(1459, g_self, 0, 1));
        let eff = EffAmt {
            effect_index: 0,
            amount: 60,
        };
        a.visible_aura_applications_like_cpp
            .insert(0, VisApp::new(SCAL, vec![eff]));
        let gs = p.gameplay_state_mut();
        gs.pet_guid = Some(pet_guid);
        gs.pet_lifecycle.stable.current_pet_index = Some(0);
        let mut info = PetStableInfo::default();
        (info.name, info.display_id, info.health) = ("Wolf".into(), 777, 4_500);
        gs.pet_lifecycle.stable.active_pets.push(Some(info));
        let full = |pl: &Player| party_member_full_state_from_player_like_cpp(pl, [1, 0]);
        let s = full(&p);
        assert_eq!((s.member_guid, s.status, s.power_type), (g_self, 0x02D3, 0));
        assert_eq!((s.current_health, s.max_health), (15_432, 20_000));
        assert_eq!((s.current_power, s.max_power, s.level), (9_000, 18_000, 80));
        assert_eq!((s.spec_id, s.zone_id, s.vehicle_seat), (62, 1519, 42));
        assert_eq!((s.position_x, s.position_y, s.position_z), (123, -45, 12));
        assert_eq!((s.party_type, s.phases.phases.len()), ([1, 0], 1));
        assert_eq!((s.auras[0].spell_id, s.auras[0].points[0]), (1459, 60.0));
        let pet = s.pet_stats.as_ref().expect("pet");
        assert_eq!((pet.guid, pet.model_id), (pet_guid, 777));
        assert_eq!((pet.current_health, pet.name.as_str()), (4_500, "Wolf"));
        p.unit_mut().set_death_state(DeathState::Corpse);
        assert_ne!(full(&p).status & 4, 0);
        p.set_player_flag(GHOST);
        let ghost = full(&p).status;
        assert_eq!((ghost & 4, ghost & 8), (0, 8));
        p.unit_mut().set_death_state(DeathState::Alive);
        p.unit_mut().world_mut().relocate(Position::ZERO);
        p.unit_mut().world_mut().object_mut().add_to_world();
        p.gameplay_state_mut().group_update_mask_like_cpp = GROUP_UPDATE_FLAG_STATUS_LIKE_CPP;
        let group_reg = Arc::new(GroupRegistry::new());
        let player_reg = Arc::new(PlayerRegistry::new());
        let maps = Arc::new(Mutex::new(wow_map::MapManager::default()));
        player_reg.bind_canonical_map_manager(Arc::clone(&maps));
        let mut group = GroupInfo::new(g_self);
        group.members.extend([g_near, g_far, g_xmap]);
        let gid = group.group_guid;
        group_reg.register_group_like_cpp(gid, group);
        let (mut host, _rx) = SocialTestHost::new();
        host.core.directory.group_registry = Some(group_reg);
        host.core.player_registry = Some(Arc::clone(&player_reg));
        host.core.canonical_map_manager = Some(Arc::clone(&maps));
        host.core.player_guid = Some(g_self);
        let rec = MapObjectRecord::new_player(p).unwrap();
        let mut m = maps.lock().unwrap();
        let world_map = m.create_world_map(0, 0).map_mut();
        world_map.insert_map_object_record(rec).unwrap();
        host.core.player_handle_like_cpp = Some(m.adopt_active_player_like_cpp(g_self).unwrap());
        drop(m);
        let rx_self = peer(&player_reg, g_self, 0, 0.0);
        let rx_near = peer(&player_reg, g_near, 0, 50.0);
        let rx_far = peer(&player_reg, g_far, 0, 150.0);
        let rx_xmap = peer(&player_reg, g_xmap, 1, 0.0);
        let c = &host.core;
        let tick = |ms| tick_out_of_range_group_member_updates_from_core_like_cpp(c, ms);
        assert_eq!(tick(5_000), 0);
        let pg = PlayerGroupState {
            group_guid: ObjectGuid::create_group(gid),
            leader_guid: g_self,
            role_mask: 0,
            subgroup: 0,
        };
        c.with_owned_player_mut_like_cpp(|pl| pl.set_group_like_cpp(Some(pg)));
        assert_eq!([2_000, 2_999, 1, 5_000].map(tick), [0, 0, 2, 0]);
        let cleared = c.with_owned_player_like_cpp(|pl| {
            let g = pl.gameplay_state();
            g.group_update_timer_ms_like_cpp | g.group_update_mask_like_cpp
        });
        assert_eq!(cleared, Some(0));
        assert!(rx_self.try_recv().is_err() && rx_near.try_recv().is_err());
        let op = |rx: &Rx| u16::from_le_bytes(rx.try_recv().unwrap()[..2].try_into().unwrap());
        let full_op = ServerOpcodes::PartyMemberFullState as u16;
        assert_eq!((op(&rx_far), op(&rx_xmap)), (full_op, full_op));
    }
}
