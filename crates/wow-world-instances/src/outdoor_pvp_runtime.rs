// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.142 global Wintergrasp (`BattlefieldWG`) and Classic/TBC
//! `OutdoorPvP` (`OutdoorPvPMgr`) world-tick runtime (`L16` / `#48`).
//!
//! Single canonical mutex guarding both `WintergraspStateLikeCpp` and
//! `OutdoorPvpManagerLikeCpp` — never nested with `MapManager` or
//! `BG_MATCH_REGISTRY`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use wow_constants::Team;
use wow_core::ObjectGuid;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{SessionCore, SharedCanonicalMapManager, player_team_for_race_cpp};

use crate::area_spirit_healer::AreaSpiritHealerDeliveryLikeCpp;
use crate::bg_match_tracker::BgTeamLikeCpp;
use crate::bg_world_states::{
    apply_simple_player_aura_like_cpp, remove_simple_player_aura_like_cpp,
};
use crate::outdoor_pvp::{
    OPVP_HP_SPELL_ALLIANCE_BUFF_LIKE_CPP, OPVP_HP_SPELL_HORDE_BUFF_LIKE_CPP,
    OPVP_NA_SPELL_CAPTURE_BUFF_LIKE_CPP, OPVP_SI_SPELL_CENARION_FAVOR_LIKE_CPP,
    OPVP_TF_SPELL_BLESSING_OF_AUCHINDOUN_LIKE_CPP, OPVP_ZM_SPELL_CAPTURE_BUFF_LIKE_CPP,
    OutdoorPvpManagerLikeCpp,
};
use crate::pvp_spawn_runtime::{PvpMapSpawnActionLikeCpp, enqueue_pvp_map_spawn_action_like_cpp};
use crate::wintergrasp::{WgBattleOutcomeLikeCpp, WintergraspStateLikeCpp};

/// All 6 Classic/TBC OutdoorPvP zone-control aura spell IDs (`OutdoorPvP{HP,ZM,TF,NA,SI}.h`).
pub const ALL_OUTDOOR_PVP_ZONE_BUFF_SPELLS_LIKE_CPP: &[i32] = &[
    OPVP_HP_SPELL_ALLIANCE_BUFF_LIKE_CPP as i32,
    OPVP_HP_SPELL_HORDE_BUFF_LIKE_CPP as i32,
    OPVP_ZM_SPELL_CAPTURE_BUFF_LIKE_CPP as i32,
    OPVP_TF_SPELL_BLESSING_OF_AUCHINDOUN_LIKE_CPP as i32,
    OPVP_NA_SPELL_CAPTURE_BUFF_LIKE_CPP as i32,
    OPVP_SI_SPELL_CENARION_FAVOR_LIKE_CPP as i32,
];

static OUTDOOR_PVP_ZONE_BUFF_GEN: AtomicU64 = AtomicU64::new(0);
static OUTDOOR_PVP_ZONE_BUFF_SYNCED_GEN: AtomicU64 = AtomicU64::new(0);

/// Global OutdoorPvP + Wintergrasp world state.
#[derive(Debug, Clone)]
pub struct GlobalOutdoorPvpRuntimeLikeCpp {
    pub wintergrasp: WintergraspStateLikeCpp,
    pub classic_tbc: OutdoorPvpManagerLikeCpp,
}

impl Default for GlobalOutdoorPvpRuntimeLikeCpp {
    fn default() -> Self {
        Self {
            wintergrasp: WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance),
            classic_tbc: OutdoorPvpManagerLikeCpp::default(),
        }
    }
}

/// Summary of state transitions emitted by one periodic `OutdoorPvP` / Wintergrasp tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutdoorPvpTickOutcomeLikeCpp {
    pub wintergrasp_started: bool,
    pub wintergrasp_ended: Option<WgBattleOutcomeLikeCpp>,
    pub terokkar_unlocked: bool,
    pub nagrand_guards_respawned: bool,
}

static GLOBAL_OUTDOOR_PVP_RUNTIME: LazyLock<Mutex<GlobalOutdoorPvpRuntimeLikeCpp>> =
    LazyLock::new(|| Mutex::new(GlobalOutdoorPvpRuntimeLikeCpp::default()));

/// Advance Wintergrasp (`BattlefieldWG::Update`) and Classic/TBC `OutdoorPvPMgr::Update`
/// (Terokkar 6h lock countdown, Nagrand/Halaa 1h defenseless guard respawn) by `diff_ms`.
#[must_use]
pub fn tick_global_outdoor_pvp_like_cpp(diff_ms: u32) -> OutdoorPvpTickOutcomeLikeCpp {
    if diff_ms == 0 {
        return OutdoorPvpTickOutcomeLikeCpp::default();
    }
    let outcome = {
        let Ok(mut state) = GLOBAL_OUTDOOR_PVP_RUNTIME.lock() else {
            return OutdoorPvpTickOutcomeLikeCpp::default();
        };
        let was_war = state.wintergrasp.war_time;
        let wintergrasp_ended = state.wintergrasp.tick_like_cpp(diff_ms);
        let wintergrasp_started = !was_war && state.wintergrasp.war_time;
        let terokkar_unlocked = state.classic_tbc.terokkar.tick_like_cpp(diff_ms);
        let nagrand_guards_respawned = state.classic_tbc.nagrand.tick_like_cpp(diff_ms);
        OutdoorPvpTickOutcomeLikeCpp {
            wintergrasp_started,
            wintergrasp_ended,
            terokkar_unlocked,
            nagrand_guards_respawned,
        }
    };
    if outcome.terokkar_unlocked || outcome.nagrand_guards_respawned {
        OUTDOOR_PVP_ZONE_BUFF_GEN.fetch_add(1, Ordering::Release);
    }
    if outcome.wintergrasp_started || outcome.wintergrasp_ended.is_some() {
        enqueue_pvp_map_spawn_action_like_cpp(PvpMapSpawnActionLikeCpp::DespawnWgVehicles);
        enqueue_pvp_map_spawn_action_like_cpp(PvpMapSpawnActionLikeCpp::SyncWgTitanRelic {
            open: false,
        });
    }
    outcome
}

/// Breach the Wintergrasp Vault gate and open the Titan Relic GameObject (`192829`).
pub fn wg_runtime_breach_vault_like_cpp() -> bool {
    let breached = GLOBAL_OUTDOOR_PVP_RUNTIME
        .lock()
        .ok()
        .map(|mut s| s.wintergrasp.breach_vault_gate_like_cpp())
        .unwrap_or(false);
    if breached {
        enqueue_pvp_map_spawn_action_like_cpp(PvpMapSpawnActionLikeCpp::SyncWgTitanRelic {
            open: true,
        });
    }
    breached
}

/// Mutate the canonical Wintergrasp / Classic-TBC OutdoorPvP runtime under one lock.
pub fn with_global_outdoor_pvp_mut_like_cpp<R>(
    f: impl FnOnce(&mut GlobalOutdoorPvpRuntimeLikeCpp) -> R,
) -> Option<R> {
    let mut state = GLOBAL_OUTDOOR_PVP_RUNTIME.lock().ok()?;
    let res = f(&mut state);
    OUTDOOR_PVP_ZONE_BUFF_GEN.fetch_add(1, Ordering::Release);
    Some(res)
}

/// Resolve the active Classic/TBC OutdoorPvP zone-control aura spell ID for `(zone_id, team)`.
#[must_use]
pub fn global_outdoor_pvp_zone_buff_like_cpp(zone_id: u32, team: BgTeamLikeCpp) -> Option<u32> {
    let state = GLOBAL_OUTDOOR_PVP_RUNTIME.lock().ok()?;
    state
        .classic_tbc
        .zone_buff_for_player_like_cpp(zone_id, team)
}

/// Snapshot Wintergrasp + Classic/TBC OutdoorPvP state.
#[must_use]
pub fn global_outdoor_pvp_snapshot_like_cpp() -> Option<GlobalOutdoorPvpRuntimeLikeCpp> {
    GLOBAL_OUTDOOR_PVP_RUNTIME.lock().ok().map(|s| s.clone())
}

/// Reset the global OutdoorPvP runtime to defaults (for deterministic tests).
pub fn reset_global_outdoor_pvp_for_tests_like_cpp() {
    if let Ok(mut state) = GLOBAL_OUTDOOR_PVP_RUNTIME.lock() {
        *state = GlobalOutdoorPvpRuntimeLikeCpp::default();
    }
    OUTDOOR_PVP_ZONE_BUFF_GEN.store(0, Ordering::Release);
    OUTDOOR_PVP_ZONE_BUFF_SYNCED_GEN.store(0, Ordering::Release);
}

fn bg_team_for_race_like_cpp(race: u8) -> Option<BgTeamLikeCpp> {
    match player_team_for_race_cpp(race) {
        Team::Alliance => Some(BgTeamLikeCpp::Alliance),
        Team::Horde => Some(BgTeamLikeCpp::Horde),
        Team::Other => None,
    }
}

fn sync_player_outdoor_pvp_buff_on_player_like_cpp(
    player: &mut wow_entities::Player,
    classic_tbc: &OutdoorPvpManagerLikeCpp,
) -> Vec<Vec<u8>> {
    let zone_id = player.unit().world().zone_id();
    let desired = bg_team_for_race_like_cpp(player.unit().data().race)
        .and_then(|team| classic_tbc.zone_buff_for_player_like_cpp(zone_id, team))
        .map(|id| id as i32);

    let mut packets = Vec::new();
    for &buff_id in ALL_OUTDOOR_PVP_ZONE_BUFF_SPELLS_LIKE_CPP {
        if Some(buff_id) != desired
            && let Some(bytes) = remove_simple_player_aura_like_cpp(player, buff_id)
        {
            packets.push(bytes);
        }
    }
    if let Some(spell_id) = desired {
        let already_has = player
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .any(|a| a.spell_id == spell_id);
        if !already_has {
            let guid = player.guid();
            packets.push(apply_simple_player_aura_like_cpp(
                player, spell_id, guid, -1, true,
            ));
        }
    }
    packets
}

/// Synchronize the session's canonical player OutdoorPvP zone-control aura when entering or
/// leaving a zone (`OutdoorPvP::HandlePlayerEnterZone` / `HandlePlayerLeaveZone`), emitting
/// `SMSG_AURA_UPDATE` strictly outside `GLOBAL_OUTDOOR_PVP_RUNTIME` and `MapManager` locks.
pub fn sync_player_outdoor_pvp_zone_buff_from_core_like_cpp(core: &SessionCore) -> usize {
    let Some(classic_tbc) = GLOBAL_OUTDOOR_PVP_RUNTIME
        .lock()
        .ok()
        .map(|s| s.classic_tbc.clone())
    else {
        return 0;
    };
    let packets = core
        .with_owned_player_mut_like_cpp(|player| {
            sync_player_outdoor_pvp_buff_on_player_like_cpp(player, &classic_tbc)
        })
        .unwrap_or_default();
    let count = packets.len();
    for bytes in packets {
        core.send_raw_packet(&bytes);
    }
    count
}

/// Synchronize OutdoorPvP zone-control auras across all canonical in-world players whenever a
/// tower/beacon/guard flip updated `GLOBAL_OUTDOOR_PVP_RUNTIME`.
pub fn sync_outdoor_pvp_zone_buffs_on_manager_if_dirty_like_cpp(
    manager: &SharedCanonicalMapManager,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<AreaSpiritHealerDeliveryLikeCpp>,
) -> usize {
    sync_outdoor_pvp_zone_buffs_on_manager_if_dirty_lazy_like_cpp(
        manager,
        &mut || recipients,
        deliveries,
    )
}

/// Lazy-recipient variant of [`sync_outdoor_pvp_zone_buffs_on_manager_if_dirty_like_cpp`].
pub fn sync_outdoor_pvp_zone_buffs_on_manager_if_dirty_lazy_like_cpp<'a>(
    manager: &SharedCanonicalMapManager,
    get_recipients: &mut dyn FnMut() -> &'a [PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<AreaSpiritHealerDeliveryLikeCpp>,
) -> usize {
    let current_gen = OUTDOOR_PVP_ZONE_BUFF_GEN.load(Ordering::Acquire);
    let synced_gen = OUTDOOR_PVP_ZONE_BUFF_SYNCED_GEN.load(Ordering::Acquire);
    if current_gen == synced_gen {
        return 0;
    }
    let Some(classic_tbc) = GLOBAL_OUTDOOR_PVP_RUNTIME
        .lock()
        .ok()
        .map(|s| s.classic_tbc.clone())
    else {
        return 0;
    };
    OUTDOOR_PVP_ZONE_BUFF_SYNCED_GEN.store(current_gen, Ordering::Release);

    let mut pending: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
    if let Ok(mut map_guard) = manager.lock() {
        map_guard.do_for_all_maps_mut(|managed| {
            let guids: Vec<ObjectGuid> = managed.map().map_reference_order_like_cpp().to_vec();
            for pg in guids {
                if let Some(player) = managed.map_mut().get_typed_player_mut(pg) {
                    for bytes in
                        sync_player_outdoor_pvp_buff_on_player_like_cpp(player, &classic_tbc)
                    {
                        pending.push((pg, bytes));
                    }
                }
            }
        });
    }
    let count = pending.len();
    if !pending.is_empty() {
        let recipients = get_recipients();
        for (target_guid, packet_bytes) in pending {
            if let Some(r) = recipients.iter().find(|r| r.guid == target_guid) {
                deliveries.push(AreaSpiritHealerDeliveryLikeCpp {
                    recipient_guid: r.guid,
                    registration: r.registration.clone(),
                    packet_bytes,
                });
            }
        }
    }
    count
}
