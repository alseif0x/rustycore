// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Deferred SmartAI and boss encounter spell cast execution on canonical map
//! entities, split from `smart_script_world_actions.rs` (`L7` / `L15`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};

use wow_core::{ObjectGuid, Position};
use wow_data::spell::{resolve_spell_visual_rows, spell_effect_types};
use wow_data::{DifficultyStore, SpellStore, SpellXSpellVisualStore};
use wow_entities::PhaseShift;
use wow_map::MapManager;
use wow_packet::ServerPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellGoPkt, SpellStartPkt, SpellTargetData};
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::game_time_ms_like_cpp;
use wow_world_spell::spell_cast_adapter::represented_spell_cast_guid_for_map_like_cpp;

use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::smart_script_runtime::SmartScriptPendingCastLikeCpp;

static NEXT_SMART_CAST_GUID_COUNTER: AtomicI64 = AtomicI64::new(1);

/// C++ `CAST_FLAG_PENDING` (`SpellDefines.h`), matching `Spell::SendSpellStart`.
const SMART_CAST_START_FLAGS_LIKE_CPP: u32 = 0x0000_0002;
/// C++ `CAST_FLAG_UNKNOWN_9` (`SpellDefines.h`), matching `creature_ai_spell_go_cast_flags_like_cpp`.
const SMART_CAST_GO_FLAGS_LIKE_CPP: u32 = 0x0000_0100;

/// Outcome of executing one `SmartScriptPendingCastLikeCpp` entry on the canonical map.
#[derive(Debug, Clone, PartialEq)]
pub struct SmartScriptExecutedCastLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub caster_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub spell_id: u32,
    pub damage_applied: u32,
    pub heal_applied: u32,
    pub caster_position: Position,
    pub caster_phase: PhaseShift,
    pub cast_time_ms: u32,
    pub visibility_range: f32,
    pub map_difficulty_id: u8,
}

/// Execute queued `SmartScriptPendingCastLikeCpp` spells against canonical map
/// creatures/players using `SpellStore` base effects (`SPELL_EFFECT_SCHOOL_DAMAGE`
/// / `SPELL_EFFECT_HEAL`).
pub fn execute_smart_pending_casts_like_cpp(
    map_guard: &mut MapManager,
    pending_casts: &[SmartScriptPendingCastLikeCpp],
    spell_store: Option<&SpellStore>,
) -> Vec<SmartScriptExecutedCastLikeCpp> {
    let mut executed = Vec::new();
    for cast in pending_casts {
        if cast.spell_id == 0 {
            continue;
        }
        let Some(map_entry) = map_guard.find_map_mut(u32::from(cast.map_id), cast.instance_id)
        else {
            continue;
        };
        let map_difficulty_id = map_entry.difficulty() as u8;
        let Some((caster_alive, current_victim, caster_position, caster_phase, visibility_range)) =
            map_entry
                .map()
                .get_typed_creature(cast.caster_guid)
                .map(|c| {
                    (
                        c.is_alive(),
                        c.unit().attacking(),
                        c.unit().world().position(),
                        c.unit().world().phase_shift().clone(),
                        c.visibility_range_like_cpp(),
                    )
                })
        else {
            continue;
        };
        if !caster_alive {
            continue;
        }
        let target_guid = if cast.self_cast {
            cast.caster_guid
        } else if cast.invoker_cast {
            cast.invoker_guid.or(current_victim).unwrap_or(cast.caster_guid)
        } else {
            current_victim.or(cast.invoker_guid).unwrap_or(cast.caster_guid)
        };

        let (mut damage_amt, mut heal_amt, mut cast_time_ms) = (0u32, 0u32, 0u32);
        if let Some(info) = spell_store.and_then(|s| s.get(cast.spell_id as i32)) {
            cast_time_ms = info.cast_time_ms.max(0) as u32;
            for eff in info.effects() {
                match eff.effect {
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
                        if let Ok(dmg) = u32::try_from(eff.effect_base_points) {
                            damage_amt = damage_amt.saturating_add(dmg);
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_HEAL
                    | spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL => {
                        if let Ok(heal) = u32::try_from(eff.effect_base_points) {
                            heal_amt = heal_amt.saturating_add(heal);
                        }
                    }
                    _ => {}
                }
            }
        }

        let mut damage_applied = 0u32;
        let mut heal_applied = 0u32;
        if target_guid.is_creature() {
            let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(target_guid, |target| {
                    if !target.is_alive() {
                        return;
                    }
                    if damage_amt > 0 {
                        let cur = target.current_health();
                        let next = cur.saturating_sub(u64::from(damage_amt));
                        damage_applied = (cur - next).min(u64::from(u32::MAX)) as u32;
                        target.unit_mut().set_health(next);
                        if next == 0 {
                            target.combat_stop();
                        }
                    }
                    if heal_amt > 0 && target.is_alive() {
                        let cur = target.current_health();
                        let max_hp = target.max_health();
                        let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                        heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                        target.unit_mut().set_health(next);
                    }
                });
        } else if target_guid.is_player()
            && let Some(player) = map_entry.map_mut().get_typed_player_mut(target_guid)
            && player.unit().is_alive()
        {
            if damage_amt > 0 {
                let cur = player.unit().data().health;
                let next = cur.saturating_sub(u64::from(damage_amt));
                damage_applied = (cur - next).min(u64::from(u32::MAX)) as u32;
                player.unit_mut().set_health(next);
            }
            if heal_amt > 0 && player.unit().is_alive() {
                let cur = player.unit().data().health;
                let max_hp = player.unit().data().max_health;
                let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                player.unit_mut().set_health(next);
            }
        }

        executed.push(SmartScriptExecutedCastLikeCpp {
            map_id: cast.map_id,
            instance_id: cast.instance_id,
            caster_guid: cast.caster_guid,
            target_guid,
            spell_id: cast.spell_id,
            damage_applied,
            heal_applied,
            caster_position,
            caster_phase,
            cast_time_ms,
            visibility_range,
            map_difficulty_id,
        });
    }
    executed
}

fn resolve_creature_spell_x_spell_visual_id_like_cpp(
    spell_id: u32,
    map_difficulty_id: u8,
    visual_store: Option<&SpellXSpellVisualStore>,
    difficulty_store: Option<&DifficultyStore>,
) -> u32 {
    let Some(store) = visual_store else {
        return 0;
    };
    let Ok(rows) = resolve_spell_visual_rows(store, spell_id, map_difficulty_id, difficulty_store)
    else {
        return 0;
    };
    rows.into_iter()
        .find(|row| {
            row.caster_player_condition_id == 0
                && row.caster_unit_condition_id == 0
                && row.viewer_player_condition_id == 0
                && row.viewer_unit_condition_id == 0
        })
        .map_or(0, |row| row.id)
}

/// Encode `SMSG_SPELL_START` (`0x2C39`) and `SMSG_SPELL_GO` (`0x2C3A`, `CONNECTION_TYPE_INSTANCE`)
/// for executed boss / SmartAI casts to every online in-world player on the same `(map_id, instance_id)`
/// within 2D `visibility_range` (`Trinity::MessageDistDeliverer`, `req3dDist = false`,
/// `Spell.cpp:4160, 4275`) and matching `PhaseShift` (`rp.can_see(&cast.caster_phase)`).
///
/// Must be called strictly outside all `MapManager` locks.
pub fn append_executed_smart_cast_deliveries_like_cpp(
    executed: &[SmartScriptExecutedCastLikeCpp],
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    recipient_phases: &HashMap<ObjectGuid, PhaseShift>,
    spell_x_spell_visual_store: Option<&SpellXSpellVisualStore>,
    difficulty_store: Option<&DifficultyStore>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    if executed.is_empty() || recipients.is_empty() {
        return;
    }
    let now_ms = game_time_ms_like_cpp();
    for cast in executed {
        let range = cast.visibility_range.max(0.0);
        let range_sq = range * range;
        let mut eligible = Vec::new();
        for r in recipients {
            if !r.is_in_world || r.map_id != cast.map_id || r.instance_id != cast.instance_id {
                continue;
            }
            let dx = r.position.x - cast.caster_position.x;
            let dy = r.position.y - cast.caster_position.y;
            if (dx * dx + dy * dy) > range_sq {
                continue;
            }
            if !recipient_phases
                .get(&r.guid)
                .is_some_and(|rp| rp.can_see(&cast.caster_phase))
            {
                continue;
            }
            eligible.push((r.guid, r.registration));
        }
        if eligible.is_empty() {
            continue;
        }
        let counter = NEXT_SMART_CAST_GUID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let cast_id = represented_spell_cast_guid_for_map_like_cpp(
            cast.caster_guid.realm_id(),
            cast.map_id,
            cast.spell_id as i32,
            counter,
        );
        let spell_visual_id = resolve_creature_spell_x_spell_visual_id_like_cpp(
            cast.spell_id,
            cast.map_difficulty_id,
            spell_x_spell_visual_store,
            difficulty_store,
        );
        let visual = SpellCastVisual {
            spell_visual_id,
            script_visual_id: 0,
        };
        let target = SpellTargetData {
            flags: 0x2,
            unit: cast.target_guid,
            item: ObjectGuid::EMPTY,
            ..Default::default()
        };
        let start_bytes = SpellStartPkt {
            cast_data: Default::default(),
            caster: cast.caster_guid,
            cast_id,
            original_cast_id: ObjectGuid::EMPTY,
            spell_id: cast.spell_id as i32,
            visual: visual.clone(),
            cast_flags: SMART_CAST_START_FLAGS_LIKE_CPP,
            cast_flags_ex: 0,
            cast_time_ms: cast.cast_time_ms,
            target: target.clone(),
        }
        .to_bytes();
        let go_bytes = SpellGoPkt {
            cast_data: Default::default(),
            caster: cast.caster_guid,
            cast_id,
            original_cast_id: ObjectGuid::EMPTY,
            spell_id: cast.spell_id as i32,
            visual,
            cast_flags: SMART_CAST_GO_FLAGS_LIKE_CPP,
            cast_flags_ex: 0,
            cast_time_ms: now_ms,
            target,
            hit_targets: vec![cast.target_guid],
            miss_targets: Vec::new(),
        }
        .to_bytes();
        for (recipient_guid, registration) in eligible {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid,
                registration,
                packet_bytes: start_bytes.clone(),
                realm: false,
            });
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid,
                registration,
                packet_bytes: go_bytes.clone(),
                realm: false,
            });
        }
    }
}
