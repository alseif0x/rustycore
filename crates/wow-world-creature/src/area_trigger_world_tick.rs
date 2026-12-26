// Copyright (c) 2026 alseif0x — RustyCore (GPL v3)
//! Canonical `AreaTrigger` runtime tick (`AreaTrigger.cpp:104-1453`, `P2.237`, no nested locks).

use crate::creature_area_aura_tick as caa;
use crate::smart_script_pending_casts::apply_smart_cast_aura_to_unit_state_like_cpp as apply_aura;
use crate::smart_script_pending_casts::next_smart_cast_guid_like_cpp as next_cast;
use crate::trap_world_tick::{unit_mut_on_map as u_mut, unit_ref_on_map as u_ref};
use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::{LazyLock, Mutex};
use wow_constants::ConditionSourceType;
use wow_core::{ObjectGuid, Position};
use wow_data::{ConditionEntriesByTypeStore as CondStore, ConditionId};
use wow_entities::{AreaTrigger, MapObjectRecord, WorldObject};
use wow_map::{Map, map::AreaTriggerUpdateStatusLikeCpp as AtStatus};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraDataInfoLikeCpp as AD, AuraInfoLikeCpp as AI, AuraUpdate};
use wow_world_core::session::{
    FullPlayerConditionContextLikeCpp as CondCtx, SharedCanonicalMapManager,
    directory::PlayerRegistry, evaluate_condition_list_for_player_like_cpp as ev_c,
    global_condition_mgr_store_like_cpp as g_conds,
};

pub const CONDITION_SOURCE_TYPE_AREATRIGGER_LIKE_CPP: u32 = ConditionSourceType::AreaTrigger as u32;
pub const AREATRIGGER_ACTION_CAST_LIKE_CPP: u8 = 0;
pub const AREATRIGGER_ACTION_ADDAURA_LIKE_CPP: u8 = 1;
pub const AREATRIGGER_ACTION_REMOVEAURA_LIKE_CPP: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaTriggerActionSpecLikeCpp {
    pub action_type: u8,
    pub action_param: u32,
    pub target_type: u8,
}

#[derive(Debug, Clone, Default)]
pub struct AreaTriggerRuntimeMetadataLikeCpp {
    pub template_id: u32,
    pub is_custom: bool,
    pub actions: Vec<AreaTriggerActionSpecLikeCpp>,
    pub orbit_radius: f32,
    pub orbit_angle: f32,
    pub orbit_angular_speed_rad_per_sec: f32,
    pub orbit_clockwise: bool,
    pub spline_points: Vec<Position>,
    pub spline_elapsed_ms: u32,
    pub spline_total_ms: u32,
    pub inside_units: HashSet<ObjectGuid>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AreaTriggerTickSummaryLikeCpp {
    pub triggers_ticked: usize,
    pub triggers_expired: usize,
    pub units_entered: usize,
    pub units_exited: usize,
    pub actions_executed: usize,
    pub packets_delivered: usize,
}

type G = ObjectGuid;
type Bcast = caa::AreaAuraBroadcastLikeCpp;
type Meta = AreaTriggerRuntimeMetadataLikeCpp;
type Sum = AreaTriggerTickSummaryLikeCpp;
type Mgr = SharedCanonicalMapManager;
type Reg = PlayerRegistry;
type Dirty = HashSet<(u16, u32)>;
type Ids = (G, G, G, i32);
type Rm = (G, i32, Option<G>);
type In<'a> = ((u16, u32), &'a [G], u32, Option<&'a CondStore>);
type Io<'a> = (&'a mut Dirty, &'a mut Vec<Bcast>, &'a mut Sum);
static AREA_TRIGGER_RUNTIME_META: LazyLock<Mutex<HashMap<G, Meta>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn reset_area_trigger_runtime_for_tests_like_cpp() {
    let _ = AREA_TRIGGER_RUNTIME_META.lock().map(|mut g| g.clear());
}
pub fn register_area_trigger_runtime_metadata_like_cpp(guid: ObjectGuid, meta: Meta) {
    let m = &AREA_TRIGGER_RUNTIME_META;
    let _ = m.lock().map(|mut g| g.insert(guid, meta));
}

pub fn spawn_area_trigger_on_map_like_cpp(
    manager: &SharedCanonicalMapManager,
    map_id: u32,
    instance_id: u32,
    mut trigger: AreaTrigger,
    meta: AreaTriggerRuntimeMetadataLikeCpp,
    dirty_maps: &mut HashSet<(u16, u32)>,
) -> bool {
    let (g, pos) = (trigger.world().guid(), trigger.world().position());
    let ok_w = trigger.world().object().is_in_world()
        || trigger.world_mut().set_map(map_id, instance_id).is_ok();
    if !g.is_area_trigger() || !ok_w {
        return false;
    }
    if trigger.stationary_position() == Position::ZERO {
        trigger.relocate_stationary_position(pos);
    }
    let rec = MapObjectRecord::new_area_trigger(trigger).ok();
    let added = rec.and_then(|r| {
        let mut mg = manager.lock().ok()?;
        let map = mg.find_map_mut(map_id, instance_id)?.map_mut();
        map.add_map_object_record_to_map_like_cpp(r).ok()
    });
    if added.is_some() {
        register_area_trigger_runtime_metadata_like_cpp(g, meta);
        let _ = u16::try_from(map_id).map(|mid| dirty_maps.insert((mid, instance_id)));
    }
    added.is_some()
}

fn step_pos(map: &mut Map, g: G, at: &mut AreaTrigger, m: &mut Meta, dt: u32) {
    let p = if m.orbit_radius > 0.0 && m.orbit_angular_speed_rad_per_sec.abs() > 0.0 {
        let tg = at.data().orbit_path_target;
        let ct = map.map_object(tg).map(WorldObject::position);
        let cc = u_ref(map, at.caster_guid()).map(|u| u.world().position());
        let c = ct.or(cc).unwrap_or_else(|| at.stationary_position());
        let sgn = if m.orbit_clockwise { -1.0 } else { 1.0 };
        m.orbit_angle += sgn * m.orbit_angular_speed_rad_per_sec * f64::from(dt) as f32 * 0.001;
        let (sn, cs) = m.orbit_angle.sin_cos();
        let (x, y) = (c.x + m.orbit_radius * cs, c.y + m.orbit_radius * sn);
        let z = c.z + at.orbit_info().map_or(0.0, |v| v.z_offset);
        let o = (m.orbit_angle + sgn * FRAC_PI_2).rem_euclid(TAU);
        Position::new(x, y, z, o)
    } else if m.spline_points.len() >= 2 && m.spline_total_ms > 0 {
        let (el, tot) = (m.spline_elapsed_ms, m.spline_total_ms);
        m.spline_elapsed_ms = el.saturating_add(dt).min(tot);
        let n = m.spline_points.len() - 1;
        let sc = f64::from(m.spline_elapsed_ms) / f64::from(tot) * f64::from(n as u32);
        let i = (sc as usize).min(n - 1);
        let f = (sc - f64::from(i as u32)).clamp(0.0, 1.0) as f32;
        let (a, b) = (m.spline_points[i], m.spline_points[i + 1]);
        let lp = |u, v| u + (v - u) * f;
        let (x, y, z) = (lp(a.x, b.x), lp(a.y, b.y), lp(a.z, b.z));
        Position::new(x, y, z, a.orientation)
    } else {
        return;
    };
    let r = map.relocate_map_object_like_cpp(g, p);
    if r.is_ok_and(|o| o.relocated) {
        at.world_mut().relocate(p);
    }
}

fn fits(map: &Map, u: G, c: G, st: bool, ty: u8) -> bool {
    let fac = |g| u_ref(map, g).map(|x| x.data().faction_template as u32);
    let pair = fac(c).zip(fac(u));
    st || !matches!(ty, 1 | 2 | 5)
        || (ty == 5 && u == c)
        || pair.is_some_and(|(a, b)| caa::units_are_hostile_like_cpp(a, b, None) == (ty == 2))
}

fn apply(map: &mut Map, mi: (u16, u32), k: Ids, out: &mut Vec<Bcast>) -> Option<()> {
    let ((at, c, tgt, sid), u) = (k, u_mut(map, k.2)?);
    let cid = next_cast(at.realm_id(), mi.0, sid);
    let au = &mut u.subsystems_mut().auras;
    let app = apply_aura(au, c, tgt, cid, sid, 0, 1, -1, true, &[(0, 0, 0, 0)])?;
    let auras = vec![AI {
        slot: app.slot,
        aura_data: Some(AD {
            cast_id: cid,
            spell_id: sid,
            spell_visual_id: 0,
            flags: app.aura_flags,
            active_flags: app.effect_mask,
            cast_level: 1,
            applications: 1,
            caster_guid: c,
            duration_ms: None,
            remaining_ms: None,
            points: app.points,
        }),
    }];
    let pkt = AuraUpdate {
        unit_guid: tgt,
        update_all: false,
        auras,
    };
    out.push(Bcast {
        map_id: mi.0,
        instance_id: mi.1,
        origin: u.world().position(),
        phase: u.world().phase_shift().clone(),
        direct_player: tgt.is_player().then_some(tgt),
        bytes: pkt.to_bytes(),
    });
    Some(())
}

fn rm(map: &mut Map, mi: (u16, u32), k: Rm, out: &mut Vec<Bcast>) -> Option<()> {
    let u = u_ref(map, k.0)?;
    let a = u.subsystems().auras.runtime_applications_like_cpp();
    let mut it = a.values();
    let c =
        k.2.or_else(|| it.find(|x| x.spell_id == k.1).map(|x| x.caster_guid))?;
    let n = out.len();
    caa::strip_target_area_aura_on_map_like_cpp(map, mi.0, mi.1, k.0, k.1, c, None, None, out);
    (out.len() > n).then_some(())
}

fn tick_one(map: &mut Map, g: G, m: &mut Meta, i: In<'_>, io: Io<'_>) -> Option<bool> {
    let ((mi, units, dt, conds), (dirty, out, sum)) = (i, io);
    let mut at = map.with_area_trigger_like_cpp(g, Clone::clone)?;
    let (caster, is_st) = (at.caster_guid(), at.is_static_spawn());
    let eff = if caster.is_empty() { g } else { caster };
    sum.triggers_ticked += 1;
    let exp = match map.update_area_trigger_like_cpp(g, dt).status {
        AtStatus::Updated => false,
        AtStatus::ExpiredRemoveQueued => true,
        _ => return None,
    };
    let mut cur = HashSet::new();
    if !exp {
        step_pos(map, g, &mut at, m, dt);
        let cid = ConditionId::new(m.template_id, i32::from(m.is_custom), 0);
        let src = ConditionSourceType::AreaTrigger;
        let cl = conds.and_then(|s| s.conditions_for_like_cpp(src, cid).map(|c| (s, c)));
        let (ctx, ph) = (CondCtx::default(), at.world().phase_shift());
        let pass = |p| cl.is_none_or(|(s, c)| ev_c(s, c.as_slice(), p, None, None, None, &ctx));
        for &ug in units {
            let ok = u_ref(map, ug).is_some_and(|u| {
                let w = u.world();
                u.is_alive()
                    && w.object().is_in_world()
                    && w.phase_shift().can_see(ph)
                    && at.contains_point_like_cpp(&w.position())
            });
            if ok && (!ug.is_player() || map.get_typed_player(ug).is_none_or(pass)) {
                cur.insert(ug);
            }
        }
    }
    let mut entered: Vec<_> = cur.difference(&m.inside_units).copied().collect();
    let mut exited: Vec<_> = m.inside_units.difference(&cur).copied().collect();
    entered.sort_by_key(ObjectGuid::to_raw_bytes);
    exited.sort_by_key(ObjectGuid::to_raw_bytes);
    sum.units_entered += entered.len();
    sum.units_exited += exited.len();
    for a in &m.actions {
        let Some(sid) = i32::try_from(a.action_param).ok().filter(|&s| s > 0) else {
            continue;
        };
        for &ug in &entered {
            if fits(map, ug, caster, is_st, a.target_type) {
                let r = match a.action_type {
                    0 | 1 => apply(map, mi, (g, eff, ug, sid), out),
                    2 => rm(map, mi, (ug, sid, None), out),
                    _ => None,
                };
                sum.actions_executed += usize::from(r.is_some());
            }
        }
        for &ug in exited.iter().filter(|_| a.action_type == 1) {
            sum.actions_executed += usize::from(rm(map, mi, (ug, sid, Some(eff)), out).is_some());
        }
    }
    if exp {
        if map.remove_from_map_like_cpp(g, true).is_err() {
            let _ = map.remove_map_object(g);
        }
        dirty.insert(mi);
        sum.triggers_expired += 1;
        return Some(false);
    }
    m.inside_units = cur;
    Some(true)
}

pub fn tick_area_triggers_on_maps_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    diff_ms: u32,
    dirty_maps: &mut HashSet<(u16, u32)>,
) -> AreaTriggerTickSummaryLikeCpp {
    tick_with(manager, registry, diff_ms, dirty_maps, None)
}

fn tick_with(mgr: &Mgr, reg: &Reg, dt: u32, dm: &mut Dirty, ov: Option<&CondStore>) -> Sum {
    let store = &AREA_TRIGGER_RUNTIME_META;
    let mut snap = store.lock().map_or_else(|_| HashMap::new(), |g| g.clone());
    if snap.is_empty() {
        return Sum::default();
    }
    let global = ov.is_none().then(g_conds).flatten();
    let conds = ov.or(global.as_deref());
    let recips = reg.creature_text_recipients(|_| None);
    let guids: Vec<_> = snap.keys().copied().collect();
    let (mut sum, mut tx) = (Sum::default(), Vec::new());
    let (mut phases, mut done) = (HashMap::new(), HashMap::new());
    let has_at = |m: &Map| guids.iter().any(|&g| m.get_area_trigger(g).is_some());
    if let Ok(mut mg) = mgr.lock() {
        mg.do_for_all_maps_mut(|mm| {
            if let Ok(map_id) = u16::try_from(mm.map_id())
                && has_at(mm.map())
            {
                let (key, map) = ((map_id, mm.instance_id()), mm.map_mut());
                for r in &recips {
                    let hit = r.is_in_world && (r.map_id, r.instance_id) == key;
                    if hit && let Some(p) = map.get_typed_player(r.guid) {
                        phases.insert(r.guid, p.unit().world().phase_shift().clone());
                    }
                }
                let mut units = map.typed_combat_unit_guids_like_cpp();
                units.extend(map.typed_pet_guids_like_cpp());
                let inp = (key, units.as_slice(), dt, conds);
                for &g in &guids {
                    let io = (&mut *dm, &mut tx, &mut sum);
                    if let Some(a) = snap.get_mut(&g).and_then(|m| tick_one(map, g, m, inp, io)) {
                        done.insert(g, a);
                    }
                }
            }
        });
    }
    if let Ok(mut guard) = store.lock() {
        for (k, alive) in done {
            if let (true, Some(v)) = (alive, snap.remove(&k)) {
                guard.entry(k).and_modify(|s| *s = v);
            } else if !alive {
                guard.remove(&k);
            }
        }
    }
    sum.packets_delivered = caa::deliver_area_aura_broadcasts_like_cpp(&tx, &recips, &phases, reg);
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;
    use wow_constants::{ComparisonType, ConditionType};
    use wow_data::Condition;
    use wow_entities::{AreaTriggerPosition2 as P2, AreaTriggerShapeType as S};
    use wow_world_test_support::map_objects as mo;

    fn mk(id: i64, x: f32, ms: i32, ty: S, d: [f32; 3], c: G) -> (G, AreaTrigger) {
        let g = G::create_area_trigger_like_cpp(1, 0, 500, id);
        let mut at = AreaTrigger::new();
        at.world_mut().object_mut().create(g);
        at.world_mut().relocate(Position::xyz(x, 10., 0.));
        at.set_duration(ms);
        at.set_caster_guid(c);
        let q = [(-2., -2.), (2., -2.), (2., 2.), (-2., 2.)].map(|(vx, vy)| P2 { x: vx, y: vy });
        at.set_shape_info(wow_entities::AreaTriggerShapeInfo {
            shape_type: ty,
            data: [d[0], d[1], d[2], 0., 0., 0., 0., 0.],
            polygon_vertices: (ty == S::Polygon).then(|| q.to_vec()).unwrap_or_default(),
            polygon_vertices_target: Vec::new(),
        });
        (g, at)
    }

    fn meta(tid: u32, acts: &[(u8, u32)], sp: Vec<Position>, orb: f32) -> Meta {
        let f = |&(t, p)| AreaTriggerActionSpecLikeCpp {
            action_type: t,
            action_param: p,
            target_type: 0,
        };
        Meta {
            template_id: tid,
            actions: acts.iter().map(f).collect(),
            orbit_radius: orb,
            orbit_angular_speed_rad_per_sec: if orb > 0. { PI } else { 0. },
            spline_points: sp,
            spline_total_ms: 500,
            ..Meta::default()
        }
    }

    #[test]
    fn shapes_actions_conditions_motion_and_expiry_match_cpp() {
        reset_area_trigger_runtime_for_tests_like_cpp();
        assert_eq!(CONDITION_SOURCE_TYPE_AREATRIGGER_LIKE_CPP, 28);
        let mgr = mo::shared_map_manager();
        let (reg, mut dirty) = (PlayerRegistry::new(), HashSet::new());
        let (p1, p2) = (G::create_player(1, 701), G::create_player(1, 702));
        let c1 = G::create_creature_like_cpp(0, 0, 1001, 703);
        let pt = |x, y| Position::xyz(x, y, 0.);
        mo::add_canonical_test_player_on_map(&mgr, p1, pt(12., 10.), 0, 0);
        mo::add_canonical_test_player_on_map(&mgr, p2, pt(12., 10.), 0, 0);
        mo::add_canonical_test_creature_on_map(&mgr, c1, 1001, pt(50., 10.), 0, 0, 0);
        let set = |g, lv, x, y| {
            let mut l = mgr.lock().unwrap();
            let mp = l.find_map_mut(0, 0).unwrap().map_mut();
            let u = mp.get_typed_player_mut(g).unwrap().unit_mut();
            u.set_level(lv);
            u.world_mut().relocate(pt(x, y));
        };
        let has = |pg, sid| {
            let l = mgr.lock().unwrap();
            let mp = l.find_map(0, 0).unwrap().map();
            let u = mp.get_typed_player(pg).unwrap().unit();
            let au = u.subsystems().auras.runtime_applications_like_cpp();
            au.values().any(|a| a.spell_id == sid)
        };
        set(p1, 20, 12., 10.);
        set(p2, 1, 12., 10.);
        let sp = |at, m, d: &mut Dirty| spawn_area_trigger_on_map_like_cpp(&mgr, 0, 0, at, m, d);
        let (_, at1) = mk(1, 10., -1, S::Sphere, [5., 0., 0.], c1);
        let m1 = meta(9001, &[(1, 44_001), (0, 44_002)], vec![], 0.);
        assert!(sp(at1, m1, &mut dirty) && dirty.remove(&(0, 0)));
        let cs = CondStore::from_conditions_like_cpp([Condition {
            source_type: ConditionSourceType::AreaTrigger,
            source_group: 9001,
            condition_type: ConditionType::Level,
            condition_value1: 10,
            condition_value2: ComparisonType::HighEq as u32,
            ..Condition::default()
        }]);
        let s1 = tick_with(&mgr, &reg, 100, &mut dirty, Some(&cs));
        assert!(s1.units_entered == 1 && has(p1, 44_001) && has(p1, 44_002) && !has(p2, 44_001));
        set(p1, 20, 30., 10.);
        set(p2, 1, 50., 20.);
        let s2 = tick_with(&mgr, &reg, 100, &mut dirty, Some(&cs));
        assert!(s2.units_exited == 1 && !has(p1, 44_001) && has(p1, 44_002));
        let (g_sp, at_sp) = mk(2, 40., 600, S::Box, [2., 2., 4.], G::EMPTY);
        let (g_ob, at_ob) = mk(3, 60., -1, S::Cylinder, [2., 0., 3.], c1);
        let (_, at_pg) = mk(4, 30., -1, S::Polygon, [2., 0., 0.], G::EMPTY);
        let m_sp = meta(0, &[], vec![pt(40., 10.), pt(50., 10.)], 0.);
        assert!(sp(at_sp, m_sp, &mut dirty) && sp(at_ob, meta(0, &[], vec![], 10.), &mut dirty));
        assert!(sp(at_pg, meta(0, &[(2, 44_002)], vec![], 0.), &mut dirty));
        dirty.clear();
        let s3 = tick_area_triggers_on_maps_like_cpp(&mgr, &reg, 500, &mut dirty);
        let pos = |g| {
            let l = mgr.lock().unwrap();
            let mp = l.find_map(0, 0)?.map();
            mp.get_area_trigger(g).map(WorldObject::position)
        };
        let (ps, po) = (pos(g_sp).unwrap(), pos(g_ob).unwrap());
        assert!(s3.units_entered == 3 && !has(p1, 44_002));
        assert!((ps.x - 50.).abs() < 0.05 && (po.y - 20.).abs() < 0.05);
        let s4 = tick_area_triggers_on_maps_like_cpp(&mgr, &reg, 200, &mut dirty);
        assert!(s4.triggers_expired == 1 && s4.units_exited == 2 && dirty.contains(&(0, 0)));
        let m = &AREA_TRIGGER_RUNTIME_META;
        assert!(pos(g_sp).is_none() && !m.lock().unwrap().contains_key(&g_sp));
    }
}
