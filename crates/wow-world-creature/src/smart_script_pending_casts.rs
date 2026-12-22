// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Deferred SmartAI and boss encounter spell cast execution on canonical map
//! entities, split from `smart_script_world_actions.rs` (`L7` / `L15`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Instant;

use wow_core::{ObjectGuid, Position};
use wow_data::spell::{resolve_spell_visual_rows, spell_effect_types};
use wow_data::{DifficultyStore, SpellDurationStore, SpellStore, SpellXSpellVisualStore};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraCastProvenanceLikeCpp, AuraSubsystem, PhaseShift,
    RepresentedAuraEffectAmountLikeCpp,
};
use wow_map::MapManager;
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{SpellHealLog, SpellNonMeleeDamageLog};
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::spell::{
    SpellCastLogData, SpellCastVisual, SpellGoPkt, SpellStartPkt, SpellTargetData,
};
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::game_time_ms_like_cpp;
use wow_world_entities::creature_spell_publication::{
    creature_spell_cast_log_data_unrestricted_like_cpp, unit_combat_log_data_for_creature_like_cpp,
    unit_combat_log_data_for_player_like_cpp,
};
use wow_world_spell::spell_cast_adapter::represented_spell_cast_guid_for_map_like_cpp;

use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::smart_script_runtime::SmartScriptPendingCastLikeCpp;

static NEXT_SMART_CAST_GUID_COUNTER: AtomicI64 = AtomicI64::new(1);

pub(crate) fn next_smart_cast_guid_like_cpp(
    realm_id: u16,
    map_id: u16,
    spell_id: i32,
) -> ObjectGuid {
    let counter = NEXT_SMART_CAST_GUID_COUNTER.fetch_add(1, Ordering::Relaxed);
    represented_spell_cast_guid_for_map_like_cpp(realm_id, map_id, spell_id, counter)
}

/// C++ `CAST_FLAG_PENDING` (`SpellDefines.h`), matching `Spell::SendSpellStart`.
const SMART_CAST_START_FLAGS_LIKE_CPP: u32 = 0x0000_0002;
/// C++ `CAST_FLAG_UNKNOWN_9` (`SpellDefines.h`), matching `creature_ai_spell_go_cast_flags_like_cpp`.
const SMART_CAST_GO_FLAGS_LIKE_CPP: u32 = 0x0000_0100;
/// C++ `SpellAuraDefines.h` `AURA_FLAGS` bits matching `aura_state.rs`.
const AFLAG_NOCASTER_LIKE_CPP: u32 = 0x0000_0001;
const AFLAG_DURATION_LIKE_CPP: u32 = 0x0000_0004;
const AFLAG_SCALABLE_LIKE_CPP: u32 = 0x0000_0008;
const AFLAG_NEGATIVE_LIKE_CPP: u32 = 0x0000_0010;
const AFLAG_POSITIVE_LIKE_CPP: u32 = 0x0000_0100;
/// C++ `SPELL_SCHOOL_MASK_NORMAL` (`SharedDefines.h:329`).
const SPELL_SCHOOL_MASK_NORMAL_LIKE_CPP: u8 = 0x01;

/// Canonical runtime aura application recorded by `execute_smart_pending_casts_like_cpp`
/// for `SMSG_AURA_UPDATE` broadcast outside `MapManager` lock (`SpellAuras.cpp:69-161, 229-304`).
#[derive(Debug, Clone, PartialEq)]
pub struct SmartScriptAppliedAuraLikeCpp {
    pub target_guid: ObjectGuid,
    pub slot: u8,
    pub cast_level: u16,
    pub aura_flags: u16,
    pub effect_mask: u32,
    pub duration_ms: i32,
    pub stack_count: u8,
    pub points: Vec<f32>,
}

/// Outcome of executing one `SmartScriptPendingCastLikeCpp` entry on the canonical map.
#[derive(Debug, Clone, PartialEq)]
pub struct SmartScriptExecutedCastLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub caster_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub cast_id: ObjectGuid,
    pub spell_id: u32,
    pub damage_applied: u32,
    pub damage_raw: u32,
    pub damage_overkill: u32,
    pub school_mask: u8,
    pub heal_applied: u32,
    pub heal_raw: u32,
    pub heal_overheal: u32,
    pub caster_position: Position,
    pub caster_phase: PhaseShift,
    pub cast_time_ms: u32,
    pub visibility_range: f32,
    pub map_difficulty_id: u8,
    pub caster_log_data: SpellCastLogData,
    pub target_log_data: Option<SpellCastLogData>,
    pub applied_aura: Option<SmartScriptAppliedAuraLikeCpp>,
    /// Effect indices carrying `SPELL_EFFECT_DUMMY` (`3`) or `SPELL_EFFECT_SCRIPT_EFFECT` (`77`)
    /// for C++ `Map::ScriptsStart(sSpellScripts, spellId | (effIndex << 24), caster, target)`
    /// (`SpellEffects.cpp:573, 3137`).
    pub triggered_spell_script_effects: Vec<u8>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_cast_aura_to_unit_state_like_cpp(
    auras: &mut AuraSubsystem,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_id: i32,
    difficulty_id: u8,
    cast_level: u16,
    duration_ms: i32,
    is_positive: bool,
    aura_effects: &[(u32, i32, i32, i32)],
) -> Option<SmartScriptAppliedAuraLikeCpp> {
    if aura_effects.is_empty() {
        return None;
    }
    let spell_id_u32 = u32::try_from(spell_id).ok();
    let existing_slot = auras
        .runtime_applications_like_cpp()
        .iter()
        .find(|(_, app)| app.spell_id == spell_id && app.caster_guid == caster_guid)
        .map(|(&slot, _)| slot)
        .or_else(|| {
            spell_id_u32.and_then(|id| {
                auras
                    .visible_auras
                    .iter()
                    .find(|(_, aura_ref)| {
                        aura_ref.spell_id == id && aura_ref.caster_guid == caster_guid
                    })
                    .map(|(&slot, _)| slot)
            })
        });
    let slot = match existing_slot {
        Some(s) => s,
        None => (0u8..=254).find(|s| {
            !auras.runtime_applications_like_cpp().contains_key(s)
                && !auras.visible_auras.contains_key(s)
        })?,
    };
    let prior_provenance = auras.aura_cast_provenance_like_cpp(slot);
    let mut effect_mask = 0u32;
    let mut represented_effect_amounts = Vec::with_capacity(aura_effects.len());
    let mut points = Vec::with_capacity(aura_effects.len());
    let mut has_nonzero_points = false;
    for &(eff_idx, _, base_points, _) in aura_effects {
        if eff_idx < 32 {
            effect_mask |= 1u32 << eff_idx;
            represented_effect_amounts.push(RepresentedAuraEffectAmountLikeCpp {
                effect_index: eff_idx as u8,
                amount: base_points,
            });
            if base_points != 0 {
                has_nonzero_points = true;
            }
            points.push(base_points as f32);
        }
    }
    if effect_mask == 0 {
        return None;
    }
    let mut flags = if is_positive {
        AFLAG_POSITIVE_LIKE_CPP
    } else {
        AFLAG_NEGATIVE_LIKE_CPP
    };
    if target_guid == caster_guid {
        flags |= AFLAG_NOCASTER_LIKE_CPP;
    }
    if duration_ms >= 0 {
        flags |= AFLAG_DURATION_LIKE_CPP;
    }
    if has_nonzero_points {
        flags |= AFLAG_SCALABLE_LIKE_CPP;
    }
    let (first_amount, first_misc) = aura_effects
        .first()
        .map_or((0, None), |&(_, _, amt, misc)| (amt, Some(misc)));
    let app = AuraApplicationLikeCpp {
        spell_id,
        difficulty_id,
        caster_guid,
        slot,
        duration_total: duration_ms,
        duration_remaining: duration_ms,
        stack_count: 1,
        aura_flags: flags,
        effect_mask,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: first_amount,
        represented_effect_amounts,
        represented_misc_value: first_misc,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    };
    auras.insert_runtime_application_like_cpp(app);
    // Preserve/establish canonical cast provenance on the slot so subsequent
    // `SMSG_AURA_UPDATE` full snapshots (e.g. creature visibility creation after
    // addon + SmartAI respawn cast) never publish an empty `CastID` or zeroed
    // `SpellXSpellVisualID`.
    auras.set_aura_cast_provenance_like_cpp(
        slot,
        AuraCastProvenanceLikeCpp {
            cast_id: if cast_id.is_empty() {
                prior_provenance.cast_id
            } else {
                cast_id
            },
            spell_visual_id: prior_provenance.spell_visual_id,
            caster_level: Some(cast_level.min(u16::from(u8::MAX)) as u8),
        },
    );
    for &(eff_idx, aura_type, base_points, misc1) in aura_effects {
        if eff_idx < 32 {
            let applied_ref =
                AppliedAuraRef::new(spell_id as u32, caster_guid, slot, 1u32 << eff_idx);
            auras.register_applied_aura_effect_like_cpp(applied_ref, aura_type, base_points, misc1);
        }
    }
    Some(SmartScriptAppliedAuraLikeCpp {
        target_guid,
        slot,
        cast_level,
        aura_flags: flags as u16,
        effect_mask,
        duration_ms,
        stack_count: 1,
        points: if has_nonzero_points {
            points
        } else {
            Vec::new()
        },
    })
}

/// C++ `SMARTCAST_TRIGGERED` (`SmartScriptMgr.h:1613`): bypasses creature cooldown & GCD gates.
const SMARTCAST_TRIGGERED_LIKE_CPP: u32 = 0x02;

/// Execute queued `SmartScriptPendingCastLikeCpp` spells against canonical map
/// creatures/players using `SpellStore` base effects (`SPELL_EFFECT_SCHOOL_DAMAGE`,
/// `SPELL_EFFECT_HEAL`, and `SPELL_EFFECT_APPLY_AURA` `6`), enforcing per-spell/category
/// cooldowns for all creatures and GCD strictly for controlled/charmed creatures
/// (`Spell.cpp:6713-6721, 8834-8858`).
pub fn execute_smart_pending_casts_like_cpp(
    map_guard: &mut MapManager,
    pending_casts: &[SmartScriptPendingCastLikeCpp],
    spell_store: Option<&SpellStore>,
    spell_duration_store: Option<&SpellDurationStore>,
    difficulty_store: Option<&DifficultyStore>,
) -> Vec<SmartScriptExecutedCastLikeCpp> {
    execute_smart_pending_casts_at_ms_like_cpp(
        map_guard,
        pending_casts,
        spell_store,
        spell_duration_store,
        difficulty_store,
        wow_world_core::session::unix_now_ms_like_cpp(),
    )
}

/// Deterministic-clock sibling of [`execute_smart_pending_casts_like_cpp`] taking `now_ms`.
pub fn execute_smart_pending_casts_at_ms_like_cpp(
    map_guard: &mut MapManager,
    pending_casts: &[SmartScriptPendingCastLikeCpp],
    spell_store: Option<&SpellStore>,
    spell_duration_store: Option<&SpellDurationStore>,
    difficulty_store: Option<&DifficultyStore>,
    now_ms: u64,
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
        let spell_info = spell_store.and_then(|s| s.get(cast.spell_id as i32));
        let is_triggered = (cast.cast_flags & SMARTCAST_TRIGGERED_LIKE_CPP) != 0;
        let (gcd_ms, recovery_ms, category_recovery_ms) = spell_store
            .and_then(|s| {
                s.cooldown_components_at_difficulty_like_cpp(
                    cast.spell_id as i32,
                    map_difficulty_id,
                    difficulty_store,
                )
                .ok()
            })
            .unwrap_or_else(|| {
                spell_info.map_or((0, 0, 0), |info| {
                    (info.cooldown_ms, info.recovery_time_ms, 0)
                })
            });
        let category_id = spell_store
            .and_then(|s| {
                s.category_id_at_difficulty(cast.spell_id, map_difficulty_id, difficulty_store)
                    .ok()
            })
            .unwrap_or(0);
        let start_recovery_category = spell_store
            .and_then(|s| {
                s.start_recovery_category_at_difficulty_like_cpp(
                    cast.spell_id,
                    map_difficulty_id,
                    difficulty_store,
                )
                .ok()
            })
            .unwrap_or(0);
        let Some((
            caster_alive,
            caster_ready,
            can_have_gcd,
            caster_level,
            current_victim,
            caster_position,
            caster_phase,
            visibility_range,
            caster_log_data,
        )) = map_entry
            .map()
            .get_typed_creature(cast.caster_guid)
            .map(|c| {
                let ctrl = &c.unit().subsystems().control;
                let can_have_gcd = ctrl.controlled_by_player
                    || ctrl.is_charmed()
                    || c.is_charmed_owned_by_player_or_player_like_cpp();
                let history = &c.unit().subsystems().spells.history;
                let cd_blocked =
                    !is_triggered && history.has_cooldown(cast.spell_id, category_id, now_ms);
                let gcd_blocked = !is_triggered
                    && can_have_gcd
                    && start_recovery_category != 0
                    && history.has_global_cooldown(start_recovery_category, now_ms);
                (
                    c.is_alive(),
                    !cd_blocked && !gcd_blocked,
                    can_have_gcd,
                    u16::from(c.unit().data().level.max(1) as u8),
                    c.unit().attacking(),
                    c.unit().world().position(),
                    c.unit().world().phase_shift().clone(),
                    c.visibility_range_like_cpp(),
                    creature_spell_cast_log_data_unrestricted_like_cpp(c, spell_info),
                )
            })
        else {
            continue;
        };
        if !caster_alive || !caster_ready {
            continue;
        }
        if !is_triggered
            && (recovery_ms > 0
                || category_recovery_ms > 0
                || (can_have_gcd && gcd_ms > 0 && start_recovery_category != 0))
        {
            let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(cast.caster_guid, |c| {
                    let history = &mut c.unit_mut().subsystems_mut().spells.history;
                    if recovery_ms > 0 || category_recovery_ms > 0 {
                        let _ = history.start_cooldown(
                            now_ms,
                            cast.spell_id,
                            0,
                            u64::from(recovery_ms),
                            category_id,
                            u64::from(category_recovery_ms),
                            false,
                        );
                    }
                    if can_have_gcd && gcd_ms > 0 && start_recovery_category != 0 {
                        history.add_global_cooldown(
                            start_recovery_category,
                            now_ms,
                            u64::from(gcd_ms),
                        );
                    }
                });
        }
        let target_guid = if cast.self_cast {
            cast.caster_guid
        } else if cast.invoker_cast {
            cast.invoker_guid
                .or(current_victim)
                .unwrap_or(cast.caster_guid)
        } else {
            current_victim
                .or(cast.invoker_guid)
                .unwrap_or(cast.caster_guid)
        };

        let mut damage_amt = 0u32;
        let mut heal_amt = 0u32;
        let mut cast_time_ms = 0u32;
        let mut aura_effects: Vec<(u32, i32, i32, i32)> = Vec::new();
        let mut triggered_spell_script_effects: Vec<u8> = Vec::new();
        if let Some(info) = spell_info {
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
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA => {
                        aura_effects.push((
                            eff.effect_index,
                            eff.effect_aura,
                            eff.effect_base_points,
                            eff.effect_misc_value_1,
                        ));
                    }
                    spell_effect_types::SPELL_EFFECT_DUMMY
                    | spell_effect_types::SPELL_EFFECT_SCRIPT_EFFECT => {
                        if let Ok(idx) = u8::try_from(eff.effect_index) {
                            triggered_spell_script_effects.push(idx);
                        }
                    }
                    _ => {}
                }
            }
        }
        let school_mask = spell_store
            .and_then(|s| {
                s.school_mask_for_difficulty_like_cpp(
                    cast.spell_id as i32,
                    map_difficulty_id,
                    difficulty_store,
                )
            })
            .filter(|&mask| mask != 0)
            .unwrap_or(SPELL_SCHOOL_MASK_NORMAL_LIKE_CPP);
        let aura_duration_ms = if aura_effects.is_empty() {
            -1
        } else {
            spell_store
                .and_then(|s| {
                    s.duration_index_for_difficulty_like_cpp(
                        cast.spell_id as i32,
                        map_difficulty_id,
                        difficulty_store,
                    )
                })
                .filter(|&idx| idx != 0)
                .and_then(|idx| spell_duration_store.and_then(|ds| ds.get(u32::from(idx))))
                .map_or(-1, |entry| entry.duration)
        };
        let aura_is_positive = target_guid == cast.caster_guid || (damage_amt == 0 && heal_amt > 0);
        let cast_id = next_smart_cast_guid_like_cpp(
            cast.caster_guid.realm_id(),
            cast.map_id,
            cast.spell_id as i32,
        );

        let mut damage_applied = 0u32;
        let mut heal_applied = 0u32;
        let mut applied_aura = None;
        let mut target_log_data = None;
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
                    if !aura_effects.is_empty() && target.is_alive() {
                        applied_aura = apply_smart_cast_aura_to_unit_state_like_cpp(
                            &mut target.unit_mut().subsystems_mut().auras,
                            cast.caster_guid,
                            target_guid,
                            cast_id,
                            cast.spell_id as i32,
                            map_difficulty_id,
                            caster_level,
                            aura_duration_ms,
                            aura_is_positive,
                            &aura_effects,
                        );
                    }
                    target_log_data = Some(unit_combat_log_data_for_creature_like_cpp(target));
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
            if !aura_effects.is_empty() && player.unit().is_alive() {
                applied_aura = apply_smart_cast_aura_to_unit_state_like_cpp(
                    &mut player.unit_mut().subsystems_mut().auras,
                    cast.caster_guid,
                    target_guid,
                    cast_id,
                    cast.spell_id as i32,
                    map_difficulty_id,
                    caster_level,
                    aura_duration_ms,
                    aura_is_positive,
                    &aura_effects,
                );
            }
            target_log_data = Some(unit_combat_log_data_for_player_like_cpp(player));
        }

        executed.push(SmartScriptExecutedCastLikeCpp {
            map_id: cast.map_id,
            instance_id: cast.instance_id,
            caster_guid: cast.caster_guid,
            target_guid,
            cast_id,
            spell_id: cast.spell_id,
            damage_applied,
            damage_raw: damage_amt,
            damage_overkill: damage_amt.saturating_sub(damage_applied),
            school_mask,
            heal_applied,
            heal_raw: heal_amt,
            heal_overheal: heal_amt.saturating_sub(heal_applied),
            caster_position,
            caster_phase,
            cast_time_ms,
            visibility_range,
            map_difficulty_id,
            caster_log_data,
            target_log_data,
            applied_aura,
            triggered_spell_script_effects,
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

/// Encode `SMSG_SPELL_START` (`0x2C37`), `SMSG_SPELL_GO` (`0x2C36`, basic vs `SpellCastLogData`
/// full log per viewer), `SMSG_SPELL_NON_MELEE_DAMAGE_LOG`, `SMSG_SPELL_HEAL_LOG`, and
/// `SMSG_AURA_UPDATE` (`CONNECTION_TYPE_INSTANCE`) for executed boss / SmartAI casts to every
/// online in-world player on the same `(map_id, instance_id)` within 2D `visibility_range`
/// (`Trinity::MessageDistDeliverer`, `req3dDist = false`, `Spell.cpp:4160, 4275`), matching
/// `PhaseShift` (`rp.can_see(&cast.caster_phase)`), and having the source object committed at
/// client (`Player::HaveAtClient`, `committed_visibility`).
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
            let caster_visible =
                cast.caster_guid == r.guid || r.committed_visibility.contains(&cast.caster_guid);
            let aura_target_visible = cast.applied_aura.as_ref().is_some_and(|aura| {
                aura.target_guid == r.guid || r.committed_visibility.contains(&aura.target_guid)
            });
            if !caster_visible && !aura_target_visible {
                continue;
            }
            eligible.push((
                r.guid,
                r.registration,
                r.advanced_combat_logging,
                caster_visible,
                aura_target_visible,
            ));
        }
        if eligible.is_empty() {
            continue;
        }
        let cast_id = if cast.cast_id.is_empty() {
            next_smart_cast_guid_like_cpp(
                cast.caster_guid.realm_id(),
                cast.map_id,
                cast.spell_id as i32,
            )
        } else {
            cast.cast_id
        };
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
        let go_pkt = SpellGoPkt {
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
        };
        let go_basic_bytes = go_pkt.to_bytes();
        let go_full_bytes = go_pkt.to_full_log_bytes_like_cpp(&cast.caster_log_data);

        let dmg_pair = (cast.damage_raw > 0).then(|| {
            let dmg_pkt = SpellNonMeleeDamageLog {
                target: cast.target_guid,
                caster: cast.caster_guid,
                cast_id,
                spell_id: cast.spell_id as i32,
                visual_id: spell_visual_id as i32,
                damage: cast.damage_raw.min(i32::MAX as u32) as i32,
                original_damage: cast.damage_raw.min(i32::MAX as u32) as i32,
                overkill: if cast.damage_overkill > 0 {
                    cast.damage_overkill.min(i32::MAX as u32) as i32
                } else {
                    -1
                },
                school_mask: cast.school_mask,
                absorbed: 0,
                resisted: 0,
                shield_block: 0,
                periodic: false,
                flags: 0,
            };
            (dmg_pkt.to_bytes(), dmg_pkt.to_full_log_bytes_like_cpp())
        });
        let heal_pair = (cast.heal_raw > 0).then(|| {
            let heal_pkt = SpellHealLog {
                target: cast.target_guid,
                caster: cast.caster_guid,
                spell_id: cast.spell_id as i32,
                health: cast.heal_raw.min(i32::MAX as u32) as i32,
                original_heal: cast.heal_raw.min(i32::MAX as u32) as i32,
                over_heal: cast.heal_overheal.min(i32::MAX as u32) as i32,
                absorbed: 0,
                crit: false,
            };
            let log_data = cast
                .target_log_data
                .as_ref()
                .unwrap_or(&cast.caster_log_data);
            (
                heal_pkt.to_bytes(),
                heal_pkt.to_full_log_bytes_like_cpp(log_data),
            )
        });
        let aura_bytes = cast.applied_aura.as_ref().map(|aura| {
            AuraUpdate {
                unit_guid: aura.target_guid,
                update_all: false,
                auras: vec![AuraInfoLikeCpp {
                    slot: aura.slot,
                    aura_data: Some(AuraDataInfoLikeCpp {
                        cast_id,
                        spell_id: cast.spell_id as i32,
                        spell_visual_id: spell_visual_id as i32,
                        flags: aura.aura_flags,
                        active_flags: aura.effect_mask,
                        caster_guid: cast.caster_guid,
                        cast_level: aura.cast_level,
                        applications: aura.stack_count,
                        duration_ms: (aura.duration_ms >= 0).then_some(aura.duration_ms),
                        remaining_ms: (aura.duration_ms >= 0).then_some(aura.duration_ms),
                        points: aura.points.clone(),
                    }),
                }],
            }
            .to_bytes()
        });

        for (
            recipient_guid,
            registration,
            advanced_combat_logging,
            caster_visible,
            aura_target_visible,
        ) in eligible
        {
            if caster_visible {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid,
                    registration,
                    packet_bytes: start_bytes.clone(),
                    realm: false,
                });
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid,
                    registration,
                    packet_bytes: if advanced_combat_logging {
                        go_full_bytes.clone()
                    } else {
                        go_basic_bytes.clone()
                    },
                    realm: false,
                });
                if let Some((basic, full)) = &dmg_pair {
                    deliveries.push(CreatureTextDeliveryLikeCpp {
                        recipient_guid,
                        registration,
                        packet_bytes: if advanced_combat_logging {
                            full.clone()
                        } else {
                            basic.clone()
                        },
                        realm: false,
                    });
                }
                if let Some((basic, full)) = &heal_pair {
                    deliveries.push(CreatureTextDeliveryLikeCpp {
                        recipient_guid,
                        registration,
                        packet_bytes: if advanced_combat_logging {
                            full.clone()
                        } else {
                            basic.clone()
                        },
                        realm: false,
                    });
                }
            }
            if aura_target_visible && let Some(bytes) = &aura_bytes {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid,
                    registration,
                    packet_bytes: bytes.clone(),
                    realm: false,
                });
            }
        }
    }
}
