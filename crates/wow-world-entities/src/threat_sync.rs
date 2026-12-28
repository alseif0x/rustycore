// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical redirect-threat (`ThreatManager::AddThreat`, `RegisterRedirectThreat`,
//! `UnregisterRedirectThreat`, `ThreatManager.cpp:353-465, 783-856, 896-913`) and
//! threat wire-packet serialization/delivery (`SMSG_HIGHEST_THREAT_UPDATE`,
//! `SMSG_THREAT_UPDATE`, `SMSG_THREAT_REMOVE`, `SMSG_THREAT_CLEAR`).

use wow_core::{ObjectGuid, Position};
use wow_entities::{PendingCombatThreatSyncLikeCpp, PhaseShift, Player, UNIT_MASK_ACCESSORY};
use wow_map::ManagedMapInnerLikeCpp;
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{
    HighestThreatUpdatePkt, ThreatClearPkt, ThreatInfo, ThreatRemovePkt, ThreatUpdatePkt,
};
use wow_world_core::session::SessionCore;
use wow_world_core::session::directory::{
    PendingPhaseFilteredPacketLikeCpp, send_online_packet_from_core_like_cpp,
    send_realm_packet_to_guids_from_core_like_cpp,
};

/// C++ `SPELL_HUNTER_MISDIRECTION` (`spell_hunter.cpp:397`).
pub const SPELL_HUNTER_MISDIRECTION_LIKE_CPP: i32 = 34_477;
/// C++ `SPELL_HUNTER_MISDIRECTION_PROC` (`spell_hunter.cpp:427`).
pub const SPELL_HUNTER_MISDIRECTION_PROC_LIKE_CPP: i32 = 35_079;
/// C++ `SPELL_ROGUE_TRICKS_OF_THE_TRADE` (`spell_rogue.cpp:864`).
pub const SPELL_ROGUE_TRICKS_OF_THE_TRADE_LIKE_CPP: i32 = 57_934;
/// C++ `SPELL_ROGUE_TRICKS_OF_THE_TRADE_PROC` (`spell_rogue.cpp:920`).
pub const SPELL_ROGUE_TRICKS_OF_THE_TRADE_PROC_LIKE_CPP: i32 = 59_628;

/// Register a redirect-threat binding on `caster_guid`'s canonical `CombatSubsystem`
/// (`ThreatManager::RegisterRedirectThreat`, `ThreatManager.cpp:783-787`).
pub fn register_redirect_threat_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    caster_guid: ObjectGuid,
    spell_id: i32,
    target_guid: ObjectGuid,
    pct: u32,
) -> bool {
    if target_guid.is_empty() {
        return false;
    }
    if caster_guid.is_player()
        && let Some(player) = map.get_typed_player_mut(caster_guid)
    {
        player
            .unit_mut()
            .subsystems_mut()
            .combat
            .register_redirect_threat_like_cpp(spell_id, target_guid, pct);
        return true;
    }
    if caster_guid.is_creature_or_vehicle()
        && let Some(creature) = map.get_typed_creature_mut(caster_guid)
    {
        creature
            .unit_mut()
            .subsystems_mut()
            .combat
            .register_redirect_threat_like_cpp(spell_id, target_guid, pct);
        return true;
    }
    false
}

/// Unregister a redirect-threat binding on `caster_guid`'s canonical `CombatSubsystem`
/// (`ThreatManager::UnregisterRedirectThreat`, `ThreatManager.cpp:789-796`).
pub fn unregister_redirect_threat_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    caster_guid: ObjectGuid,
    spell_id: i32,
) -> bool {
    if caster_guid.is_player()
        && let Some(player) = map.get_typed_player_mut(caster_guid)
    {
        player
            .unit_mut()
            .subsystems_mut()
            .combat
            .unregister_redirect_threat_like_cpp(spell_id);
        return true;
    }
    if caster_guid.is_creature_or_vehicle()
        && let Some(creature) = map.get_typed_creature_mut(caster_guid)
    {
        creature
            .unit_mut()
            .subsystems_mut()
            .combat
            .unregister_redirect_threat_like_cpp(spell_id);
        return true;
    }
    false
}

/// C++ `spell_hun_misdirection::OnRemove` (`spell_hunter.cpp:405-439`) and
/// `spell_rog_tricks_of_the_trade_aura::OnRemove` (`spell_rogue.cpp:872-932`):
/// clean up redirect registration when the redirect aura or its proc aura is removed.
pub fn on_player_redirect_aura_removed_like_cpp(player: &mut Player, removed_spell_id: i32) {
    on_unit_redirect_aura_removed_like_cpp(player.unit_mut(), removed_spell_id);
}

/// C++ `spell_hun_misdirection::OnRemove` / `spell_rog_tricks_of_the_trade_aura::OnRemove`
/// (`spell_hunter.cpp:405-439`, `spell_rogue.cpp:872-932`) operating directly on `Unit`.
pub fn on_unit_redirect_aura_removed_like_cpp(
    unit: &mut wow_entities::Unit,
    removed_spell_id: i32,
) {
    let has_aura = |u: &wow_entities::Unit, spell_id: i32| {
        u.subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .any(|a| a.spell_id == spell_id)
    };
    match removed_spell_id {
        SPELL_HUNTER_MISDIRECTION_LIKE_CPP => {
            if !has_aura(unit, SPELL_HUNTER_MISDIRECTION_PROC_LIKE_CPP) {
                unit.subsystems_mut()
                    .combat
                    .unregister_redirect_threat_like_cpp(SPELL_HUNTER_MISDIRECTION_LIKE_CPP);
            }
        }
        SPELL_HUNTER_MISDIRECTION_PROC_LIKE_CPP => {
            unit.subsystems_mut()
                .combat
                .unregister_redirect_threat_like_cpp(SPELL_HUNTER_MISDIRECTION_LIKE_CPP);
        }
        SPELL_ROGUE_TRICKS_OF_THE_TRADE_LIKE_CPP => {
            if !has_aura(unit, SPELL_ROGUE_TRICKS_OF_THE_TRADE_PROC_LIKE_CPP) {
                unit.subsystems_mut()
                    .combat
                    .unregister_redirect_threat_like_cpp(SPELL_ROGUE_TRICKS_OF_THE_TRADE_LIKE_CPP);
            }
        }
        SPELL_ROGUE_TRICKS_OF_THE_TRADE_PROC_LIKE_CPP => {
            unit.subsystems_mut()
                .combat
                .unregister_redirect_threat_like_cpp(SPELL_ROGUE_TRICKS_OF_THE_TRADE_LIKE_CPP);
        }
        _ => {}
    }
}

fn read_unit_vehicle_and_accessory_on_map_like_cpp(
    map: &ManagedMapInnerLikeCpp,
    unit_guid: ObjectGuid,
) -> (Option<ObjectGuid>, bool) {
    if unit_guid.is_player() {
        map.get_typed_player(unit_guid).map_or((None, false), |p| {
            (p.unit().subsystems().vehicle.vehicle_guid, false)
        })
    } else if unit_guid.is_creature_or_vehicle() {
        map.get_typed_creature(unit_guid)
            .map_or((None, false), |c| {
                (
                    c.unit().subsystems().vehicle.vehicle_guid,
                    c.has_unit_type_mask_like_cpp(UNIT_MASK_ACCESSORY),
                )
            })
    } else if unit_guid.is_pet() {
        map.get_typed_pet(unit_guid).map_or((None, false), |p| {
            (
                p.creature().unit().subsystems().vehicle.vehicle_guid,
                p.creature()
                    .has_unit_type_mask_like_cpp(UNIT_MASK_ACCESSORY),
            )
        })
    } else {
        (None, false)
    }
}

fn read_unit_redirect_info_on_map_like_cpp(
    map: &ManagedMapInnerLikeCpp,
    unit_guid: ObjectGuid,
) -> Vec<(ObjectGuid, u32)> {
    if unit_guid.is_player() {
        map.get_typed_player(unit_guid).map_or_else(Vec::new, |p| {
            p.unit()
                .subsystems()
                .combat
                .redirect_info_like_cpp()
                .to_vec()
        })
    } else if unit_guid.is_creature_or_vehicle() {
        map.get_typed_creature(unit_guid)
            .map_or_else(Vec::new, |c| {
                c.unit()
                    .subsystems()
                    .combat
                    .redirect_info_like_cpp()
                    .to_vec()
            })
    } else {
        Vec::new()
    }
}

fn unit_exists_and_alive_on_map_like_cpp(
    map: &ManagedMapInnerLikeCpp,
    unit_guid: ObjectGuid,
) -> bool {
    if unit_guid.is_player() {
        map.get_typed_player(unit_guid)
            .is_some_and(|p| p.unit().is_alive())
    } else if unit_guid.is_creature_or_vehicle() {
        map.get_typed_creature(unit_guid)
            .is_some_and(|c| c.is_alive())
    } else if unit_guid.is_pet() {
        map.get_typed_pet(unit_guid)
            .is_some_and(|p| p.creature().is_alive())
    } else {
        false
    }
}

fn unit_is_player_controlled_on_map_like_cpp(
    map: &ManagedMapInnerLikeCpp,
    unit_guid: ObjectGuid,
) -> bool {
    if unit_guid.is_player() {
        true
    } else if unit_guid.is_creature_or_vehicle() {
        map.get_typed_creature(unit_guid)
            .is_some_and(|c| c.is_charmed_owned_by_player_or_player_like_cpp())
    } else if unit_guid.is_pet() {
        map.get_typed_pet(unit_guid)
            .is_some_and(|p| p.creature().is_charmed_owned_by_player_or_player_like_cpp())
    } else {
        false
    }
}

fn set_unit_in_combat_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    unit_guid: ObjectGuid,
    other_guid: ObjectGuid,
    both_player_controlled: bool,
) {
    if unit_guid.is_player() {
        if let Some(p) = map.get_typed_player_mut(unit_guid) {
            p.unit_mut().subsystems_mut().combat.set_in_combat_with(
                other_guid,
                both_player_controlled,
                false,
            );
        }
    } else if unit_guid.is_creature_or_vehicle() {
        if let Some(c) = map.get_typed_creature_mut(unit_guid) {
            c.unit_mut().subsystems_mut().combat.set_in_combat_with(
                other_guid,
                both_player_controlled,
                false,
            );
        }
    } else if unit_guid.is_pet()
        && let Some(p) = map.get_typed_pet_mut(unit_guid)
    {
        p.creature_mut()
            .unit_mut()
            .subsystems_mut()
            .combat
            .set_in_combat_with(other_guid, both_player_controlled, false);
    }
}

/// C++ `ThreatManager::AddThreat` (`ThreatManager.cpp:353-465`):
/// applies vehicle-base forwarding, redirect-threat splitting (`Misdirection` / `Tricks of the
/// Trade` with anti-recursion `ignore_redirects = true`), reciprocal combat references, and
/// `threatened_by_me` mirroring on the canonical `Map`.
pub fn add_threat_with_redirects_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    owner_guid: ObjectGuid,
    target_guid: ObjectGuid,
    mut amount: f32,
    ignore_redirects: bool,
) -> f32 {
    if owner_guid == target_guid || target_guid.is_empty() || owner_guid.is_empty() {
        return 0.0;
    }

    // 1. Vehicle-base forwarding (`ThreatManager.cpp:365-371`):
    //    while riding a vehicle, threat goes to the vehicle rather than the passenger.
    let (vehicle_guid, is_accessory) =
        read_unit_vehicle_and_accessory_on_map_like_cpp(map, target_guid);
    if let Some(veh_guid) = vehicle_guid
        && veh_guid != target_guid
        && veh_guid != owner_guid
        && unit_exists_and_alive_on_map_like_cpp(map, veh_guid)
    {
        add_threat_with_redirects_on_map_like_cpp(
            map,
            owner_guid,
            veh_guid,
            amount,
            ignore_redirects,
        );
        if is_accessory {
            return 0.0;
        }
        amount = 0.0;
    }

    let Some((owner_can_have_threat_list, owner_alive, owner_player_controlled)) =
        map.get_typed_creature(owner_guid).map(|c| {
            (
                c.unit().subsystems().combat.owner_can_have_threat_list,
                c.is_alive(),
                c.is_charmed_owned_by_player_or_player_like_cpp(),
            )
        })
    else {
        return 0.0;
    };
    if !owner_alive {
        return 0.0;
    }

    let target_player_controlled = unit_is_player_controlled_on_map_like_cpp(map, target_guid);
    let both_player_controlled = owner_player_controlled && target_player_controlled;

    // 2. Non-threat-list owners still establish combat with target and its redirect targets
    //    (`ThreatManager.cpp:384-395`).
    if !owner_can_have_threat_list {
        set_unit_in_combat_on_map_like_cpp(map, owner_guid, target_guid, both_player_controlled);
        set_unit_in_combat_on_map_like_cpp(map, target_guid, owner_guid, both_player_controlled);
        let redirs = read_unit_redirect_info_on_map_like_cpp(map, target_guid);
        for (redir_guid, _) in redirs {
            if redir_guid != owner_guid && unit_exists_and_alive_on_map_like_cpp(map, redir_guid) {
                let both_pc = owner_player_controlled
                    && unit_is_player_controlled_on_map_like_cpp(map, redir_guid);
                set_unit_in_combat_on_map_like_cpp(map, owner_guid, redir_guid, both_pc);
                set_unit_in_combat_on_map_like_cpp(map, redir_guid, owner_guid, both_pc);
            }
        }
        return 0.0;
    }

    // 3. Redirect-threat split (`ThreatManager.cpp:402-427`) with `ignore_redirects = true`
    //    anti-recursion guard.
    if !ignore_redirects && amount > 0.0 {
        let redirs = read_unit_redirect_info_on_map_like_cpp(map, target_guid);
        if !redirs.is_empty() {
            let orig_amount = amount;
            for (redir_guid, pct) in redirs {
                if redir_guid == owner_guid || redir_guid == target_guid {
                    continue;
                }
                if unit_exists_and_alive_on_map_like_cpp(map, redir_guid) {
                    let redirected = orig_amount * (pct as f32) / 100.0;
                    add_threat_with_redirects_on_map_like_cpp(
                        map, owner_guid, redir_guid, redirected, true,
                    );
                    amount = (amount - redirected).max(0.0);
                }
            }
        }
    }

    // 4. Ensure reciprocal combat refs and add remaining threat (`ThreatManager.cpp:429-465`).
    set_unit_in_combat_on_map_like_cpp(map, owner_guid, target_guid, both_player_controlled);
    set_unit_in_combat_on_map_like_cpp(map, target_guid, owner_guid, both_player_controlled);

    let (threat_value, threat_ref) = {
        let Some(owner) = map.get_typed_creature_mut(owner_guid) else {
            return 0.0;
        };
        if !owner.is_in_combat() {
            owner.engage_with_target_like_cpp(target_guid);
        }
        let combat = &mut owner.unit_mut().subsystems_mut().combat;
        let val = combat.add_threat(target_guid, amount);
        let r = combat.threat_ref(target_guid).copied();
        (val, r)
    };

    if let Some(threat_ref) = threat_ref {
        if target_guid.is_player() {
            if let Some(p) = map.get_typed_player_mut(target_guid) {
                p.unit_mut()
                    .subsystems_mut()
                    .combat
                    .put_threatened_by_me_ref(owner_guid, threat_ref);
            }
        } else if target_guid.is_creature_or_vehicle() {
            if let Some(c) = map.get_typed_creature_mut(target_guid) {
                c.unit_mut()
                    .subsystems_mut()
                    .combat
                    .put_threatened_by_me_ref(owner_guid, threat_ref);
            }
        } else if target_guid.is_pet()
            && let Some(p) = map.get_typed_pet_mut(target_guid)
        {
            p.creature_mut()
                .unit_mut()
                .subsystems_mut()
                .combat
                .put_threatened_by_me_ref(owner_guid, threat_ref);
        }
    }

    threat_value
}

/// One pre-serialized creature threat broadcast ready to deliver outside `MapManager` locks.
pub type PendingCreatureThreatPacketLikeCpp = PendingPhaseFilteredPacketLikeCpp;

/// Convert one creature's drained [`PendingCombatThreatSyncLikeCpp`] into wire packets
/// matching `ThreatManager::SendThreatListToClients` / `SendRemoveToClients` /
/// `SendClearAllThreatToClients` (`ThreatManager.cpp:811-856`).
#[allow(clippy::too_many_arguments)]
pub fn serialize_pending_threat_sync_packets_like_cpp(
    creature_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    origin: Position,
    visibility_range: f32,
    phase: &PhaseShift,
    sync: PendingCombatThreatSyncLikeCpp,
    out: &mut Vec<PendingCreatureThreatPacketLikeCpp>,
) {
    if sync.threat_clear {
        out.push(PendingCreatureThreatPacketLikeCpp {
            map_id,
            instance_id,
            origin,
            visibility_range,
            phase: phase.clone(),
            realm_connection: true,
            bytes: ThreatClearPkt {
                unit_guid: creature_guid,
            }
            .to_bytes(),
        });
        return;
    }

    for about_guid in sync.threat_removes {
        out.push(PendingCreatureThreatPacketLikeCpp {
            map_id,
            instance_id,
            origin,
            visibility_range,
            phase: phase.clone(),
            realm_connection: false,
            bytes: ThreatRemovePkt {
                unit_guid: creature_guid,
                about_guid,
            }
            .to_bytes(),
        });
    }

    if let Some((highest_threat_guid, entries)) = sync.highest_threat_update {
        let threat_list = entries
            .into_iter()
            .map(|(g, t)| ThreatInfo::from_threat_f32_like_cpp(g, t))
            .collect();
        out.push(PendingCreatureThreatPacketLikeCpp {
            map_id,
            instance_id,
            origin,
            visibility_range,
            phase: phase.clone(),
            realm_connection: false,
            bytes: HighestThreatUpdatePkt {
                unit_guid: creature_guid,
                highest_threat_guid,
                threat_list,
            }
            .to_bytes(),
        });
    } else if let Some(entries) = sync.threat_update {
        let threat_list = entries
            .into_iter()
            .map(|(g, t)| ThreatInfo::from_threat_f32_like_cpp(g, t))
            .collect();
        out.push(PendingCreatureThreatPacketLikeCpp {
            map_id,
            instance_id,
            origin,
            visibility_range,
            phase: phase.clone(),
            realm_connection: false,
            bytes: ThreatUpdatePkt {
                unit_guid: creature_guid,
                threat_list,
            }
            .to_bytes(),
        });
    }
}

/// Drain and deliver immediate pending threat wire packets (`ThreatClear`, `ThreatRemove`,
/// `HighestThreatUpdate`) for `creature_guids` from a session path, holding `MapManager`
/// only for snapshot/drain and delivering strictly outside the lock.
pub fn flush_creatures_pending_threat_packets_from_core_like_cpp(
    core: &SessionCore,
    creature_guids: &[ObjectGuid],
) -> usize {
    if creature_guids.is_empty() {
        return 0;
    }
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return 0;
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return 0;
    };
    let map_id_u16 = map_key.map_id as u16;

    let deliveries: Vec<(bool, Vec<ObjectGuid>, Vec<u8>)> = {
        let Ok(mut guard) = manager.lock() else {
            return 0;
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return 0;
        };
        let map = managed.map_mut();
        let viewers: Vec<(ObjectGuid, Position, PhaseShift)> = map
            .typed_combat_unit_guids_like_cpp()
            .into_iter()
            .filter(|g| g.is_player())
            .filter_map(|guid| {
                let p = map.get_typed_player(guid)?;
                let world = p.unit().world();
                world
                    .object()
                    .is_in_world()
                    .then(|| (guid, world.position(), world.phase_shift().clone()))
            })
            .collect();
        let mut packets = Vec::new();
        for &creature_guid in creature_guids {
            let Some(creature) = map.get_typed_creature_mut(creature_guid) else {
                continue;
            };
            let origin = creature.position();
            let range = creature.visibility_range_like_cpp();
            let phase = creature.phase_shift().clone();
            let sync = creature
                .unit_mut()
                .subsystems_mut()
                .combat
                .take_pending_threat_broadcasts_like_cpp(0, false);
            if !sync.is_empty() {
                serialize_pending_threat_sync_packets_like_cpp(
                    creature_guid,
                    map_id_u16,
                    map_key.instance_id,
                    origin,
                    range,
                    &phase,
                    sync,
                    &mut packets,
                );
            }
        }
        packets
            .into_iter()
            .filter_map(|pkt| {
                let range = pkt.visibility_range.max(1.0);
                let range_sq = range * range;
                let guids: Vec<ObjectGuid> = viewers
                    .iter()
                    .filter(|(_, pos, vp)| {
                        let dx = pos.x - pkt.origin.x;
                        let dy = pos.y - pkt.origin.y;
                        dx * dx + dy * dy <= range_sq && vp.can_see(&pkt.phase)
                    })
                    .map(|(g, _, _)| *g)
                    .collect();
                (!guids.is_empty()).then_some((pkt.realm_connection, guids, pkt.bytes))
            })
            .collect()
    };

    let mut delivered = 0usize;
    for (realm_connection, guids, bytes) in deliveries {
        if realm_connection {
            if send_realm_packet_to_guids_from_core_like_cpp(core, &guids, &bytes) {
                delivered += guids.len();
            }
        } else {
            for guid in guids {
                if send_online_packet_from_core_like_cpp(core, guid, bytes.clone()) {
                    delivered += 1;
                }
            }
        }
    }
    delivered
}

/// Apply a positive/zero threat delta from `target_guid` onto `creature_guid` through
/// canonical C++ `ThreatManager::AddThreat` (vehicle-base forwarding, redirect-threat split,
/// reciprocal combat refs, `threatened_by_me`), optional detaunt/temp_mod sync, and flush
/// any immediate `SMSG_HIGHEST_THREAT_UPDATE` strictly outside the `MapManager` lock.
#[allow(clippy::too_many_arguments)]
pub fn apply_creature_threat_delta_with_redirects_from_core_like_cpp(
    core: &SessionCore,
    creature_guid: ObjectGuid,
    target_guid: ObjectGuid,
    amount: f32,
    ignore_redirects: bool,
    detaunted_by_target: bool,
    total_threat_mod: i32,
) -> Option<f32> {
    let (map_id, instance_id) = core
        .current_canonical_player_map_key_like_cpp()
        .map(|k| (k.map_id, k.instance_id))
        .unwrap_or_else(|| {
            let (m, i) = core.current_runtime_map_key_like_cpp();
            (u32::from(m), i)
        });
    let manager = core.canonical_map_manager.as_ref().cloned()?;
    let value = {
        let Ok(mut guard) = manager.lock() else {
            return None;
        };
        let managed = guard.find_map_mut(map_id, instance_id)?;
        let map = managed.map_mut();
        let val = add_threat_with_redirects_on_map_like_cpp(
            map,
            creature_guid,
            target_guid,
            amount,
            ignore_redirects,
        );
        if let Some(creature) = map.get_typed_creature_mut(creature_guid) {
            if detaunted_by_target {
                let _ = creature
                    .unit_mut()
                    .subsystems_mut()
                    .combat
                    .set_threat_taunt_state(target_guid, wow_entities::ThreatTauntState::Detaunt);
            }
            if total_threat_mod != 0 {
                let _ = creature
                    .unit_mut()
                    .subsystems_mut()
                    .combat
                    .set_threat_temp_modifier(target_guid, total_threat_mod);
            }
        }
        val
    };
    let _ = flush_creatures_pending_threat_packets_from_core_like_cpp(core, &[creature_guid]);
    Some(value)
}
