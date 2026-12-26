// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live `BindSight` (`1`) viewpoint runtime (`Player.cpp:25325-25381`) & BG under-map rescue hook.

use crate::player_resurrection::PLAYER_FLAGS_IS_OUT_OF_BOUNDS as OOB_FLAG;
use std::{collections::BTreeSet, sync::OnceLock};
use wow_core::{ObjectGuid, Position};
use wow_data::SpellStore;
use wow_entities::{AuraRef, Creature, Player};
use wow_map::map::PlayerSetViewpointStatusLikeCpp as Vs;
use wow_map::{GridLifecycle, ManagedMapInnerLikeCpp, Map, TerrainGridLoader};
use wow_packet::ServerPacket;
use wow_packet::packets::update::{ActivePlayerDataValuesUpdate, UpdateObject};
use wow_world_core::session::directory::send_online_packet_from_core_like_cpp as send_online;
use wow_world_core::session::{
    SessionCore, SessionHubHostLikeCpp, set_active_player_update_bit_like_cpp as set_bit,
};

pub type BgUnderMapRescueHookLikeCpp = fn(u16, u32, ObjectGuid, f32) -> Option<Position>;
static BG_UNDER_MAP_RESCUE_HOOK: OnceLock<BgUnderMapRescueHookLikeCpp> = OnceLock::new();
const STOP_TYPES: [i32; 3] = [1, 2, 378]; // BIND_SIGHT, MOD_POSSESS, MOD_POSSESS_PET
pub fn install_bg_under_map_rescue_hook_like_cpp(hook: BgUnderMapRescueHookLikeCpp) {
    let _ = BG_UNDER_MAP_RESCUE_HOOK.set(hook);
}
pub fn try_bg_under_map_rescue_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
    orientation: f32,
) -> Option<Position> {
    BG_UNDER_MAP_RESCUE_HOOK.get()?(map_id, instance_id, player_guid, orientation)
}
pub fn initiate_bg_under_map_near_teleport_like_cpp<H: SessionHubHostLikeCpp>(
    host: &mut H,
    destination: Position,
) -> bool {
    let map_id = host.core().player_map_id_like_cpp();
    if !host.hub_mut().update_player_teleport_state_like_cpp(|s| {
        (s.far_destination, s.near_pending) = (None, true);
        (s.near_destination, s.near_destination_zone_area) = (Some((map_id, destination)), None);
    }) {
        return false;
    }
    if let Some(pos) = host.hub_ref().player_position_like_cpp() {
        host.hub_mut().set_fall_information_like_cpp(0, pos.z);
    }
    host.core()
        .with_owned_player_mut_like_cpp(|p| p.remove_player_flags_like_cpp(OOB_FLAG));
    #[cfg(any(test, feature = "test-fixtures"))]
    if let Some(f) = host.test_fixtures_like_cpp() {
        f.movement.player_out_of_bounds_like_cpp = false;
    }
    let Some(sequence_index) = host.hub_mut().next_movement_counter_like_cpp() else {
        return false;
    };
    if let Some(mover_guid) = host.player_guid() {
        host.hub_ref()
            .send_same_map_move_update_teleport_to_visible_set_like_cpp(mover_guid);
        host.send_packet(&wow_packet::packets::movement::MoveTeleport {
            mover_guid,
            position: destination,
            facing: destination.orientation,
            sequence_index,
            preload_world: 0,
            transport_guid: Some(ObjectGuid::EMPTY),
        });
    }
    true
}
pub fn send_farsight_object_values_update_from_core_like_cpp(
    core: &SessionCore,
    player_guid: ObjectGuid,
    farsight_guid: ObjectGuid,
) {
    let mut data = ActivePlayerDataValuesUpdate::default();
    set_bit(&mut data.active_player_data_mask, 0);
    set_bit(&mut data.active_player_data_mask, 26);
    data.farsight_object = farsight_guid;
    let map_id = core.player_map_id_like_cpp();
    let pkt = UpdateObject::full_active_player_values_update(player_guid, map_id, data);
    if core.player_guid() == Some(player_guid) {
        core.send_packet(&pkt);
    } else {
        send_online(core, player_guid, pkt.to_bytes());
    }
}
fn set_vp<T: TerrainGridLoader, L: GridLifecycle>(
    map: &mut Map<T, L>,
    caster: ObjectGuid,
    target: ObjectGuid,
    apply: bool,
) -> bool {
    let (cur_fs, veh) = match map.get_typed_player(caster) {
        Some(p) if caster.is_player() && !target.is_empty() && caster != target => (
            p.active_data().farsight_object,
            p.unit().subsystems().vehicle.vehicle_guid,
        ),
        _ => return false,
    };
    let out = map.apply_player_set_viewpoint_unit_like_cpp(caster, target, apply, veh);
    if out.status == [Vs::Removed, Vs::Applied][usize::from(apply)] {
        return true;
    }
    let exp_fs = if apply { ObjectGuid::EMPTY } else { target };
    if out.status != Vs::TargetNotUnit || !target.is_player() || cur_fs != exp_fs {
        return false;
    }
    let Some(tp) = map.get_typed_player_mut(target) else {
        return false;
    };
    if veh != Some(target) && apply {
        tp.unit_mut().add_player_to_vision_like_cpp(caster);
    } else if veh != Some(target) {
        tp.unit_mut().remove_player_from_vision_like_cpp(caster);
    }
    if let Some(cp) = map.get_typed_player_mut(caster) {
        cp.set_farsight_object_like_cpp(if apply { target } else { ObjectGuid::EMPTY });
    }
    true
}
pub fn apply_bind_sight_viewpoint_on_map_like_cpp<T: TerrainGridLoader, L: GridLifecycle>(
    map: &mut Map<T, L>,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
) -> bool {
    set_vp(map, caster_guid, target_guid, true)
}
pub fn remove_bind_sight_viewpoint_on_map_like_cpp<T: TerrainGridLoader, L: GridLifecycle>(
    map: &mut Map<T, L>,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
) -> bool {
    set_vp(map, caster_guid, target_guid, false)
}
fn on_map(
    core: &SessionCore,
    caster: ObjectGuid,
    fs: ObjectGuid,
    op: impl FnOnce(&mut ManagedMapInnerLikeCpp) -> bool,
) -> bool {
    let mut changed = false;
    if let Some(k) = core.current_canonical_player_map_key_like_cpp()
        && let Some(m) = core.canonical_map_manager.as_ref()
        && let Ok(mut g) = m.lock()
        && let Some(managed) = g.find_map_mut(k.map_id, k.instance_id)
    {
        changed = op(managed.map_mut());
    }
    if changed {
        send_farsight_object_values_update_from_core_like_cpp(core, caster, fs);
    }
    changed
}
pub fn apply_bind_sight_viewpoint_from_core_like_cpp(
    core: &SessionCore,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
) -> bool {
    on_map(core, caster_guid, target_guid, |m| {
        set_vp(m, caster_guid, target_guid, true)
    })
}
pub fn remove_bind_sight_viewpoint_from_core_like_cpp(
    core: &SessionCore,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
) -> bool {
    on_map(core, caster_guid, ObjectGuid::EMPTY, |m| {
        set_vp(m, caster_guid, target_guid, false)
    })
}
pub fn stop_casting_bind_sight_from_core_like_cpp(
    core: &SessionCore,
    player_guid: ObjectGuid,
    spell_store: Option<&SpellStore>,
) -> bool {
    on_map(core, player_guid, ObjectGuid::EMPTY, |m| {
        stop_casting_bind_sight_on_map_like_cpp(m, player_guid, spell_store)
    })
}
fn is_stop_spell(s: &SpellStore, id: i32, diff: u8, mask: u32) -> bool {
    let has = |t: i32| STOP_TYPES.contains(&t);
    let eff = s.effects_for_difficulty_like_cpp(id, diff, None);
    let ok = |i: u32| mask == 0 || (mask & 1_u32.checked_shl(i).unwrap_or(0)) != 0;
    let by_eff = eff.is_some_and(|es| es.iter().any(|e| has(e.effect_aura) && ok(e.effect_index)));
    by_eff || s.get(id).and_then(|i| i.aura_type).is_some_and(has)
}
pub fn stop_casting_bind_sight_on_map_like_cpp<T: TerrainGridLoader, L: GridLifecycle>(
    map: &mut Map<T, L>,
    player_guid: ObjectGuid,
    spell_store: Option<&SpellStore>,
) -> bool {
    let target = map
        .get_typed_player(player_guid)
        .map(|p| p.active_data().farsight_object);
    let Some(target) = target.filter(|g| !g.is_empty()) else {
        return false;
    };
    let unit = if target.is_player() {
        map.get_typed_player_mut(target).map(Player::unit_mut)
    } else if target.is_pet() {
        map.get_typed_pet_mut(target)
            .map(|p| p.creature_mut().unit_mut())
    } else {
        map.get_typed_creature_mut(target).map(Creature::unit_mut)
    };
    if let Some(u) = unit {
        let auras = &mut u.subsystems_mut().auras;
        let mut victims: BTreeSet<(u8, u32)> = STOP_TYPES
            .iter()
            .flat_map(|t| auras.applied_aura_types.get(t).into_iter().flatten())
            .filter_map(|r| (r.caster_guid == player_guid).then_some((r.slot, r.spell_id)))
            .collect();
        if let Some(s) = spell_store {
            for (&sl, a) in auras.runtime_applications_like_cpp() {
                if a.caster_guid == player_guid
                    && is_stop_spell(s, a.spell_id, a.difficulty_id, a.effect_mask)
                {
                    victims.insert((sl, u32::try_from(a.spell_id).unwrap_or(0)));
                }
            }
            for (&sl, r) in &auras.visible_auras {
                if r.caster_guid == player_guid
                    && i32::try_from(r.spell_id).is_ok_and(|id| is_stop_spell(s, id, 0, 0))
                {
                    victims.insert((sl, r.spell_id));
                }
            }
        }
        for (slot, sid) in victims {
            let aref = AuraRef::new(sid, player_guid);
            auras.remove_auras_due_to_spell_like_cpp(sid, player_guid, 0);
            auras.remove_owned_by_aura_ref_like_cpp(aref);
            if auras.visible_auras.get(&slot) == Some(&aref) {
                auras.clear_visible(slot);
            }
            if auras.runtime_application_like_cpp(slot).is_some_and(|a| {
                a.caster_guid == player_guid && u32::try_from(a.spell_id) == Ok(sid)
            }) {
                auras.remove_runtime_application_like_cpp(slot);
            }
        }
    }
    set_vp(map, player_guid, target, false)
}
#[cfg(test)]
#[path = "../unit_tests/bind_sight_runtime_tests.rs"]
mod tests;
