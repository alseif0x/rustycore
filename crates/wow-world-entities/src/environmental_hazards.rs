// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.199 environmental hazards, liquid transitions, and mirror timers.
//!
//! C++ 3.4.3 oracle:
//! - `Unit::ProcessPositionDataChanged` / `Unit::ProcessTerrainStatusUpdate` (`Unit.cpp:3179-3217`)
//! - `Player::ProcessTerrainStatusUpdate` (`Player.cpp:25240-25272`)
//! - `Player::SendMirrorTimer` / `StopMirrorTimer` / `getMaxTimer` / `UpdateMirrorTimers`
//!   / `HandleDrowning` / `EnvironmentalDamage` (`Player.cpp:597-851`).

use rand::Rng;
use wow_core::Position;
use wow_entities::{
    DISABLED_MIRROR_TIMER_LIKE_CPP, LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP,
    LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP, LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP,
    LIQUID_HEADER_TYPE_SLIME_LIKE_CPP, LiquidDataLikeCpp, MAX_MIRROR_TIMERS_LIKE_CPP,
    MIRROR_TIMER_BREATH_LIKE_CPP, MIRROR_TIMER_FATIGUE_LIKE_CPP, MIRROR_TIMER_FIRE_LIKE_CPP,
    UNDERWATER_EXIST_TIMERS_LIKE_CPP, UNDERWATER_INDARKWATER_LIKE_CPP, UNDERWATER_INLAVA_LIKE_CPP,
    UNDERWATER_INSLIME_LIKE_CPP, UNDERWATER_INWATER_LIKE_CPP, Z_LIQUID_STATUS_IN_CONTACT_LIKE_CPP,
    Z_LIQUID_STATUS_IN_WATER_LIKE_CPP, Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP,
};
use wow_world_core::session::{
    CriteriaTypeLikeCpp, DAMAGE_DROWNING_LIKE_CPP, DAMAGE_EXHAUSTED_LIKE_CPP, DAMAGE_FALL_LIKE_CPP,
    DAMAGE_LAVA_LIKE_CPP, DAMAGE_SLIME_LIKE_CPP, PLAYER_FLAGS_GHOST_LIKE_CPP, PlayerStatAuraView,
    SessionCore,
};

use crate::corpse_handlers::CorpseHostLikeCpp;
use crate::{
    CorpseLifecycleCatalogsLikeCpp, CreatureSpawnCatalogsLikeCpp, ResurrectionOperationCatalogs,
};

/// C++ `SpellAuraInterruptFlags::UnderWater` (`SpellDefines.h:80`).
pub const SPELL_AURA_INTERRUPT_FLAG_UNDER_WATER_LIKE_CPP: u32 = 0x0000_0080;
/// C++ `SpellAuraInterruptFlags::AboveWater` (`SpellDefines.h:81`).
pub const SPELL_AURA_INTERRUPT_FLAG_ABOVE_WATER_LIKE_CPP: u32 = 0x0000_0100;

/// C++ `DEFAULT_COLLISION_HEIGHT` (`ObjectDefines.h`).
const DEFAULT_PLAYER_COLLISION_HEIGHT_LIKE_CPP: f32 = 2.031_28;
/// C++ `SPELL_SCHOOL_MASK_FIRE` (`SharedDefines.h`).
const SPELL_SCHOOL_MASK_FIRE_LIKE_CPP: u32 = 0x04;
/// C++ `SPELL_SCHOOL_MASK_NATURE` (`SharedDefines.h`).
const SPELL_SCHOOL_MASK_NATURE_LIKE_CPP: u32 = 0x08;
/// C++ `FATIGUE_TIMER` base max (`Player.cpp:683`): 1 minute.
pub const FATIGUE_TIMER_MAX_MS_LIKE_CPP: i32 = 60_000;
/// C++ `BREATH_TIMER` base max (`Player.cpp:689`): 3 minutes.
pub const BREATH_TIMER_BASE_MAX_MS_LIKE_CPP: i32 = 180_000;
/// C++ `FIRE_TIMER` tick interval (`Player.cpp:697`): 1 second.
pub const FIRE_TIMER_MAX_MS_LIKE_CPP: i32 = 1_000;

/// C++ `Player::getMaxTimer` (`Player.cpp:678-702`).
#[must_use]
pub fn mirror_timer_max_ms_like_cpp(
    timer: usize,
    is_alive: bool,
    is_gm: bool,
    has_water_breathing_82: bool,
    mod_water_breathing_mult_155: f32,
) -> i32 {
    match timer {
        MIRROR_TIMER_FATIGUE_LIKE_CPP => FATIGUE_TIMER_MAX_MS_LIKE_CPP,
        MIRROR_TIMER_BREATH_LIKE_CPP => {
            if !is_alive || has_water_breathing_82 || is_gm {
                return DISABLED_MIRROR_TIMER_LIKE_CPP;
            }
            let mult =
                if mod_water_breathing_mult_155.is_finite() && mod_water_breathing_mult_155 > 0.0 {
                    mod_water_breathing_mult_155
                } else {
                    1.0
                };
            ((BREATH_TIMER_BASE_MAX_MS_LIKE_CPP as f32) * mult) as i32
        }
        MIRROR_TIMER_FIRE_LIKE_CPP => {
            if !is_alive {
                DISABLED_MIRROR_TIMER_LIKE_CPP
            } else {
                FIRE_TIMER_MAX_MS_LIKE_CPP
            }
        }
        _ => 0,
    }
}

/// C++ `Player::HandleDrowning` `getEnvironmentalDamage` (`Player.cpp:728-740`).
#[must_use]
pub fn compute_environmental_hazard_damage_like_cpp(max_health: u32, damage_type: u8) -> u32 {
    let percent: u64 =
        if damage_type == DAMAGE_DROWNING_LIKE_CPP || damage_type == DAMAGE_EXHAUSTED_LIKE_CPP {
            20
        } else {
            10
        };
    let mut damage = ((u64::from(max_health) * percent) / 100).min(u64::from(u32::MAX)) as u32;
    if damage > 0 {
        let log10_val = (damage as f64).log10().floor() as i32;
        let exp = (log10_val - 1).max(0).min(9) as u32;
        let max_jitter = 10_u32.pow(exp);
        let jitter = rand::thread_rng().gen_range(0..=max_jitter);
        damage = damage.saturating_add(jitter);
    }
    damage
}

/// C++ `Player::UpdateMirrorTimers` (`Player.cpp:704-709`) + `SPELL_AURA_FORCE_BREATH_BAR`
/// flag synchronization invoked when aura types `82`, `155`, or `164` are applied or removed.
pub fn sync_player_mirror_timers_on_breathing_aura_change_like_cpp(
    core: &SessionCore,
    has_force_breath_bar_164: bool,
) {
    let _ = core.with_owned_player_mut_like_cpp(|player| {
        let liquid_status = player.gameplay_state().liquid_status;
        let liquid_flags = player
            .gameplay_state()
            .mirror_timers
            .liquid_data
            .map_or(0, |d| d.type_flags);
        let under_liquid = (liquid_status & Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP != 0)
            && (liquid_flags & LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP != 0);
        let mt = &mut player.gameplay_state_mut().mirror_timers;
        if under_liquid || has_force_breath_bar_164 {
            mt.flags |= UNDERWATER_INWATER_LIKE_CPP;
        } else {
            mt.flags &= !UNDERWATER_INWATER_LIKE_CPP;
        }
        mt.desync_flags_like_cpp();
    });
}

/// C++ `WorldObject::UpdatePositionData` + `Unit::ProcessPositionDataChanged`
/// + `Player::ProcessTerrainStatusUpdate` (`Object.cpp:999-1015`, `Unit.cpp:3186-3217`,
/// `Player.cpp:25240-25272`, `TerrainMgr.cpp:325-472`).
///
/// Evaluates `LiveTerrainHeights::full_terrain_status_like_cpp` (static VMap WMO +
/// `WMOAreaTable.db2` + `.map` grid height/area/liquid) strictly outside `MapManager` locks,
/// updates canonical `Player::is_outdoors_like_cpp`, interrupts `UnderWater`/`AboveWater`
/// auras, applies/removes `LiquidTypeEntry::SpellID` auras, and updates `m_MirrorTimerFlags`.
pub async fn process_player_full_terrain_status_like_cpp<H: CorpseHostLikeCpp>(
    host: &mut H,
    map_id: u32,
    position: Position,
    creature_spawns: &CreatureSpawnCatalogsLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
) -> Option<wow_world_core::terrain::FullTerrainStatusLikeCpp> {
    let live_terrain = host.core().live_terrain.clone()?;
    let req_liquid =
        LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP | LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP;
    let instance_id = host
        .core()
        .current_canonical_player_map_key_like_cpp()
        .map(|key| key.instance_id)
        .unwrap_or(0);
    let phase_shift = host
        .core()
        .with_owned_player_like_cpp(|player| player.unit().world().phase_shift().clone())
        .unwrap_or_default();
    let status = {
        let hub = host.hub_ref();
        live_terrain.full_terrain_status_for_phase_like_cpp(
            map_id,
            instance_id,
            &phase_shift,
            position.x,
            position.y,
            position.z,
            req_liquid,
            DEFAULT_PLAYER_COLLISION_HEIGHT_LIKE_CPP,
            hub.catalogs.area_table_store().map(|s| s.as_ref()),
            hub.catalogs.liquid_type_store.as_deref(),
            |mid| {
                hub.catalogs
                    .map_store()
                    .as_deref()
                    .map(|store| u32::from(store.area_table_id_like_cpp(mid)))
                    .unwrap_or(0)
            },
        )
    };
    host.hub_mut()
        .set_represented_is_outdoors_like_cpp(status.outdoors);

    let in_flight = host.hub_ref().resolved_is_in_taxi_flight_like_cpp() == Some(true);
    let on_transport = host.hub_ref().player_on_transport_state_like_cpp() == Some(true);
    let is_gm = host.hub_ref().player_is_game_master_like_cpp() == Some(true);
    let new_liquid_spell_id = status
        .liquid_data
        .filter(|_| {
            (status.liquid_status
                & (Z_LIQUID_STATUS_IN_WATER_LIKE_CPP | Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP))
                != 0
        })
        .and_then(|data| {
            host.hub_ref()
                .catalogs
                .liquid_type_store
                .as_deref()
                .and_then(|s| s.get(data.entry))
                .map(|entry| (data.entry, entry.spell_id))
        });

    apply_terrain_status_transition_like_cpp(
        host,
        status.liquid_status,
        status.liquid_data,
        new_liquid_spell_id,
        in_flight,
        on_transport,
        is_gm,
        creature_spawns,
        item_guid_generator,
    )
    .await;

    Some(status)
}

/// C++ `Unit::ProcessTerrainStatusUpdate` + `Player::ProcessTerrainStatusUpdate`
/// (`Unit.cpp:3186-3217`, `Player.cpp:25240-25272`).
pub async fn process_player_terrain_status_update_like_cpp<H: CorpseHostLikeCpp>(
    host: &mut H,
    map_id: u32,
    position: Position,
    creature_spawns: &CreatureSpawnCatalogsLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
) {
    let _ = process_player_full_terrain_status_like_cpp(
        host,
        map_id,
        position,
        creature_spawns,
        item_guid_generator,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn apply_terrain_status_transition_like_cpp<H: CorpseHostLikeCpp>(
    host: &mut H,
    new_status: u32,
    new_liquid_data: Option<LiquidDataLikeCpp>,
    cur_liquid_entry_and_spell: Option<(u32, u32)>,
    in_flight: bool,
    on_transport: bool,
    is_gm: bool,
    creature_spawns: &CreatureSpawnCatalogsLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
) {
    let is_in_water = (new_status
        & (Z_LIQUID_STATUS_IN_WATER_LIKE_CPP | Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP))
        != 0;
    let catalogs = host.hub_ref().catalogs.player_stat_aura_catalogs();

    let Some((old_spell_to_remove, new_spell_to_cast)) =
        host.core().with_owned_player_mut_like_cpp(|player| {
            let (_, _, force_breath_bar) =
                PlayerStatAuraView::water_breathing_state_like_cpp(player, catalogs);
            player.gameplay_state_mut().liquid_status = new_status;
            let mt = &mut player.gameplay_state_mut().mirror_timers;
            mt.liquid_data = new_liquid_data;

            // Update `m_MirrorTimerFlags` (`Player.cpp:25245-25271`).
            mt.flags &= !(UNDERWATER_INWATER_LIKE_CPP
                | UNDERWATER_INLAVA_LIKE_CPP
                | UNDERWATER_INSLIME_LIKE_CPP
                | UNDERWATER_INDARKWATER_LIKE_CPP);

            if new_status != 0
                && let Some(data) = new_liquid_data
            {
                if (data.type_flags & LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP) != 0
                    && (new_status & Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP) != 0
                {
                    mt.flags |= UNDERWATER_INWATER_LIKE_CPP;
                }
                if (data.type_flags & LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP) != 0
                    && !in_flight
                    && !on_transport
                {
                    mt.flags |= UNDERWATER_INDARKWATER_LIKE_CPP;
                }
                if (data.type_flags & LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP) != 0
                    && (new_status & Z_LIQUID_STATUS_IN_CONTACT_LIKE_CPP) != 0
                {
                    mt.flags |= UNDERWATER_INLAVA_LIKE_CPP;
                }
                if (data.type_flags & LIQUID_HEADER_TYPE_SLIME_LIKE_CPP) != 0
                    && (new_status & Z_LIQUID_STATUS_IN_CONTACT_LIKE_CPP) != 0
                {
                    mt.flags |= UNDERWATER_INSLIME_LIKE_CPP;
                }
            }
            if force_breath_bar {
                mt.flags |= UNDERWATER_INWATER_LIKE_CPP;
            }

            // Liquid spell transition (`Unit.cpp:3198-3212`): mutate `_lastLiquid`
            // BEFORE casting to prevent recursion loops.
            let cur_entry = cur_liquid_entry_and_spell.map(|(entry, _)| entry);
            let cur_spell = cur_liquid_entry_and_spell.map_or(0, |(_, spell)| spell);
            if cur_entry != mt.last_liquid_entry {
                let remove_spell =
                    (mt.last_liquid_spell_id != 0).then_some(mt.last_liquid_spell_id);
                mt.last_liquid_entry = cur_entry;
                mt.last_liquid_spell_id = cur_spell;
                let cast_spell = (cur_spell != 0 && !is_gm).then_some(cur_spell);
                (remove_spell, cast_spell)
            } else {
                (None, None)
            }
        })
    else {
        return;
    };

    // C++ `Unit::ProcessTerrainStatusUpdate` (`Unit.cpp:3192-3195`).
    if is_in_water {
        host.remove_auras_with_interrupt_flags_like_cpp(
            SPELL_AURA_INTERRUPT_FLAG_UNDER_WATER_LIKE_CPP,
            0,
        );
    } else {
        host.remove_auras_with_interrupt_flags_like_cpp(
            SPELL_AURA_INTERRUPT_FLAG_ABOVE_WATER_LIKE_CPP,
            0,
        );
    }

    if let Some(old_spell) = old_spell_to_remove
        && let Ok(spell_id) = i32::try_from(old_spell)
    {
        let _ = host.remove_auras_due_to_spell_like_cpp(spell_id);
    }
    if let Some(new_spell) = new_spell_to_cast
        && let Ok(spell_id) = i32::try_from(new_spell)
    {
        let _ = host
            .cast_triggered_self_spell_like_cpp(
                ResurrectionOperationCatalogs {
                    item_guid_generator,
                    creature_spawns,
                    graveyards: None,
                },
                spell_id,
                None,
                None,
            )
            .await;
    }
}

/// C++ `Player::SendMirrorTimer` (`Player.cpp:597-607`, `CONNECTION_TYPE_REALM`).
fn send_mirror_timer_like_cpp(
    core: &SessionCore,
    timer: usize,
    max_value: i32,
    current_value: i32,
    regen: i32,
) {
    if max_value == DISABLED_MIRROR_TIMER_LIKE_CPP {
        if current_value != DISABLED_MIRROR_TIMER_LIKE_CPP {
            stop_mirror_timer_like_cpp(core, timer);
        }
        return;
    }
    core.send_packet_realm(&wow_packet::packets::misc::StartMirrorTimer {
        timer: timer as i32,
        value: current_value,
        max_value,
        scale: regen,
        spell_id: 0,
        paused: false,
    });
}

/// C++ `Player::StopMirrorTimer` (`Player.cpp:609-613`, `CONNECTION_TYPE_REALM`).
fn stop_mirror_timer_like_cpp(core: &SessionCore, timer: usize) {
    let _ = core.with_owned_player_mut_like_cpp(|player| {
        player.gameplay_state_mut().mirror_timers.timers[timer] = DISABLED_MIRROR_TIMER_LIKE_CPP;
    });
    core.send_packet_realm(&wow_packet::packets::misc::StopMirrorTimer {
        timer: timer as i32,
    });
}

/// C++ `Player::EnvironmentalDamage` (`Player.cpp:621-676`).
///
/// Applies `SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN` (`436`), runs
/// `CalcAbsorbResist` for `DAMAGE_LAVA` (`FIRE`) and `DAMAGE_SLIME` (`NATURE`),
/// applies native player damage/death, sends `SMSG_ENVIRONMENTAL_DAMAGE_LOG`
/// (`REALM`), and fires `CriteriaTypeLikeCpp::DieFromEnvironmentalDamage` (`26`)
/// on lethal environmental death.
pub async fn apply_environmental_damage_like_cpp<H: CorpseHostLikeCpp>(
    host: &mut H,
    damage_type: u8,
    base_damage: u32,
    catalogs: CorpseLifecycleCatalogsLikeCpp<'_>,
) -> u32 {
    let Some(damage_control) = host.hub_ref().resolved_player_damage_control_like_cpp() else {
        return 0;
    };
    let Some((_, _, is_alive)) = host.hub_ref().resolved_player_vitals_like_cpp() else {
        return 0;
    };
    if !is_alive
        || host.hub_ref().player_is_game_master_like_cpp() == Some(true)
        || damage_control.cheat_god
        || damage_control.environmental_damage_immune
    {
        return 0;
    }
    let Some(player_guid) = host.player_guid() else {
        return 0;
    };

    let scaled = host
        .hub_ref()
        .apply_environmental_damage_taken_auras_like_cpp(base_damage);

    // C++ `Player.cpp:631-645`: school absorb/resist for LAVA (Fire) & SLIME (Nature).
    let (post_absorb_damage, absorbed, resisted) = match damage_type {
        DAMAGE_LAVA_LIKE_CPP | DAMAGE_SLIME_LIKE_CPP => {
            let school_mask = if damage_type == DAMAGE_LAVA_LIKE_CPP {
                SPELL_SCHOOL_MASK_FIRE_LIKE_CPP
            } else {
                SPELL_SCHOOL_MASK_NATURE_LIKE_CPP
            };
            let Some((rem, abs, mana_changed)) =
                host.core().with_owned_player_mut_like_cpp(|player| {
                    let mut mana = u32::try_from(player.unit().data().power[0]).unwrap_or(0);
                    let initial_mana = mana;
                    let (final_dmg, absorbed, _) = player
                        .unit_mut()
                        .subsystems_mut()
                        .auras
                        .apply_incoming_damage_mitigation_and_absorbs_like_cpp(
                            school_mask,
                            scaled,
                            &mut mana,
                        );
                    let changed = if mana != initial_mana {
                        player
                            .unit_mut()
                            .set_power(wow_constants::PowerType::Mana, mana as i32);
                        Some(mana as i32)
                    } else {
                        None
                    };
                    (final_dmg, absorbed, changed)
                })
            else {
                return 0;
            };
            if let Some(new_mana) = mana_changed {
                host.send_player_power_update_like_cpp(
                    player_guid,
                    wow_constants::PowerType::Mana,
                    new_mana,
                );
            }
            (rem, abs, 0_u32)
        }
        _ => (scaled, 0_u32, 0_u32),
    };

    let (applied_damage, killed) = if post_absorb_damage > 0 {
        let Ok(result) = host
            .apply_native_player_damage_like_cpp(
                post_absorb_damage,
                wow_entities::PlayerDeathOperationContext::new(player_guid, false),
                catalogs.creature_spawns,
                catalogs.item_guid_generator,
            )
            .await
        else {
            return 0;
        };
        host.sync_player_registry_state_like_cpp();
        (result.applied_damage, result.killed)
    } else {
        (0, false)
    };

    host.core().send_environmental_damage_log_like_cpp(
        player_guid,
        damage_type,
        post_absorb_damage,
        resisted,
        absorbed,
    );

    if killed || host.hub_ref().resolved_player_is_alive_like_cpp() == Some(false) {
        if damage_type == DAMAGE_FALL_LIKE_CPP {
            let loss_rate = host
                .hub_ref()
                .config
                .durability_loss_on_death_rate_like_cpp();
            host.apply_represented_durability_loss_all_like_cpp(f64::from(loss_rate), false);
            host.core()
                .send_packet_realm(&wow_packet::packets::misc::DurabilityDamageDeath {
                    percent: (loss_rate * 100.0) as i32,
                });
        }
        let _ = host
            .hub_ref()
            .update_achievement_criteria_with_asset_like_cpp(
                CriteriaTypeLikeCpp::DieFromEnvironmentalDamage,
                u32::from(damage_type),
                1,
            );
    }

    applied_damage
}

/// C++ `Player::HandleDrowning` (`Player.cpp:723-851`).
///
/// Advances Breath, Fatigue, and Lava timers for `diff_ms`, sends `StartMirrorTimer`
/// / `StopMirrorTimer` on `CONNECTION_TYPE_REALM`, applies drowning/exhausted/lava
/// environmental damage, and teleports exhausted ghosts via `repop_at_graveyard_like_cpp`.
pub async fn tick_player_drowning_and_hazards_like_cpp<H: CorpseHostLikeCpp>(
    host: &mut H,
    diff_ms: u32,
    catalogs: CorpseLifecycleCatalogsLikeCpp<'_>,
) {
    if diff_ms == 0 {
        return;
    }
    let is_gm = host.hub_ref().player_is_game_master_like_cpp() == Some(true);
    let aura_catalogs = host.hub_ref().catalogs.player_stat_aura_catalogs();

    #[derive(Default)]
    struct HazardTickActions {
        send_mirror: Vec<(usize, i32, i32, i32)>,
        stop_mirror: Vec<usize>,
        damage_ticks: Vec<(u8, u32)>,
        repop_ghost: bool,
    }

    let Some(actions) = host.core().with_owned_player_mut_like_cpp(|player| {
        if player.gameplay_state().mirror_timers.flags == 0 {
            return HazardTickActions::default();
        }
        let is_alive = player.unit().is_alive();
        let is_ghost = player.has_player_flag(PLAYER_FLAGS_GHOST_LIKE_CPP);
        let max_health = player
            .unit()
            .data()
            .max_health
            .clamp(1, u64::from(u32::MAX)) as u32;
        let (has_wb_82, mod_wb_155, _) =
            PlayerStatAuraView::water_breathing_state_like_cpp(player, aura_catalogs);
        let breath_max = mirror_timer_max_ms_like_cpp(
            MIRROR_TIMER_BREATH_LIKE_CPP,
            is_alive,
            is_gm,
            has_wb_82,
            mod_wb_155,
        );
        let fatigue_max = mirror_timer_max_ms_like_cpp(
            MIRROR_TIMER_FATIGUE_LIKE_CPP,
            is_alive,
            is_gm,
            has_wb_82,
            mod_wb_155,
        );
        let fire_max = mirror_timer_max_ms_like_cpp(
            MIRROR_TIMER_FIRE_LIKE_CPP,
            is_alive,
            is_gm,
            has_wb_82,
            mod_wb_155,
        );
        let time_diff = diff_ms.min(i32::MAX as u32) as i32;
        let mt = &mut player.gameplay_state_mut().mirror_timers;
        let mut out = HazardTickActions::default();

        // 1) Breath (`UNDERWATER_INWATER`, `Player.cpp:743-775`).
        if (mt.flags & UNDERWATER_INWATER_LIKE_CPP) != 0 {
            if mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP] == DISABLED_MIRROR_TIMER_LIKE_CPP {
                mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP] = breath_max;
                out.send_mirror
                    .push((MIRROR_TIMER_BREATH_LIKE_CPP, breath_max, breath_max, -1));
            } else {
                mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP] =
                    mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP].saturating_sub(time_diff);
                if mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP] < 0 {
                    mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP] += 1_000;
                    out.damage_ticks.push((
                        DAMAGE_DROWNING_LIKE_CPP,
                        compute_environmental_hazard_damage_like_cpp(
                            max_health,
                            DAMAGE_DROWNING_LIKE_CPP,
                        ),
                    ));
                } else if (mt.flags_last & UNDERWATER_INWATER_LIKE_CPP) == 0 {
                    out.send_mirror.push((
                        MIRROR_TIMER_BREATH_LIKE_CPP,
                        breath_max,
                        mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP],
                        -1,
                    ));
                }
            }
        } else if mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP] != DISABLED_MIRROR_TIMER_LIKE_CPP {
            mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP] = mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP]
                .saturating_add(10_i32.saturating_mul(time_diff));
            if mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP] >= breath_max || !is_alive {
                mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP] = DISABLED_MIRROR_TIMER_LIKE_CPP;
                out.stop_mirror.push(MIRROR_TIMER_BREATH_LIKE_CPP);
            } else if (mt.flags_last & UNDERWATER_INWATER_LIKE_CPP) != 0 {
                out.send_mirror.push((
                    MIRROR_TIMER_BREATH_LIKE_CPP,
                    breath_max,
                    mt.timers[MIRROR_TIMER_BREATH_LIKE_CPP],
                    10,
                ));
            }
        }

        // 2) Fatigue (`UNDERWATER_INDARKWATER`, `Player.cpp:778-813`).
        if (mt.flags & UNDERWATER_INDARKWATER_LIKE_CPP) != 0 {
            if mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP] == DISABLED_MIRROR_TIMER_LIKE_CPP {
                mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP] = fatigue_max;
                out.send_mirror
                    .push((MIRROR_TIMER_FATIGUE_LIKE_CPP, fatigue_max, fatigue_max, -1));
            } else {
                mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP] =
                    mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP].saturating_sub(time_diff);
                if mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP] < 0 {
                    mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP] += 1_000;
                    if is_alive {
                        out.damage_ticks.push((
                            DAMAGE_EXHAUSTED_LIKE_CPP,
                            compute_environmental_hazard_damage_like_cpp(
                                max_health,
                                DAMAGE_EXHAUSTED_LIKE_CPP,
                            ),
                        ));
                    } else if is_ghost {
                        out.repop_ghost = true;
                    }
                } else if (mt.flags_last & UNDERWATER_INDARKWATER_LIKE_CPP) == 0 {
                    out.send_mirror.push((
                        MIRROR_TIMER_FATIGUE_LIKE_CPP,
                        fatigue_max,
                        mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP],
                        -1,
                    ));
                }
            }
        } else if mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP] != DISABLED_MIRROR_TIMER_LIKE_CPP {
            mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP] = mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP]
                .saturating_add(10_i32.saturating_mul(time_diff));
            if mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP] >= fatigue_max || !is_alive {
                mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP] = DISABLED_MIRROR_TIMER_LIKE_CPP;
                out.stop_mirror.push(MIRROR_TIMER_FATIGUE_LIKE_CPP);
            } else if (mt.flags_last & UNDERWATER_INDARKWATER_LIKE_CPP) != 0 {
                out.send_mirror.push((
                    MIRROR_TIMER_FATIGUE_LIKE_CPP,
                    fatigue_max,
                    mt.timers[MIRROR_TIMER_FATIGUE_LIKE_CPP],
                    10,
                ));
            }
        }

        // 3) Lava (`UNDERWATER_INLAVA`, `Player.cpp:815-838`): no StartMirrorTimer;
        // skipped when `_lastLiquid->SpellID != 0`; Slime intentionally skipped like TC 3.4.3.
        if (mt.flags & UNDERWATER_INLAVA_LIKE_CPP) != 0 && mt.last_liquid_spell_id == 0 {
            if mt.timers[MIRROR_TIMER_FIRE_LIKE_CPP] == DISABLED_MIRROR_TIMER_LIKE_CPP {
                mt.timers[MIRROR_TIMER_FIRE_LIKE_CPP] = fire_max;
            } else {
                mt.timers[MIRROR_TIMER_FIRE_LIKE_CPP] =
                    mt.timers[MIRROR_TIMER_FIRE_LIKE_CPP].saturating_sub(time_diff);
                if mt.timers[MIRROR_TIMER_FIRE_LIKE_CPP] < 0 {
                    mt.timers[MIRROR_TIMER_FIRE_LIKE_CPP] += 1_000;
                    out.damage_ticks.push((
                        DAMAGE_LAVA_LIKE_CPP,
                        compute_environmental_hazard_damage_like_cpp(
                            max_health,
                            DAMAGE_LAVA_LIKE_CPP,
                        ),
                    ));
                }
            }
        } else {
            mt.timers[MIRROR_TIMER_FIRE_LIKE_CPP] = DISABLED_MIRROR_TIMER_LIKE_CPP;
        }

        // 4) Recheck `UNDERWATER_EXIST_TIMERS` (`Player.cpp:840-850`).
        mt.flags &= !UNDERWATER_EXIST_TIMERS_LIKE_CPP;
        for i in 0..MAX_MIRROR_TIMERS_LIKE_CPP {
            if mt.timers[i] != DISABLED_MIRROR_TIMER_LIKE_CPP {
                mt.flags |= UNDERWATER_EXIST_TIMERS_LIKE_CPP;
                break;
            }
        }
        mt.flags_last = mt.flags;
        out
    }) else {
        return;
    };

    for (timer, max_val, cur_val, regen) in actions.send_mirror {
        send_mirror_timer_like_cpp(host.core(), timer, max_val, cur_val, regen);
    }
    for timer in actions.stop_mirror {
        host.core()
            .send_packet_realm(&wow_packet::packets::misc::StopMirrorTimer {
                timer: timer as i32,
            });
    }
    for (damage_type, dmg) in actions.damage_ticks {
        let _ = apply_environmental_damage_like_cpp(host, damage_type, dmg, catalogs).await;
    }
    if actions.repop_ghost {
        crate::repop_at_graveyard_like_cpp(host, catalogs).await;
    }
}

/// Combined Player recovery timer step: C++ `Player::Update` `m_deathTimer`
/// followed by `Player::HandleDrowning` (`Player.cpp:1101-1125`).
pub async fn tick_player_death_and_hazards_like_cpp<H: CorpseHostLikeCpp>(
    host: &mut H,
    diff_ms: u32,
    catalogs: CorpseLifecycleCatalogsLikeCpp<'_>,
) {
    crate::tick_player_death_timer(host, diff_ms, catalogs).await;
    if host.core().player_is_strictly_in_world_like_cpp() {
        tick_player_drowning_and_hazards_like_cpp(host, diff_ms, catalogs).await;
    }
}
