// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live `OutdoorPvP` capture-point (`42`) & 3.4.3 `ControlZone` (`29`) engine. Never nests locks.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use wow_constants::Team;
use wow_core::{ObjectGuid, Position};
use wow_entities::{GAMEOBJECT_TYPE_CAPTURE_POINT, GameObject, Player};
use wow_packet::{ServerPacket, packets::misc::UpdateWorldState};
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{SharedCanonicalMapManager, player_team_for_race_cpp};

use crate::area_spirit_healer::AreaSpiritHealerDeliveryLikeCpp;
use crate::bg_match_tracker::BgTeamLikeCpp::{self, Alliance as A, Horde as H};
use crate::outdoor_pvp::{HpTowerLikeCpp as Hp, TfTowerLikeCpp as Tf, ZmBeaconLikeCpp as Zm};
use crate::outdoor_pvp_runtime::with_global_outdoor_pvp_mut_like_cpp;
use crate::wintergrasp::WgWorkshopLikeCpp as Wg;

/// C++ 3.4.3 `GAMEOBJECT_TYPE_CONTROL_ZONE` (`SharedDefines.h:2856`).
pub const GAMEOBJECT_TYPE_CONTROL_ZONE_LIKE_CPP: u32 = 29;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapturePointStateLikeCpp {
    Neutral,
    AllianceProgress,
    Alliance,
    HordeProgress,
    Horde,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapturePointTargetLikeCpp {
    HellfireTower(Hp),
    ZangarmarshBeacon(Zm),
    TerokkarTower(Tf),
    NagrandHalaa,
    WintergraspWorkshop(Wg),
    WorldStateOnly {
        world_state_slider: i32,
        world_state_neutral: i32,
        world_state_alliance: i32,
        world_state_horde: i32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CapturePointBindingLikeCpp {
    pub target: CapturePointTargetLikeCpp,
    pub is_control_zone: bool,
    pub radius: f32,
    pub max_superiority: i32,
    pub neutral_percent: f32,
    pub rate_per_sec: f32,
    pub zone_id: u32,
}

impl CapturePointBindingLikeCpp {
    pub const fn new_like_cpp(target: T, is_control_zone: bool, zone_id: u32) -> Self {
        Self {
            target,
            is_control_zone,
            radius: 30.0,
            max_superiority: 5,
            neutral_percent: 40.0,
            rate_per_sec: if is_control_zone { 5.0 } else { 10.0 },
            zone_id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CapturePointRuntimeStateLikeCpp {
    pub binding: CapturePointBindingLikeCpp,
    pub value: f32,
    pub state: CapturePointStateLikeCpp,
    pub owner: Option<BgTeamLikeCpp>,
    pub last_slider_ui_value: i32,
}

type T = CapturePointTargetLikeCpp;
type Cs = CapturePointStateLikeCpp;
type B = CapturePointBindingLikeCpp;
type Rt = CapturePointRuntimeStateLikeCpp;

static CAPTURE_POINT_STATES: LazyLock<Mutex<HashMap<ObjectGuid, Rt>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const OPVP_ZONES: [u32; 21] = [
    1377, 3428, 3429, 3483, 3518, 3519, 3521, 3562, 3563, 3607, 3713, 3714, 3715, 3716, 3717, 3789,
    3790, 3791, 3792, 3836, 4197,
];

const fn ws_only(s: i32, n: i32, a: i32, h: i32) -> T {
    T::WorldStateOnly {
        world_state_slider: s,
        world_state_neutral: n,
        world_state_alliance: a,
        world_state_horde: h,
    }
}

const fn nz(a: u32, b: u32) -> u32 {
    if a == 0 { b } else { a }
}

fn new_rt(binding: B) -> Rt {
    Rt {
        binding,
        value: [0.0, 50.0][usize::from(binding.is_control_zone)],
        state: Cs::Neutral,
        owner: None,
        last_slider_ui_value: 50,
    }
}

pub fn reset_capture_point_runtime_for_tests_like_cpp() {
    let _ = CAPTURE_POINT_STATES.lock().map(|mut s| s.clear());
}

pub fn register_capture_point_binding_like_cpp(go_guid: ObjectGuid, binding: B) {
    let rt = new_rt(binding);
    let _ = CAPTURE_POINT_STATES
        .lock()
        .map(|mut s| s.insert(go_guid, rt));
}

pub fn capture_point_state_snapshot_like_cpp(go_guid: ObjectGuid) -> Option<Rt> {
    CAPTURE_POINT_STATES.lock().ok()?.get(&go_guid).copied()
}

fn infer_binding(go: &GameObject) -> Option<B> {
    let is_cz = match u32::try_from(go.data().type_id).ok()? {
        GAMEOBJECT_TYPE_CONTROL_ZONE_LIKE_CPP => true,
        GAMEOBJECT_TYPE_CAPTURE_POINT => false,
        _ => return None,
    };
    let e = go.world().object().entry();
    let hp = [Hp::Stadium, Hp::Overlook, Hp::BrokenHill];
    let tf = [Tf::North, Tf::NorthEast, Tf::SouthEast, Tf::South];
    let (t, dz) = match e {
        182_173..=182_175 => (T::HellfireTower(hp[(e - 182_173) as usize]), 3483),
        182_522 => (T::ZangarmarshBeacon(Zm::West), 3521),
        182_523 => (T::ZangarmarshBeacon(Zm::East), 3521),
        183_104 => (T::TerokkarTower(Tf::NorthWest), 3519),
        183_411..=183_414 => (T::TerokkarTower(tf[(e - 183_411) as usize]), 3519),
        182_210 => (T::NagrandHalaa, 3518),
        190_475 => (T::WintergraspWorkshop(Wg::SunkenRingNe), 4197),
        190_487 => (T::WintergraspWorkshop(Wg::BrokenTempleNw), 4197),
        194_959 => (T::WintergraspWorkshop(Wg::EastsparkSe), 4197),
        194_962 => (T::WintergraspWorkshop(Wg::WestsparkSw), 4197),
        _ => (ws_only(0, 0, 0, 0), 0),
    };
    Some(B::new_like_cpp(t, is_cz, nz(go.world().zone_id(), dz)))
}

fn target_ws(t: T) -> [i32; 5] {
    const WS: [i32; 30] = [
        2485, 2483, 2484, 2482, 2480, 2481, 2472, 2471, 2470, 2560, 2558, 2559, 2557, 2555, 2556,
        2681, 2683, 2682, 2686, 2684, 2685, 2690, 2688, 2689, 2696, 2694, 2695, 2693, 2691, 2692,
    ];
    let tri = |o: usize| [0, WS[o], WS[o + 1], WS[o + 2], 0];
    match t {
        T::HellfireTower(x) => tri(x as usize * 3),
        T::ZangarmarshBeacon(x) => tri(9 + x as usize * 3),
        T::TerokkarTower(x) => tri(15 + x as usize * 3),
        T::NagrandHalaa => [0, 2671, 2673, 2672, 0],
        T::WintergraspWorkshop(w) => [0, 0, 0, 0, [3698, 3699, 3701, 3700, 3703, 3702][w as usize]],
        T::WorldStateOnly {
            world_state_slider: s,
            world_state_neutral: n,
            world_state_alliance: a,
            world_state_horde: h,
        } => [s, n, a, h, 0],
    }
}

fn eligible_player(p: &Player) -> Option<(Position, BgTeamLikeCpp, u32, bool)> {
    let (u, gs) = (p.unit(), p.gameplay_state());
    let au = &u.subsystems().auras;
    let alive = u.is_alive() && u.world().object().is_in_world() && !p.is_game_master_like_cpp();
    let mobile = u.data().mount_display_id == 0 && !gs.taxi.is_in_flight_like_cpp();
    let vis = (u.vis_flags_like_cpp() & 0x03) == 0 && !au.has_aura_type_like_cpp(16);
    let ok = alive && mobile && vis && !au.has_aura_type_like_cpp(18);
    let tm = match (ok, player_team_for_race_cpp(u.data().race)) {
        (true, Team::Alliance) => A,
        (true, Team::Horde) => H,
        _ => return None,
    };
    let pz = nz(gs.world_local.zone_id_like_cpp(), u.world().zone_id());
    Some((u.world().position(), tm, pz, u.is_pvp_like_cpp()))
}

fn step_state(st: &mut Rt, net: i32, diff_ms: u32) -> (bool, bool) {
    let lim = st.binding.max_superiority.max(1);
    let net = net.clamp(-lim, lim);
    if net == 0 {
        return (false, false);
    }
    let np = st.binding.neutral_percent.clamp(0.0, 100.0);
    let k = usize::from(st.binding.is_control_zone);
    let (lo, ma, mh) = [(-100.0, np, -np), (0.0, 50.0 + np * 0.5, 50.0 - np * 0.5)][k];
    let d = f64::from(net) * (f64::from(diff_ms) / 1000.0) * f64::from(st.binding.rate_per_sec);
    st.value = (f64::from(st.value) + d).clamp(f64::from(lo), 100.0) as f32;
    let pct = (st.value - lo) * 100.0 / (100.0 - lo);
    let ui = pct.round().clamp(0.0, 100.0) as i32;
    let (ui_chg, prev) = (ui != st.last_slider_ui_value, st.owner);
    st.last_slider_ui_value = ui;
    (st.state, st.owner) = match st.value {
        v if v >= 100.0 => (Cs::Alliance, Some(A)),
        v if v <= lo => (Cs::Horde, Some(H)),
        v if v > ma => (Cs::AllianceProgress, prev),
        v if v < mh => (Cs::HordeProgress, prev),
        _ => (Cs::Neutral, None),
    };
    (ui_chg, st.owner != prev)
}

fn sample_points(mgr: &SharedCanonicalMapManager) -> Vec<(ObjectGuid, u16, u32, u32, B, i32)> {
    let reg: HashMap<_, _> = CAPTURE_POINT_STATES
        .lock()
        .map(|s| s.iter().map(|(&g, v)| (g, v.binding)).collect())
        .unwrap_or_default();
    let mut out = Vec::new();
    let Ok(mg) = mgr.lock() else { return out };
    mg.do_for_all_maps(|managed| {
        let map = managed.map();
        let mut gos = Vec::new();
        for g in map.typed_game_object_guids_like_cpp() {
            if let Some(go) = map.get_typed_game_object(g)
                && go.world().object().is_in_world()
                && go.is_spawned_like_cpp()
                && (go.data().flags & 0x10) == 0
                && let Some(b) = reg.get(&g).copied().or_else(|| infer_binding(go))
            {
                let z = nz(b.zone_id, go.world().zone_id());
                gos.push((g, go.world().position(), z, b));
            }
        }
        if gos.is_empty() {
            return;
        }
        let pls: Vec<_> = map
            .map_reference_order_like_cpp()
            .iter()
            .filter_map(|&g| map.get_typed_player(g).and_then(eligible_player))
            .collect();
        let (mid, iid) = (managed.map_id() as u16, managed.instance_id());
        for (g, gp, z, b) in gos {
            let (r2, zpvp, mut net) = (b.radius.max(0.0).powi(2), OPVP_ZONES.contains(&z), 0);
            for &(p, tm, pz, pvp) in &pls {
                let d2 = (p.x - gp.x).powi(2) + (p.y - gp.y).powi(2) + (p.z - gp.z).powi(2);
                if d2 <= r2 && (pvp || zpvp || OPVP_ZONES.contains(&pz)) {
                    net += if tm == A { 1 } else { -1 };
                }
            }
            out.push((g, mid, iid, z, b, net));
        }
    });
    out
}

fn tick_updates(mgr: &SharedCanonicalMapManager, diff_ms: u32) -> Vec<(u16, u32, u32, u32, i32)> {
    if diff_ms == 0 {
        return Vec::new();
    }
    let (samples, mut ups, mut muts) = (sample_points(mgr), Vec::new(), Vec::new());
    if !samples.is_empty()
        && let Ok(mut states) = CAPTURE_POINT_STATES.lock()
    {
        for (g, mid, iid, z, b, net) in samples {
            let st = states.entry(g).or_insert_with(|| new_rt(b));
            let (ui_chg, own_chg) = step_state(st, net, diff_ms);
            let ws = target_ws(st.binding.target);
            let mut push = |var: i32, val| {
                if var > 0 {
                    ups.push((mid, iid, z, var as u32, val));
                }
            };
            push(if ui_chg { ws[0] } else { 0 }, st.last_slider_ui_value);
            if own_chg {
                let o = st.owner;
                push(ws[1], i32::from(o.is_none()));
                push(ws[2], i32::from(o == Some(A)));
                push(ws[3], i32::from(o == Some(H)));
                let wg_v = if o == Some(A) { 1 } else { 2 };
                push(if o.is_some() { ws[4] } else { 0 }, wg_v);
                if !matches!(st.binding.target, T::WorldStateOnly { .. }) {
                    muts.push((st.binding.target, o));
                }
            }
        }
    }
    if !muts.is_empty() {
        let _ = with_global_outdoor_pvp_mut_like_cpp(|rt| {
            let (c, wg) = (&mut rt.classic_tbc, &mut rt.wintergrasp);
            for (t, o) in muts {
                match (t, o) {
                    (T::HellfireTower(x), _) => _ = c.hellfire.set_tower_owner_like_cpp(x, o),
                    (T::ZangarmarshBeacon(x), _) => c.zangarmarsh.set_beacon_owner_like_cpp(x, o),
                    (T::TerokkarTower(x), _) => _ = c.terokkar.set_tower_owner_like_cpp(x, o),
                    (T::NagrandHalaa, Some(w)) => _ = c.nagrand.capture_halaa_like_cpp(w),
                    (T::WintergraspWorkshop(x), Some(w)) => _ = wg.capture_workshop_like_cpp(x, w),
                    _ => {}
                }
            }
        });
    }
    ups
}

/// Tick `OutdoorPvP` capture points & control zones and emit `UpdateWorldState` (`realm = false`).
pub fn tick_outdoor_pvp_capture_points_on_maps_like_cpp(
    manager: &SharedCanonicalMapManager,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    diff_ms: u32,
) -> Vec<AreaSpiritHealerDeliveryLikeCpp> {
    tick_outdoor_pvp_capture_points_on_maps_lazy_like_cpp(manager, &mut || recipients, diff_ms)
}

/// Lazy-recipient variant of [`tick_outdoor_pvp_capture_points_on_maps_like_cpp`].
pub fn tick_outdoor_pvp_capture_points_on_maps_lazy_like_cpp<'a>(
    manager: &SharedCanonicalMapManager,
    get_recipients: &mut dyn FnMut() -> &'a [PlayerCreatureTextRecipientLikeCpp],
    diff_ms: u32,
) -> Vec<AreaSpiritHealerDeliveryLikeCpp> {
    let updates = tick_updates(manager, diff_ms);
    if updates.is_empty() {
        return Vec::new();
    }
    let recipients = get_recipients();
    let mut out = Vec::new();
    for (mid, iid, z, var_id, val) in updates {
        let bytes = UpdateWorldState::new(var_id, val).to_bytes();
        for r in recipients {
            let ok = r.is_in_world && r.map_id == mid && r.instance_id == iid;
            if ok && (z == 0 || r.zone_id == z) {
                out.push(AreaSpiritHealerDeliveryLikeCpp {
                    recipient_guid: r.guid,
                    registration: r.registration,
                    packet_bytes: bytes.clone(),
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outdoor_pvp_runtime as opvp;
    use wow_constants::{DeathState, UnitPvpFlags};
    use wow_entities::{MapObjectRecord as Rec, WorldObject};

    static LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

    fn place(w: &mut WorldObject, g: ObjectGuid, x: f32) {
        w.set_map(530, 0).unwrap();
        w.relocate(Position::new(x, 0.0, 0.0, 0.0));
        w.object_mut().create(g);
        w.object_mut().add_to_world();
    }

    fn put(mgr: &SharedCanonicalMapManager, rec: Rec) {
        let mut m = mgr.lock().unwrap();
        let map = m.find_map_mut(530, 0).unwrap().map_mut();
        map.insert_map_object_record(rec).unwrap();
    }

    fn add_go(mgr: &SharedCanonicalMapManager, entry: u32, cnt: i64, ty: u8, x: f32) -> ObjectGuid {
        let g = ObjectGuid::create_gameobject_like_cpp(1, 530, entry, cnt);
        let mut go = GameObject::new();
        go.set_go_type(ty);
        place(go.world_mut(), g, x);
        go.world_mut().object_mut().set_entry(entry);
        put(mgr, Rec::new_game_object(go).unwrap());
        g
    }

    fn add_p(mgr: &SharedCanonicalMapManager, low: i64, race: u8, x: f32, mode: u8) {
        let mut p = Player::new(Some(1), false);
        p.set_zone_id_like_cpp(3483);
        p.set_game_master_like_cpp(mode == 1);
        let u = p.unit_mut();
        u.set_race(race);
        u.set_death_state([DeathState::Alive, DeathState::Dead][usize::from(mode == 3)]);
        u.set_pvp_flag_like_cpp(UnitPvpFlags::PVP);
        u.set_mount_display_id(if mode == 2 { 25_159 } else { 0 });
        u.replace_all_vis_flags_like_cpp(if mode == 4 { 0x02 } else { 0 });
        place(u.world_mut(), ObjectGuid::create_player(1, low), x);
        put(mgr, Rec::new_player(p).unwrap());
    }

    #[test]
    fn capture_point_control_zone_filters_runtime_and_world_state_match_cpp() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_capture_point_runtime_for_tests_like_cpp();
        opvp::reset_global_outdoor_pvp_for_tests_like_cpp();
        let mgr = std::sync::Arc::new(Mutex::new(wow_map::MapManager::new(300_000, 10)));
        mgr.lock().unwrap().create_world_map(530, 0);
        let cp = add_go(&mgr, 999_001, 1, 42, 0.0);
        let cz = add_go(&mgr, 182_175, 2, 29, 200.0);
        for (l, md) in [(10, 1), (11, 2), (12, 3), (13, 4)] {
            add_p(&mgr, l, 1, 0.0, md);
        }
        let b = B::new_like_cpp(ws_only(2476, 2485, 2483, 2484), false, 3483);
        register_capture_point_binding_like_cpp(cp, b);
        let has = |u: &[(u16, u32, u32, u32, i32)], k, v| u.iter().any(|x| (x.3, x.4) == (k, v));
        let st = |g| capture_point_state_snapshot_like_cpp(g).unwrap().state;
        let snap = opvp::global_outdoor_pvp_snapshot_like_cpp;
        let t0 = || snap().unwrap().classic_tbc.hellfire.towers[0];
        assert!(tick_updates(&mgr, 5_000).is_empty());
        add_p(&mgr, 20, 1, 0.0, 0);
        add_p(&mgr, 30, 1, 200.0, 0);
        let u1 = tick_updates(&mgr, 5_000);
        assert_eq!((u1.len(), u1[0].3, u1[0].4), (1, 2476, 75));
        assert!(st(cp) == Cs::AllianceProgress && st(cz) == Cs::AllianceProgress);
        let u2 = tick_updates(&mgr, 5_000);
        assert!(has(&u2, 2476, 100) && has(&u2, 2483, 1) && t0() == Some(A));
        let pkt = UpdateWorldState::new(u2[0].3, u2[0].4).to_bytes();
        assert!(!pkt.is_empty());
        for l in [31, 32, 33] {
            add_p(&mgr, l, 2, 200.0, 0);
        }
        assert!(has(&tick_updates(&mgr, 5_000), 2485, 1) && t0().is_none());
        assert!(has(&tick_updates(&mgr, 5_000), 2484, 1) && t0() == Some(H));
        assert!(tick_outdoor_pvp_capture_points_on_maps_like_cpp(&mgr, &[], 1_000).is_empty());
    }
}
