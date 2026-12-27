// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.203 Area Spirit Healer 30-second Battleground / Wintergrasp
//! graveyard resurrection waves and individual player timers
//! (`Battleground.h:97-128`, `BattleGroundHandler.cpp:658-701`,
//! `Player.cpp:28984-29015`, `L16` / `#48`).
//!
//! Lock discipline: `AREA_SPIRIT_HEALER_REGISTRY` is never nested with
//! `MapManager`, `BG_MATCH_REGISTRY`, or `GLOBAL_OUTDOOR_PVP_RUNTIME`; all
//! `SMSG_AURA_UPDATE` and `SMSG_SPELL_GO` packets are delivered strictly outside locks.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use wow_constants::{DeathState, PowerType, UnitFlags};
use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellGoPkt, SpellTargetData};
use wow_world_core::session::directory::{PlayerCreatureTextRecipientLikeCpp, PlayerRegistration};
use wow_world_core::session::{SessionCore, SharedCanonicalMapManager};

use crate::bg_world_states::{
    apply_simple_player_aura_like_cpp, remove_simple_player_aura_like_cpp,
};
use crate::wintergrasp::WG_ZONE_ID_LIKE_CPP;

/// C++ `RESURRECTION_INTERVAL` (`Battleground.h:128`, 30 seconds).
pub const BG_RESURRECTION_INTERVAL_MS_LIKE_CPP: u32 = 30_000;
/// C++ `SPELL_WAITING_FOR_RESURRECT` (`Battleground.h:102`).
pub const SPELL_WAITING_FOR_RESURRECT_LIKE_CPP: i32 = 2_584;
/// C++ `SPELL_SPIRIT_HEAL_CHANNEL_AOE` (`Battleground.h:99`).
pub const SPELL_SPIRIT_HEAL_CHANNEL_AOE_LIKE_CPP: i32 = 22_011;
/// C++ `SPELL_SPIRIT_HEAL` (`Battleground.h:104`).
pub const SPELL_SPIRIT_HEAL_LIKE_CPP: i32 = 22_012;
/// C++ `SPELL_SPIRIT_HEAL_MANA` (`Battleground.h:108`).
pub const SPELL_SPIRIT_HEAL_MANA_LIKE_CPP: i32 = 44_535;
/// C++ `SPELL_SPIRIT_HEAL_PLAYER_AURA` (`Battleground.h:100`).
pub const SPELL_SPIRIT_HEAL_PLAYER_AURA_LIKE_CPP: i32 = 156_758;
/// C++ `SPELL_SPIRIT_HEAL_CHANNEL_SELF` (`Battleground.h:101`).
pub const SPELL_SPIRIT_HEAL_CHANNEL_SELF_LIKE_CPP: i32 = 305_122;
/// C++ ghost form aura IDs cleared on graveyard resurrection.
const SPELL_GHOST_LIKE_CPP: i32 = 8_326;
const SPELL_NIGHT_ELF_WISP_LIKE_CPP: i32 = 20_584;
/// C++ `PLAYER_FLAGS_GHOST` (`Player.h`).
const PLAYER_FLAGS_GHOST_LIKE_CPP: u32 = 0x0000_0010;
/// C++ `MAX_AREA_SPIRIT_HEALER_RANGE` (`20.0` yards).
pub const MAX_AREA_SPIRIT_HEALER_RANGE_LIKE_CPP: f32 = 20.0;

#[derive(Debug, Clone)]
struct SharedHealerWaveLikeCpp {
    remaining_ms: u32,
    queued_players: Vec<ObjectGuid>,
}

#[derive(Debug, Clone, Copy)]
struct IndividualHealerEntryLikeCpp {
    healer_guid: ObjectGuid,
    remaining_ms: u32,
}

#[derive(Debug, Default)]
struct AreaSpiritHealerRegistryLikeCpp {
    shared_waves: HashMap<(u16, u32, ObjectGuid), SharedHealerWaveLikeCpp>,
    individual_entries: HashMap<(u16, u32, ObjectGuid), IndividualHealerEntryLikeCpp>,
}

impl AreaSpiritHealerRegistryLikeCpp {
    fn remove_player_from_all_queues(
        &mut self,
        map_id: u16,
        instance_id: u32,
        player_guid: ObjectGuid,
    ) {
        for (&(m, inst, _), wave) in &mut self.shared_waves {
            if m == map_id && inst == instance_id {
                wave.queued_players.retain(|&g| g != player_guid);
            }
        }
        self.individual_entries
            .remove(&(map_id, instance_id, player_guid));
    }
}

static AREA_SPIRIT_HEALER_REGISTRY: LazyLock<Mutex<AreaSpiritHealerRegistryLikeCpp>> =
    LazyLock::new(|| Mutex::new(AreaSpiritHealerRegistryLikeCpp::default()));

/// Packet delivery item produced by Area Spirit Healer resurrection waves.
#[derive(Debug, Clone)]
pub struct AreaSpiritHealerDeliveryLikeCpp {
    pub recipient_guid: ObjectGuid,
    pub registration: PlayerRegistration,
    pub packet_bytes: Vec<u8>,
}

/// Explicitly register a shared 30-second graveyard Spirit Healer wave timer on
/// `(map_id, instance_id)` (C++ `Battleground::AddSpiritGuide` / `Battlefield::AddSpiritGuide`).
pub fn register_area_spirit_healer_wave_like_cpp(
    map_id: u16,
    instance_id: u32,
    healer_guid: ObjectGuid,
) {
    if let Ok(mut reg) = AREA_SPIRIT_HEALER_REGISTRY.lock() {
        reg.shared_waves
            .entry((map_id, instance_id, healer_guid))
            .or_insert_with(|| SharedHealerWaveLikeCpp {
                remaining_ms: BG_RESURRECTION_INTERVAL_MS_LIKE_CPP,
                queued_players: Vec::new(),
            });
    }
}

/// Remove a player from any active Area Spirit Healer resurrection queues (e.g. on manual
/// resurrect, BG leave, or logout).
pub fn unqueue_player_from_area_spirit_healer_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
) {
    if let Ok(mut reg) = AREA_SPIRIT_HEALER_REGISTRY.lock() {
        reg.remove_player_from_all_queues(map_id, instance_id, player_guid);
    }
}

/// Reset all Area Spirit Healer timers and queues (for deterministic tests).
pub fn reset_area_spirit_healers_for_tests_like_cpp() {
    if let Ok(mut reg) = AREA_SPIRIT_HEALER_REGISTRY.lock() {
        reg.shared_waves.clear();
        reg.individual_entries.clear();
    }
}

fn is_auto_wave_zone_or_map_like_cpp(map_id: u16, zone_id: u32) -> bool {
    crate::is_non_arena_battleground_map_like_cpp(map_id) || zone_id == WG_ZONE_ID_LIKE_CPP
}

/// Resolve the live `SMSG_AREA_SPIRIT_HEALER_TIME` duration in milliseconds
/// (`BattleGroundHandler.cpp:671-686`, `Player.cpp:29000-29007`).
///
/// - Individual healer (`NPCFlags2::AREA_SPIRIT_HEALER_INDIVIDUAL`): returns the remaining
///   duration of `SPELL_SPIRIT_HEAL_PLAYER_AURA` (`156758`) if already present, otherwise
///   applies it for 30,000 ms, sends `SMSG_AURA_UPDATE`, and returns `30_000`.
/// - Shared wave healer: returns the active 30-second wave countdown (`1..=30_000`) when
///   registered or on a Battleground / Wintergrasp zone, or `0` when the creature has no
///   active channel timer (`Player.cpp:29002-29004`).
pub fn query_area_spirit_healer_time_from_core_like_cpp(
    core: &SessionCore,
    healer_guid: ObjectGuid,
    npc_flags2: u32,
) -> i32 {
    let Some(player_guid) = core.player_guid() else {
        return 0;
    };
    let (map_id, instance_id) = core.current_runtime_map_key_like_cpp();
    let is_individual =
        (npc_flags2 & wow_constants::unit::NPCFlags2::AREA_SPIRIT_HEALER_INDIVIDUAL.bits()) != 0;

    if is_individual {
        let mut applied_aura_bytes: Option<Vec<u8>> = None;
        let existing_remaining = core
            .with_owned_player_mut_like_cpp(|player| {
                let existing = player
                    .unit()
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .find(|a| a.spell_id == SPELL_SPIRIT_HEAL_PLAYER_AURA_LIKE_CPP)
                    .map(|a| a.duration_remaining);
                if let Some(rem) = existing {
                    rem.max(0)
                } else {
                    let bytes = apply_simple_player_aura_like_cpp(
                        player,
                        SPELL_SPIRIT_HEAL_PLAYER_AURA_LIKE_CPP,
                        healer_guid,
                        BG_RESURRECTION_INTERVAL_MS_LIKE_CPP as i32,
                        false,
                    );
                    applied_aura_bytes = Some(bytes);
                    BG_RESURRECTION_INTERVAL_MS_LIKE_CPP as i32
                }
            })
            .unwrap_or(0);
        if let Some(bytes) = applied_aura_bytes {
            core.send_raw_packet(&bytes);
            if let Ok(mut reg) = AREA_SPIRIT_HEALER_REGISTRY.lock() {
                reg.individual_entries.insert(
                    (map_id, instance_id, player_guid),
                    IndividualHealerEntryLikeCpp {
                        healer_guid,
                        remaining_ms: BG_RESURRECTION_INTERVAL_MS_LIKE_CPP,
                    },
                );
            }
        }
        return existing_remaining;
    }

    let zone_id = core
        .with_owned_player_like_cpp(|p| p.unit().world().zone_id())
        .unwrap_or(0);
    let Ok(mut reg) = AREA_SPIRIT_HEALER_REGISTRY.lock() else {
        return 0;
    };
    if let Some(wave) = reg.shared_waves.get(&(map_id, instance_id, healer_guid)) {
        return wave.remaining_ms as i32;
    }
    if is_auto_wave_zone_or_map_like_cpp(map_id, zone_id) {
        let wave = reg
            .shared_waves
            .entry((map_id, instance_id, healer_guid))
            .or_insert_with(|| SharedHealerWaveLikeCpp {
                remaining_ms: BG_RESURRECTION_INTERVAL_MS_LIKE_CPP,
                queued_players: Vec::new(),
            });
        return wave.remaining_ms as i32;
    }
    0
}

/// Queue the session's canonical dead player onto an Area Spirit Healer
/// (`BattleGroundHandler.cpp:688-701`, `Player::SetAreaSpiritHealer`, `Player.cpp:28984-28998`):
/// applies `SPELL_WAITING_FOR_RESURRECT` (`2584`), sends `SMSG_AURA_UPDATE`, and enrolls the
/// player into the healer's shared 30-second resurrection wave (or individual timer).
pub fn queue_player_for_area_spirit_healer_from_core_like_cpp(
    core: &SessionCore,
    healer_guid: ObjectGuid,
    npc_flags2: u32,
) -> bool {
    let Some(player_guid) = core.player_guid() else {
        return false;
    };
    let (map_id, instance_id) = core.current_runtime_map_key_like_cpp();
    let is_individual =
        (npc_flags2 & wow_constants::unit::NPCFlags2::AREA_SPIRIT_HEALER_INDIVIDUAL.bits()) != 0;

    let aura_bytes = core.with_owned_player_mut_like_cpp(|player| {
        apply_simple_player_aura_like_cpp(
            player,
            SPELL_WAITING_FOR_RESURRECT_LIKE_CPP,
            player_guid,
            -1,
            true,
        )
    });
    if let Some(bytes) = aura_bytes {
        core.send_raw_packet(&bytes);
    }

    if let Ok(mut reg) = AREA_SPIRIT_HEALER_REGISTRY.lock() {
        reg.remove_player_from_all_queues(map_id, instance_id, player_guid);
        if is_individual {
            reg.individual_entries.insert(
                (map_id, instance_id, player_guid),
                IndividualHealerEntryLikeCpp {
                    healer_guid,
                    remaining_ms: BG_RESURRECTION_INTERVAL_MS_LIKE_CPP,
                },
            );
        } else {
            let wave = reg
                .shared_waves
                .entry((map_id, instance_id, healer_guid))
                .or_insert_with(|| SharedHealerWaveLikeCpp {
                    remaining_ms: BG_RESURRECTION_INTERVAL_MS_LIKE_CPP,
                    queued_players: Vec::new(),
                });
            if !wave.queued_players.contains(&player_guid) {
                wave.queued_players.push(player_guid);
            }
        }
        return true;
    }
    false
}

fn build_spirit_heal_spell_go_bytes_like_cpp(
    healer_guid: ObjectGuid,
    player_guid: ObjectGuid,
    spell_id: i32,
) -> Vec<u8> {
    SpellGoPkt {
        cast_data: Default::default(),
        caster: healer_guid,
        cast_id: ObjectGuid::EMPTY,
        original_cast_id: ObjectGuid::EMPTY,
        spell_id,
        visual: SpellCastVisual::default(),
        cast_flags: 0x0000_0002,
        cast_flags_ex: 0,
        cast_time_ms: 0,
        target: SpellTargetData {
            flags: 0x0000_0002,
            unit: player_guid,
            ..Default::default()
        },
        hit_targets: vec![player_guid],
        miss_targets: Vec::new(),
    }
    .to_bytes()
}

/// Advance all Area Spirit Healer 30-second resurrection waves and individual player timers by
/// `diff_ms`, resurrecting every due dead player within range and queueing `SMSG_AURA_UPDATE`
/// and `SMSG_SPELL_GO` (`22012` / `44535`) deliveries strictly outside every lock.
pub fn tick_area_spirit_healers_on_manager_like_cpp(
    diff_ms: u32,
    manager: &SharedCanonicalMapManager,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    dirty_maps: &mut Vec<(u16, u32)>,
    deliveries: &mut Vec<AreaSpiritHealerDeliveryLikeCpp>,
) -> usize {
    tick_area_spirit_healers_on_manager_lazy_like_cpp(
        diff_ms,
        manager,
        &mut || recipients,
        dirty_maps,
        deliveries,
    )
}

/// Lazy-recipient variant of [`tick_area_spirit_healers_on_manager_like_cpp`] that only
/// resolves recipients when at least one resurrection packet must be delivered.
pub fn tick_area_spirit_healers_on_manager_lazy_like_cpp<'a>(
    diff_ms: u32,
    manager: &SharedCanonicalMapManager,
    get_recipients: &mut dyn FnMut() -> &'a [PlayerCreatureTextRecipientLikeCpp],
    dirty_maps: &mut Vec<(u16, u32)>,
    deliveries: &mut Vec<AreaSpiritHealerDeliveryLikeCpp>,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }

    // 1. Collect due resurrection batches under ONE brief registry lock.
    let due_batches: Vec<(u16, u32, ObjectGuid, Vec<ObjectGuid>)> = {
        let Ok(mut reg) = AREA_SPIRIT_HEALER_REGISTRY.lock() else {
            return 0;
        };
        let mut due = Vec::new();
        for (&(map_id, instance_id, healer_guid), wave) in &mut reg.shared_waves {
            if diff_ms >= wave.remaining_ms {
                wave.remaining_ms = BG_RESURRECTION_INTERVAL_MS_LIKE_CPP;
                if !wave.queued_players.is_empty() {
                    let batch = std::mem::take(&mut wave.queued_players);
                    due.push((map_id, instance_id, healer_guid, batch));
                }
            } else {
                wave.remaining_ms -= diff_ms;
            }
        }
        let mut completed_individual = Vec::new();
        for (&(map_id, instance_id, player_guid), entry) in &mut reg.individual_entries {
            if diff_ms >= entry.remaining_ms {
                completed_individual.push((map_id, instance_id, player_guid, entry.healer_guid));
            } else {
                entry.remaining_ms -= diff_ms;
            }
        }
        for (map_id, instance_id, player_guid, healer_guid) in completed_individual {
            reg.individual_entries
                .remove(&(map_id, instance_id, player_guid));
            due.push((map_id, instance_id, healer_guid, vec![player_guid]));
        }
        due
    };

    if due_batches.is_empty() {
        return 0;
    }

    // 2. Apply canonical resurrection mutations under ONE brief MapManager lock.
    let mut pending_packets: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
    let mut resurrected_count = 0usize;
    if let Ok(mut map_guard) = manager.lock() {
        for (map_id, instance_id, healer_guid, player_guids) in due_batches {
            let Some(entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                continue;
            };
            let healer_pos = entry
                .map()
                .get_typed_creature(healer_guid)
                .map(|c| c.unit().world().position());
            let mut map_mutated = false;

            for pg in player_guids {
                let Some(player) = entry.map_mut().get_typed_player_mut(pg) else {
                    continue;
                };
                if player.unit().is_alive() {
                    if let Some(bytes) = remove_simple_player_aura_like_cpp(
                        player,
                        SPELL_WAITING_FOR_RESURRECT_LIKE_CPP,
                    ) {
                        pending_packets.push((pg, bytes));
                    }
                    continue;
                }
                if let Some(hpos) = healer_pos {
                    let ppos = player.unit().world().position();
                    let dx = ppos.x - hpos.x;
                    let dy = ppos.y - hpos.y;
                    let dz = ppos.z - hpos.z;
                    let max_r = MAX_AREA_SPIRIT_HEALER_RANGE_LIKE_CPP + 5.0;
                    if dx * dx + dy * dy + dz * dz > max_r * max_r {
                        continue;
                    }
                }

                // Resurrect with full health & mana (`Battleground::RelocateDeadPlayers` +
                // `SPELL_SPIRIT_HEAL` 22012 + `SPELL_SPIRIT_HEAL_MANA` 44535).
                let max_hp = player.unit().data().max_health.max(1);
                player.unit_mut().set_death_state(DeathState::Alive);
                player.unit_mut().set_health(max_hp);
                let max_mana = player.unit().get_max_power(PowerType::Mana);
                if max_mana > 0 {
                    player.unit_mut().set_power(PowerType::Mana, max_mana);
                }
                player
                    .unit_mut()
                    .remove_unit_flags_like_cpp(UnitFlags::SKINNABLE);
                player.remove_player_flags_like_cpp(PLAYER_FLAGS_GHOST_LIKE_CPP);

                for aura_id in [
                    SPELL_WAITING_FOR_RESURRECT_LIKE_CPP,
                    SPELL_SPIRIT_HEAL_PLAYER_AURA_LIKE_CPP,
                    SPELL_GHOST_LIKE_CPP,
                    SPELL_NIGHT_ELF_WISP_LIKE_CPP,
                ] {
                    if let Some(bytes) = remove_simple_player_aura_like_cpp(player, aura_id) {
                        pending_packets.push((pg, bytes));
                    }
                }
                pending_packets.push((
                    pg,
                    build_spirit_heal_spell_go_bytes_like_cpp(
                        healer_guid,
                        pg,
                        SPELL_SPIRIT_HEAL_LIKE_CPP,
                    ),
                ));
                pending_packets.push((
                    pg,
                    build_spirit_heal_spell_go_bytes_like_cpp(
                        healer_guid,
                        pg,
                        SPELL_SPIRIT_HEAL_MANA_LIKE_CPP,
                    ),
                ));
                resurrected_count += 1;
                map_mutated = true;
            }
            if map_mutated && !dirty_maps.contains(&(map_id, instance_id)) {
                dirty_maps.push((map_id, instance_id));
            }
        }
    }

    // 3. Map recipient packets strictly outside locks.
    if !pending_packets.is_empty() {
        let recipients = get_recipients();
        for (target_guid, packet_bytes) in pending_packets {
            if let Some(r) = recipients.iter().find(|r| r.guid == target_guid) {
                deliveries.push(AreaSpiritHealerDeliveryLikeCpp {
                    recipient_guid: r.guid,
                    registration: r.registration.clone(),
                    packet_bytes,
                });
            }
        }
    }
    resurrected_count
}
