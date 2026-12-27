// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production world-loop driver for live Guardian, Minion, and Puppet summons
//! (`Guardian`, `Minion::setDeathState`, `Puppet::Update`, `TemporarySummon.cpp:452-584`,
//! Wave P2.201 / `#48`).
//!
//! Hooked into `deliver_admitted_creature_lifecycle_talks_like_cpp` beside
//! `totem_ai_tick` and `pet_ai_world_tick` so every admitted map tick advances:
//! - Puppet death teardown (`remove_charmed_by_on_map_like_cpp` + `UnSummon`);
//! - Guardian death sibling promotion (`Minion::setDeathState`, `TemporarySummon.cpp:473-493`);
//! - Aggressive/defensive target acquisition (owner's target -> nearest hostile within 25 yd);
//! - Guardian spell casting (`spells()[0]` with `bonus_spell_damage`: Water Elemental,
//!   Mirror Image, Ebon Gargoyle, Fire Elemental);
//! - Melee chase & swings (`AttackerStateUpdate`, `MonsterMove`, `HealthUpdate`, threat)
//!   with class hooks for Shadowfiend (`19668` Mana Leech 5%), Feral Spirit (`29264` Spirit
//!   Hunt `58877` 150% wolf+owner heal), and Bloodworms (`28017` 150% owner heal);
//! - Out-of-combat follow beside owner.
//! All packets are delivered strictly outside `MapManager` locks.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use wow_constants::{DeathState, PowerType};
use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::FactionTemplateStore;
use wow_data::spell::spell_effect_types;
use wow_entities::{PhaseShift, ReactState, Unit};
use wow_map::Map;
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{
    AttackerStateUpdate, HIT_INFO_AFFECTS_VICTIM, HealthUpdate, PowerUpdate, SAttackStop,
    SpellEnergizeLog, SpellNonMeleeDamageLog,
};
use wow_packet::packets::movement::MonsterMove;
use wow_packet::packets::spell::{SpellCastVisual, SpellGoPkt, SpellTargetData};
use wow_world_core::entity_update_bridge::unit_values_update_to_update_object;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_core::session::game_time_ms_like_cpp;
use wow_world_entities::PendingControlPacketLikeCpp;

use crate::creature_area_aura_tick::{
    AreaAuraBroadcastLikeCpp, deliver_area_aura_broadcasts_like_cpp, units_are_hostile_like_cpp,
};
use crate::creature_spell_effects::{
    apply_creature_spell_damage_mitigation_like_cpp, calc_creature_spell_effect_value_like_cpp,
};
use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::pet_ai_tick::{
    PET_DEFAULT_RUN_SPEED_LIKE_CPP, PET_DEFAULT_SWING_MS_LIKE_CPP, PET_FOLLOW_ANGLE_LIKE_CPP,
    PET_FOLLOW_DIST_LIKE_CPP, PET_FOLLOW_HYSTERESIS_DIST_LIKE_CPP,
    PET_MAX_FOLLOW_TELEPORT_DIST_LIKE_CPP, PET_MELEE_REACH_LIKE_CPP,
    compute_pet_follow_position_like_cpp, step_position_toward_like_cpp,
};
use crate::smart_script_pending_casts::next_smart_cast_guid_like_cpp;

static NEXT_GUARDIAN_SPLINE_ID: AtomicU32 = AtomicU32::new(850_000);

const GUARDIAN_AGGRO_RANGE_LIKE_CPP: f32 = 25.0;
const GUARDIAN_LEASH_RANGE_LIKE_CPP: f32 = 60.0;
const GUARDIAN_DEFAULT_SPELL_RANGE_LIKE_CPP: f32 = 30.0;
const SPELL_GO_FLAG_DEFAULT_LIKE_CPP: u32 = 0x0000_0100;

const NPC_SHADOWFIEND_LIKE_CPP: u32 = 19_668;
const NPC_BLOODWORM_LIKE_CPP: u32 = 28_017;
const NPC_FERAL_SPIRIT_LIKE_CPP: u32 = 29_264;
const SPELL_SHADOWFIEND_MANA_LEECH_LIKE_CPP: i32 = 28_305;
const SPELL_SPIRIT_HUNT_LIKE_CPP: i32 = 58_877;

/// Production entry point called from `deliver_admitted_creature_lifecycle_talks_like_cpp`:
/// advances all live guardians, minions, and puppets across canonical maps by `diff_ms`.
pub fn tick_live_guardians_on_maps_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    tick_live_guardians_on_maps_with_stores_like_cpp(
        catalogs,
        None,
        None,
        manager,
        registry,
        group_for_player,
        diff_ms,
        dirty_maps,
    )
}

/// Deterministic sibling accepting optional `FactionTemplateStore` and `SpellRangeStore`.
#[allow(clippy::too_many_arguments)]
pub fn tick_live_guardians_on_maps_with_stores_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    faction_templates: Option<&FactionTemplateStore>,
    spell_range_store: Option<&wow_data::SpellRangeStore>,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }

    let mut broadcasts: Vec<AreaAuraBroadcastLikeCpp> = Vec::new();
    let mut control_packets: Vec<PendingControlPacketLikeCpp> = Vec::new();
    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();
    let spell_store = catalogs.spell_store.as_deref();
    let diff_store = catalogs.difficulty_store.as_deref();
    let recipients = registry.creature_text_recipients(group_for_player);

    {
        let Ok(mut map_guard) = manager.lock() else {
            return 0;
        };
        map_guard.do_for_all_maps_mut(|managed| {
            let Ok(map_id) = u16::try_from(managed.map_id()) else {
                return;
            };
            let instance_id = managed.instance_id();
            let map_difficulty_id = managed.difficulty() as u8;
            let map = managed.map_mut();

            for r in &recipients {
                if r.is_in_world
                    && r.map_id == map_id
                    && r.instance_id == instance_id
                    && let Some(p) = map.get_typed_player(r.guid)
                {
                    recipient_phases.insert(r.guid, p.unit().world().phase_shift().clone());
                }
            }

            let mut guardian_guids: Vec<ObjectGuid> = map
                .typed_combat_unit_guids_like_cpp()
                .into_iter()
                .filter(|g| {
                    g.is_creature()
                        && map.get_typed_creature(*g).is_some_and(|c| {
                            !c.is_totem_unit_type_like_cpp()
                                && c.runtime_like_cpp().guardian_runtime_like_cpp.is_some()
                        })
                })
                .collect();
            if guardian_guids.is_empty() {
                return;
            }
            guardian_guids.sort_by_key(ObjectGuid::to_raw_bytes);

            let mut map_dirty = false;
            for guid in guardian_guids {
                let Some((rt, entry, is_alive, react_state, pos, phase, faction, level, spell0)) =
                    map.get_typed_creature(guid).and_then(|c| {
                        let rt = c.runtime_like_cpp().guardian_runtime_like_cpp?;
                        Some((
                            rt,
                            c.entry(),
                            c.is_alive(),
                            c.react_state(),
                            c.position(),
                            c.unit().world().phase_shift().clone(),
                            c.faction(),
                            c.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8,
                            c.spells()[0],
                        ))
                    })
                else {
                    continue;
                };

                // 1. Puppet death (`Puppet::Update`, `TemporarySummon.cpp:572-584`).
                if rt.is_puppet {
                    if !is_alive {
                        if let Some(out) = wow_world_entities::remove_charmed_by_on_map_like_cpp(
                            map,
                            guid,
                            Some(rt.owner_guid),
                        ) {
                            control_packets.extend(out.packets);
                        }
                        unlink_dead_guardian_from_owner_like_cpp(map, rt.owner_guid, guid, entry);
                        let _ = map.remove_from_map_like_cpp(guid, true);
                        map_dirty = true;
                    }
                    continue;
                }

                // 2. Guardian death sibling promotion (`Minion::setDeathState`, `TemporarySummon.cpp:473-493`).
                if !is_alive {
                    unlink_dead_guardian_from_owner_like_cpp(map, rt.owner_guid, guid, entry);
                    continue;
                }

                // 3. Owner dead/absent unsummon (`Guardian` follows owner lifecycle).
                let Some((owner_pos, owner_alive, owner_attacking)) =
                    owner_state_on_map(map, rt.owner_guid)
                else {
                    continue;
                };
                if !owner_alive {
                    unlink_dead_guardian_from_owner_like_cpp(map, rt.owner_guid, guid, entry);
                    let _ = map.remove_from_map_like_cpp(guid, true);
                    map_dirty = true;
                    continue;
                }

                if react_state == ReactState::Passive {
                    continue;
                }

                // Decrement swing & spell cooldown timers.
                let (cast_ready, swing_ready, min_dmg, max_dmg, swing_interval_ms, current_victim) = {
                    let Some(c) = map.get_typed_creature_mut(guid) else {
                        continue;
                    };
                    let cd_ready = if let Some(grt) =
                        c.runtime_like_cpp_mut().guardian_runtime_like_cpp.as_mut()
                    {
                        if grt.cast_cooldown_ms <= diff_ms {
                            grt.cast_cooldown_ms = 0;
                            true
                        } else {
                            grt.cast_cooldown_ms -= diff_ms;
                            false
                        }
                    } else {
                        false
                    };
                    let cur_sw = c.ai_ownership().swing_timer_ms.saturating_sub(u64::from(diff_ms));
                    c.ai_ownership_mut().swing_timer_ms = cur_sw;
                    let interval = c.unit().base_attack_speed()[0].max(500);
                    let (lo, hi) = (c.ai_ownership().min_damage.max(1), c.ai_ownership().max_damage.max(1));
                    (
                        cd_ready,
                        cur_sw == 0,
                        lo,
                        hi.max(lo),
                        interval,
                        c.unit().attacking(),
                    )
                };

                let owner_group = rt
                    .owner_guid
                    .is_player()
                    .then(|| group_for_player(rt.owner_guid))
                    .flatten();

                // 4. Target validation / acquisition (`PetAI::SelectNextTarget`).
                let victim_guid = select_guardian_victim_like_cpp(
                    map,
                    guid,
                    rt.owner_guid,
                    owner_group,
                    current_victim,
                    owner_attacking,
                    pos,
                    &phase,
                    faction,
                    faction_templates,
                    group_for_player,
                );

                if victim_guid != current_victim {
                    if let Some(c) = map.get_typed_creature_mut(guid) {
                        if let Some(v) = victim_guid {
                            c.unit_mut().set_attacking(Some(v));
                            c.unit_mut().set_target(v);
                        } else {
                            c.combat_stop();
                        }
                    }
                    if victim_guid.is_none()
                        && let Some(prev) = current_victim
                    {
                        broadcasts.push(AreaAuraBroadcastLikeCpp {
                            map_id,
                            instance_id,
                            origin: pos,
                            phase: phase.clone(),
                            direct_player: None,
                            bytes: SAttackStop {
                                attacker: guid,
                                victim: prev,
                                now_dead: true,
                            }
                            .to_bytes(),
                        });
                    }
                }

                let Some(victim_guid) = victim_guid else {
                    // 5. Out-of-combat follow beside owner (`PetAI.cpp`).
                    let follow_pos = compute_pet_follow_position_like_cpp(
                        owner_pos,
                        PET_FOLLOW_DIST_LIKE_CPP,
                        PET_FOLLOW_ANGLE_LIKE_CPP,
                    );
                    let dist = pos.distance(&follow_pos);
                    if dist > PET_FOLLOW_HYSTERESIS_DIST_LIKE_CPP {
                        let teleport = dist > PET_MAX_FOLLOW_TELEPORT_DIST_LIKE_CPP;
                        let next_pos = if teleport {
                            follow_pos
                        } else {
                            let step = PET_DEFAULT_RUN_SPEED_LIKE_CPP * (diff_ms as f32 / 1000.0);
                            step_position_toward_like_cpp(pos, follow_pos, step)
                        };
                        if let Some(c) = map.get_typed_creature_mut(guid) {
                            c.unit_mut().world_mut().relocate(next_pos);
                        }
                        let move_time = if teleport {
                            0
                        } else {
                            ((pos.distance(&next_pos) / PET_DEFAULT_RUN_SPEED_LIKE_CPP) * 1000.0)
                                .clamp(50.0, 5000.0) as u32
                        };
                        let spline_id = NEXT_GUARDIAN_SPLINE_ID.fetch_add(1, Ordering::Relaxed);
                        broadcasts.push(AreaAuraBroadcastLikeCpp {
                            map_id,
                            instance_id,
                            origin: next_pos,
                            phase: phase.clone(),
                            direct_player: None,
                            bytes: MonsterMove::single_destination(
                                guid, pos, spline_id, move_time, 0, next_pos,
                            )
                            .to_bytes(),
                        });
                    }
                    continue;
                };

                let Some(victim_pos) =
                    unit_ref_on_map(map, victim_guid).map(|u| u.world().position())
                else {
                    continue;
                };
                let dist_to_victim = pos.distance(&victim_pos);

                // 6. Ranged / Spell cast (`spells()[0]`, applying `Guardian::m_bonusSpellDamage`).
                if spell0 != 0
                    && cast_ready
                    && let Ok(spell_id) = i32::try_from(spell0)
                    && let Some(spell_info) = spell_store.and_then(|s| s.get(spell_id))
                {
                    let spell_range = resolve_guardian_spell_range_like_cpp(
                        spell_id,
                        map_difficulty_id,
                        spell_store,
                        diff_store,
                        spell_range_store,
                    );
                    if dist_to_victim <= spell_range {
                        if let Some(c) = map.get_typed_creature_mut(guid)
                            && let Some(grt) =
                                c.runtime_like_cpp_mut().guardian_runtime_like_cpp.as_mut()
                        {
                            grt.cast_cooldown_ms = spell_info.cast_time_ms.max(1_500);
                        }
                        execute_guardian_spell_hit_like_cpp(
                            map,
                            map_id,
                            instance_id,
                            map_difficulty_id,
                            guid,
                            pos,
                            &phase,
                            level,
                            rt.bonus_spell_damage,
                            victim_guid,
                            spell_id,
                            spell_info,
                            spell_store,
                            diff_store,
                            &mut broadcasts,
                        );
                        continue;
                    }
                }

                // 7. Melee chase or swing (`DoMeleeAttackIfReady`).
                if dist_to_victim > PET_MELEE_REACH_LIKE_CPP {
                    let step = PET_DEFAULT_RUN_SPEED_LIKE_CPP * (diff_ms as f32 / 1000.0);
                    let next_pos = step_position_toward_like_cpp(pos, victim_pos, step);
                    if let Some(c) = map.get_typed_creature_mut(guid) {
                        c.unit_mut().world_mut().relocate(next_pos);
                    }
                    let move_time = ((pos.distance(&next_pos) / PET_DEFAULT_RUN_SPEED_LIKE_CPP)
                        * 1000.0)
                        .clamp(50.0, 5000.0) as u32;
                    let spline_id = NEXT_GUARDIAN_SPLINE_ID.fetch_add(1, Ordering::Relaxed);
                    broadcasts.push(AreaAuraBroadcastLikeCpp {
                        map_id,
                        instance_id,
                        origin: next_pos,
                        phase: phase.clone(),
                        direct_player: None,
                        bytes: MonsterMove::single_destination(
                            guid, pos, spline_id, move_time, 0, next_pos,
                        )
                        .to_bytes(),
                    });
                } else if swing_ready {
                    let dmg = ((u64::from(min_dmg) + u64::from(max_dmg)) / 2)
                        .max(1)
                        .min(u64::from(u32::MAX)) as u32;
                    if let Some(c) = map.get_typed_creature_mut(guid) {
                        c.ai_ownership_mut().swing_timer_ms =
                            u64::from(swing_interval_ms.max(PET_DEFAULT_SWING_MS_LIKE_CPP / 2));
                    }
                    execute_guardian_melee_hit_like_cpp(
                        map,
                        map_id,
                        instance_id,
                        guid,
                        entry,
                        rt.owner_guid,
                        pos,
                        &phase,
                        victim_guid,
                        dmg,
                        &mut broadcasts,
                        &mut control_packets,
                    );
                }
            }

            if map_dirty && !dirty_maps.contains(&(map_id, instance_id)) {
                dirty_maps.push((map_id, instance_id));
            }
        });
    }

    let mut delivered = deliver_area_aura_broadcasts_like_cpp(
        &broadcasts,
        &recipients,
        &recipient_phases,
        registry,
    );
    for pkt in &control_packets {
        if let Some(reg) = recipients.iter().find(|r| r.guid == pkt.recipient_guid) {
            let res = if pkt.realm_connection {
                registry.try_send_current_realm_packet(reg.registration, pkt.bytes.clone())
            } else {
                registry.try_send_current_packet(reg.registration, pkt.bytes.clone())
            };
            if res.is_ok() {
                delivered += 1;
            }
        }
    }
    delivered
}

/// C++ `Minion::setDeathState` (`TemporarySummon.cpp:473-493`) & `Minion::RemoveFromWorld`:
/// removes `dead_guid` from `owner.controlled_guids` and promotes an alive sibling with the
/// same creature entry to `owner.m_minionGUID` when the active minion died.
pub(crate) fn unlink_dead_guardian_from_owner_like_cpp(
    map: &mut Map,
    owner_guid: ObjectGuid,
    dead_guid: ObjectGuid,
    entry: u32,
) {
    let was_active_minion = if owner_guid.is_player() {
        map.get_typed_player_mut(owner_guid).is_some_and(|p| {
            p.unit_mut()
                .subsystems_mut()
                .control
                .controlled_guids
                .remove(&dead_guid);
            p.unit().minion_guid_like_cpp() == Some(dead_guid)
        })
    } else if owner_guid.is_creature() {
        map.get_typed_creature_mut(owner_guid).is_some_and(|c| {
            c.unit_mut()
                .subsystems_mut()
                .control
                .controlled_guids
                .remove(&dead_guid);
            c.unit().minion_guid_like_cpp() == Some(dead_guid)
        })
    } else {
        false
    };

    if !was_active_minion {
        return;
    }

    let replacement = {
        let controlled: Vec<ObjectGuid> = unit_ref_on_map(map, owner_guid)
            .map(|u| {
                u.subsystems()
                    .control
                    .controlled_guids
                    .iter()
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        controlled.into_iter().find(|&g| {
            g != dead_guid
                && g.is_creature()
                && map
                    .get_typed_creature(g)
                    .is_some_and(|c| c.entry() == entry && c.is_alive())
        })
    };

    if let Some(owner) = unit_mut_on_map(map, owner_guid) {
        owner.set_minion_guid_like_cpp(replacement);
    }
}

fn unit_ref_on_map(map: &Map, guid: ObjectGuid) -> Option<&Unit> {
    if guid.is_player() {
        map.get_typed_player(guid).map(|p| p.unit())
    } else if guid.is_pet() {
        map.get_typed_pet(guid).map(|p| p.creature().unit())
    } else if guid.is_creature() {
        map.get_typed_creature(guid).map(|c| c.unit())
    } else {
        None
    }
}

fn unit_mut_on_map(map: &mut Map, guid: ObjectGuid) -> Option<&mut Unit> {
    if guid.is_player() {
        map.get_typed_player_mut(guid).map(|p| p.unit_mut())
    } else if guid.is_pet() {
        map.get_typed_pet_mut(guid)
            .map(|p| p.creature_mut().unit_mut())
    } else if guid.is_creature() {
        map.get_typed_creature_mut(guid).map(|c| c.unit_mut())
    } else {
        None
    }
}

fn owner_state_on_map(
    map: &Map,
    owner_guid: ObjectGuid,
) -> Option<(Position, bool, Option<ObjectGuid>)> {
    unit_ref_on_map(map, owner_guid).map(|u| (u.world().position(), u.is_alive(), u.attacking()))
}

fn resolve_guardian_spell_range_like_cpp(
    spell_id: i32,
    difficulty_id: u8,
    spell_store: Option<&wow_data::SpellStore>,
    diff_store: Option<&wow_data::DifficultyStore>,
    spell_range_store: Option<&wow_data::SpellRangeStore>,
) -> f32 {
    if let Some(range_store) = spell_range_store
        && let Some(idx) = spell_store
            .and_then(|s| {
                s.range_index_for_difficulty_like_cpp(spell_id, difficulty_id, diff_store)
            })
            .filter(|&i| i != 0)
        && let Some(entry) = range_store.get(u32::from(idx))
    {
        let r = entry.range_max[0].max(entry.range_max[1]);
        if r > 0.0 {
            return r;
        }
    }
    GUARDIAN_DEFAULT_SPELL_RANGE_LIKE_CPP
}

#[allow(clippy::too_many_arguments)]
fn select_guardian_victim_like_cpp(
    map: &Map,
    guardian_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    owner_group: Option<ObjectGuid>,
    current_victim: Option<ObjectGuid>,
    owner_attacking: Option<ObjectGuid>,
    pos: Position,
    phase: &PhaseShift,
    faction: u32,
    faction_templates: Option<&FactionTemplateStore>,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> Option<ObjectGuid> {
    let is_valid = |cand: ObjectGuid, max_dist: f32| -> Option<f32> {
        if cand.is_empty() || cand == guardian_guid || cand == owner_guid {
            return None;
        }
        let unit = unit_ref_on_map(map, cand)?;
        if !unit.is_alive() || !unit.world().object().is_in_world() {
            return None;
        }
        if !unit.world().phase_shift().can_see(phase) {
            return None;
        }
        if cand.is_player() && owner_group.is_some() && group_for_player(cand) == owner_group {
            return None;
        }
        if unit.subsystems().control.owner_guid == Some(owner_guid) {
            return None;
        }
        let cand_faction = unit.data().faction_template.max(0) as u32;
        if !units_are_hostile_like_cpp(faction, cand_faction, faction_templates) {
            return None;
        }
        let d = pos.distance(&unit.world().position());
        (d <= max_dist).then_some(d)
    };

    if let Some(cur) = current_victim
        && is_valid(cur, GUARDIAN_LEASH_RANGE_LIKE_CPP).is_some()
    {
        return Some(cur);
    }
    if let Some(oa) = owner_attacking
        && is_valid(oa, GUARDIAN_LEASH_RANGE_LIKE_CPP).is_some()
    {
        return Some(oa);
    }

    let mut best: Option<(f32, ObjectGuid)> = None;
    for cand in map.typed_combat_unit_guids_like_cpp() {
        if let Some(d) = is_valid(cand, GUARDIAN_AGGRO_RANGE_LIKE_CPP) {
            let replace = match best {
                None => true,
                Some((bd, bg)) => {
                    d < bd - 1e-4
                        || ((d - bd).abs() <= 1e-4 && cand.to_raw_bytes() < bg.to_raw_bytes())
                }
            };
            if replace {
                best = Some((d, cand));
            }
        }
    }
    best.map(|(_, g)| g)
}

#[allow(clippy::too_many_arguments)]
fn execute_guardian_spell_hit_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    difficulty_id: u8,
    guardian_guid: ObjectGuid,
    guardian_pos: Position,
    guardian_phase: &PhaseShift,
    guardian_level: u8,
    bonus_spell_damage: i32,
    victim_guid: ObjectGuid,
    spell_id: i32,
    spell_info: &wow_data::SpellInfo,
    spell_store: Option<&wow_data::SpellStore>,
    diff_store: Option<&wow_data::DifficultyStore>,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) {
    let cast_id = next_smart_cast_guid_like_cpp(0, map_id, spell_id);
    let school_mask = spell_store
        .and_then(|s| s.school_mask_for_difficulty_like_cpp(spell_id, difficulty_id, diff_store))
        .unwrap_or(1);
    let base_dmg = spell_info
        .effects()
        .iter()
        .filter(|e| {
            matches!(
                e.effect,
                spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_HEALTH_LEECH
            )
        })
        .map(|e| calc_creature_spell_effect_value_like_cpp(e, 0, 0).max(0) as u32)
        .sum::<u32>()
        .max(spell_info.effect_base_points.max(0) as u32)
        .saturating_add(bonus_spell_damage.max(0) as u32);
    if base_dmg == 0 {
        return;
    }

    let (victim_pos, victim_phase, final_dmg, overkill, absorbed, resisted, values_update_bytes) =
        if victim_guid.is_creature()
            && let Some(c) = map.get_typed_creature_mut(victim_guid)
            && c.is_alive()
        {
            let vpos = c.position();
            let vphase = c.unit().world().phase_shift().clone();
            let armor = c.combat_log_stats_like_cpp().armor.max(0);
            let res = apply_creature_spell_damage_mitigation_like_cpp(
                c.unit_mut(),
                armor,
                [0; 7],
                guardian_level,
                u32::from(school_mask),
                0,
                false,
                base_dmg,
            );
            let cur_hp = c.current_health();
            let ok = u64::from(res.final_damage)
                .saturating_sub(cur_hp)
                .min(u64::from(u32::MAX)) as u32;
            if res.final_damage > 0 {
                let died = c.take_damage_before_death_state_like_cpp(res.final_damage);
                if died {
                    c.unit_mut().set_death_state(DeathState::JustDied);
                    c.combat_stop();
                } else {
                    c.unit_mut()
                        .subsystems_mut()
                        .combat
                        .add_threat(guardian_guid, res.final_damage as f32);
                }
            }
            let upd =
                unit_values_update_to_update_object(victim_guid, map_id, &c.unit().values_update())
                    .map(|p| p.to_bytes());
            (
                vpos,
                vphase,
                res.final_damage,
                ok,
                res.absorbed,
                res.resisted,
                upd,
            )
        } else if victim_guid.is_player()
            && let Some(p) = map.get_typed_player_mut(victim_guid)
            && p.unit().is_alive()
        {
            let vpos = p.unit().world().position();
            let vphase = p.unit().world().phase_shift().clone();
            let cur_hp = p.unit().data().health;
            let ok = u64::from(base_dmg)
                .saturating_sub(cur_hp)
                .min(u64::from(u32::MAX)) as u32;
            let next_hp = cur_hp.saturating_sub(u64::from(base_dmg));
            p.unit_mut().set_health(next_hp);
            broadcasts.push(AreaAuraBroadcastLikeCpp {
                map_id,
                instance_id,
                origin: vpos,
                phase: vphase.clone(),
                direct_player: Some(victim_guid),
                bytes: HealthUpdate {
                    guid: victim_guid,
                    health: next_hp as i64,
                }
                .to_bytes(),
            });
            (vpos, vphase, base_dmg, ok, 0, 0, None)
        } else {
            return;
        };

    let go = SpellGoPkt {
        caster: guardian_guid,
        cast_id,
        original_cast_id: ObjectGuid::EMPTY,
        spell_id,
        visual: SpellCastVisual::default(),
        cast_flags: SPELL_GO_FLAG_DEFAULT_LIKE_CPP,
        cast_flags_ex: 0,
        cast_time_ms: game_time_ms_like_cpp(),
        target: SpellTargetData {
            flags: 0x02,
            unit: victim_guid,
            ..Default::default()
        },
        cast_data: Default::default(),
        hit_targets: vec![victim_guid],
        miss_targets: Vec::new(),
    };
    broadcasts.push(AreaAuraBroadcastLikeCpp {
        map_id,
        instance_id,
        origin: guardian_pos,
        phase: guardian_phase.clone(),
        direct_player: None,
        bytes: go.to_bytes(),
    });
    broadcasts.push(AreaAuraBroadcastLikeCpp {
        map_id,
        instance_id,
        origin: victim_pos,
        phase: victim_phase.clone(),
        direct_player: victim_guid.is_player().then_some(victim_guid),
        bytes: SpellNonMeleeDamageLog {
            target: victim_guid,
            caster: guardian_guid,
            cast_id,
            spell_id,
            visual_id: 0,
            damage: final_dmg as i32,
            original_damage: base_dmg as i32,
            overkill: if overkill > 0 { overkill as i32 } else { -1 },
            school_mask,
            absorbed: absorbed as i32,
            resisted: resisted as i32,
            shield_block: 0,
            periodic: false,
            flags: 0,
        }
        .to_bytes(),
    });
    if let Some(bytes) = values_update_bytes {
        broadcasts.push(AreaAuraBroadcastLikeCpp {
            map_id,
            instance_id,
            origin: victim_pos,
            phase: victim_phase,
            direct_player: None,
            bytes,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_guardian_melee_hit_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    guardian_guid: ObjectGuid,
    guardian_entry: u32,
    owner_guid: ObjectGuid,
    guardian_pos: Position,
    guardian_phase: &PhaseShift,
    victim_guid: ObjectGuid,
    damage: u32,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
    control_packets: &mut Vec<PendingControlPacketLikeCpp>,
) {
    let (target_killed, victim_pos, victim_phase, values_update_bytes) = if victim_guid
        .is_creature()
        && let Some(c) = map.get_typed_creature_mut(victim_guid)
        && c.is_alive()
    {
        let pos = c.position();
        let phase = c.unit().world().phase_shift().clone();
        let killed = c.take_damage_before_death_state_like_cpp(damage);
        if killed {
            c.unit_mut().set_death_state(DeathState::JustDied);
            c.combat_stop();
        } else {
            c.unit_mut()
                .subsystems_mut()
                .combat
                .add_threat(guardian_guid, damage as f32);
        }
        let upd =
            unit_values_update_to_update_object(victim_guid, map_id, &c.unit().values_update())
                .map(|p| p.to_bytes());
        (killed, pos, phase, upd)
    } else if victim_guid.is_player()
        && let Some(p) = map.get_typed_player_mut(victim_guid)
        && p.unit().is_alive()
    {
        let pos = p.unit().world().position();
        let phase = p.unit().world().phase_shift().clone();
        let next_hp = p.unit().data().health.saturating_sub(u64::from(damage));
        p.unit_mut().set_health(next_hp);
        broadcasts.push(AreaAuraBroadcastLikeCpp {
            map_id,
            instance_id,
            origin: pos,
            phase: phase.clone(),
            direct_player: Some(victim_guid),
            bytes: HealthUpdate {
                guid: victim_guid,
                health: next_hp as i64,
            }
            .to_bytes(),
        });
        (next_hp == 0, pos, phase, None)
    } else {
        return;
    };

    broadcasts.push(AreaAuraBroadcastLikeCpp {
        map_id,
        instance_id,
        origin: guardian_pos,
        phase: guardian_phase.clone(),
        direct_player: None,
        bytes: AttackerStateUpdate {
            attacker: guardian_guid,
            victim: victim_guid,
            hit_info: HIT_INFO_AFFECTS_VICTIM,
            damage: damage as i32,
            original_damage: damage as i32,
            over_damage: if target_killed { 0 } else { -1 },
            blocked: 0,
            absorbed: 0,
            victim_state: 1,
            school_mask: 1,
        }
        .to_bytes(),
    });
    if let Some(bytes) = values_update_bytes {
        broadcasts.push(AreaAuraBroadcastLikeCpp {
            map_id,
            instance_id,
            origin: victim_pos,
            phase: victim_phase,
            direct_player: None,
            bytes,
        });
    }

    // WotLK 3.4.3 class-guardian melee hit triggers:
    // 1) Shadowfiend (19668): restores 5% of owner's max mana (Mana Leech 28305).
    if guardian_entry == NPC_SHADOWFIEND_LIKE_CPP
        && owner_guid.is_player()
        && let Some(owner) = map.get_typed_player_mut(owner_guid)
        && owner.unit().is_alive()
    {
        let max_mana = owner.unit().get_max_power(PowerType::Mana);
        let cur_mana = owner.unit().get_power(PowerType::Mana);
        let requested = (max_mana / 20).max(1);
        if max_mana > 0 {
            let next_mana = cur_mana.saturating_add(requested).min(max_mana);
            let applied = next_mana.saturating_sub(cur_mana);
            owner.unit_mut().set_power(PowerType::Mana, next_mana);
            let owner_pos = owner.unit().world().position();
            let owner_phase = owner.unit().world().phase_shift().clone();
            broadcasts.push(AreaAuraBroadcastLikeCpp {
                map_id,
                instance_id,
                origin: owner_pos,
                phase: owner_phase.clone(),
                direct_player: Some(owner_guid),
                bytes: SpellEnergizeLog {
                    target: owner_guid,
                    caster: guardian_guid,
                    spell_id: SPELL_SHADOWFIEND_MANA_LEECH_LIKE_CPP,
                    power_type: PowerType::Mana as i32,
                    amount: applied,
                    over_energize: requested.saturating_sub(applied),
                }
                .to_bytes(),
            });
            control_packets.push(PendingControlPacketLikeCpp {
                recipient_guid: owner_guid,
                realm_connection: true,
                bytes: PowerUpdate {
                    guid: owner_guid,
                    powers: vec![(next_mana, PowerType::Mana as u8)],
                }
                .to_bytes(),
            });
        }
    }

    // 2) Feral Spirit (29264) Spirit Hunt (58877): heals wolf & master for 150% of damage dealt.
    // 3) Bloodworms (28017): heals master for 150% of damage dealt.
    let heal_150 = u64::from(damage).saturating_mul(3) / 2;
    let wolf_has_spirit_hunt = guardian_entry == NPC_FERAL_SPIRIT_LIKE_CPP
        && map.get_typed_creature(guardian_guid).is_some_and(|c| {
            c.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_SPIRIT_HUNT_LIKE_CPP)
        });
    if heal_150 > 0 && (wolf_has_spirit_hunt || guardian_entry == NPC_BLOODWORM_LIKE_CPP) {
        if wolf_has_spirit_hunt
            && let Some(wolf) = map.get_typed_creature_mut(guardian_guid)
            && wolf.is_alive()
        {
            let next_hp = wolf
                .current_health()
                .saturating_add(heal_150)
                .min(wolf.max_health());
            wolf.unit_mut().set_health(next_hp);
        }
        if owner_guid.is_player()
            && let Some(owner) = map.get_typed_player_mut(owner_guid)
            && owner.unit().is_alive()
        {
            let next_hp = owner
                .unit()
                .data()
                .health
                .saturating_add(heal_150)
                .min(owner.unit().data().max_health);
            owner.unit_mut().set_health(next_hp);
            broadcasts.push(AreaAuraBroadcastLikeCpp {
                map_id,
                instance_id,
                origin: owner.unit().world().position(),
                phase: owner.unit().world().phase_shift().clone(),
                direct_player: Some(owner_guid),
                bytes: HealthUpdate {
                    guid: owner_guid,
                    health: next_hp as i64,
                }
                .to_bytes(),
            });
        }
    }
}
