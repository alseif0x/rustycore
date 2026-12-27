// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.14 SmartAI creature & map-level action executor
//! (`SmartScript.cpp`, L7 / #48):
//! - Direct creature actions: `Morph`, `Mount`, `SetSheath`, `SetUnitFieldBytes1`,
//!   `SetRoot`, `SetVisibility`, `RemoveAurasFromSpell`, `SetHomePos`,
//!   `ForceDespawn`, `AddThreat`, `AttackStart`, `FleeForAssist`, `PlayAnimKit`,
//!   `KillUnit` (self).
//! - Map-level actions (executed inside the map lock after per-creature passes):
//!   `MoveToPos` (relocate + `MovementInform`), `CallForHelp` (pull nearby
//!   friendly creatures into combat), `DoAction` (`ActionDone`), `SetData` (`DataSet`).

use std::collections::HashMap;

use wow_ai::{SmartActionOutput, SmartEventType, SmartTargetType};
use wow_constants::PowerType;
use wow_constants::movement::MovementFlag;
use wow_constants::unit::{SheathState, UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};
use wow_entities::Creature;
use wow_map::MapManager;
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{SetAiAnimKit, SetMeleeAnimKit, SetMovementAnimKit};

const fn smart_power_type_like_cpp(raw: u32) -> Option<PowerType> {
    match raw {
        0 => Some(PowerType::Mana),
        1 => Some(PowerType::Rage),
        2 => Some(PowerType::Focus),
        3 => Some(PowerType::Energy),
        4 => Some(PowerType::Happiness),
        5 => Some(PowerType::Runes),
        6 => Some(PowerType::RunicPower),
        7 => Some(PowerType::SoulShards),
        8 => Some(PowerType::LunarPower),
        9 => Some(PowerType::HolyPower),
        10 => Some(PowerType::AlternatePower),
        11 => Some(PowerType::Maelstrom),
        12 => Some(PowerType::Chi),
        13 => Some(PowerType::Insanity),
        _ => None,
    }
}
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptTickSummaryLikeCpp,
    apply_smart_action_to_creature, build_event_context,
};

/// C++ `POINT_MOTION_TYPE` (`MotionMaster.h`: 8), passed as `var0` to `SMART_EVENT_MOVEMENTINFORM`.
const POINT_MOTION_TYPE_LIKE_CPP: u32 = 8;

/// Relocate `target_guid` on `(map_id, instance_id)` and dispatch
/// `SMART_EVENT_MOVEMENTINFORM(POINT_MOTION_TYPE, point_id)` to its SmartAI runtime.
#[allow(clippy::too_many_arguments)]
pub(crate) fn relocate_creature_and_fire_movement_inform_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    target_guid: ObjectGuid,
    position: Position,
    point_id: u32,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    creature_names: Option<&HashMap<u32, String>>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) -> bool {
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return false;
    };
    let diff_id = map_entry.difficulty() as u32;
    let store = catalogs.smart_scripts.as_ref();
    if map_entry
        .map_mut()
        .relocate_map_object_like_cpp(target_guid, position)
        .is_err()
    {
        return false;
    }
    summary.state_mutations += 1;
    let _ = map_entry
        .map_mut()
        .with_creature_mut_like_cpp(target_guid, |creature| {
            let entry = creature.entry();
            let spawn_id = creature.spawn_id();
            if let Some((rt, _)) =
                state.ensure_runtime((map_id, instance_id, target_guid), entry, spawn_id, store)
            {
                let ctx = build_event_context(
                    creature,
                    creature.unit().attacking(),
                    POINT_MOTION_TYPE_LIKE_CPP,
                    point_id,
                    diff_id,
                );
                let chained =
                    rt.process_events_for(SmartEventType::MovementInform, &ctx, Some(store));
                summary.events_processed += 1;
                for next in chained {
                    apply_smart_action_to_creature(
                        creature,
                        map_id,
                        instance_id,
                        target_guid,
                        next,
                        catalogs,
                        recipients,
                        creature_names,
                        deliveries,
                        summary,
                    );
                }
            }
        });
    true
}

/// Convert C++ `UNIT_STAND_STATE_*` byte (`0..=9`) into `UnitStandStateType`.
pub(crate) fn stand_state_from_byte_like_cpp(byte: u8) -> UnitStandStateType {
    match byte {
        1 => UnitStandStateType::Sit,
        2 => UnitStandStateType::SitChair,
        3 => UnitStandStateType::Sleep,
        4 => UnitStandStateType::SitLowChair,
        5 => UnitStandStateType::SitMediumChair,
        6 => UnitStandStateType::SitHighChair,
        7 => UnitStandStateType::Dead,
        8 => UnitStandStateType::Kneel,
        9 => UnitStandStateType::Submerged,
        _ => UnitStandStateType::Stand,
    }
}

/// Convert C++ `SheathState` integer (`0..=2`) into `SheathState`.
pub(crate) fn sheath_state_from_u32_like_cpp(sheath: u32) -> SheathState {
    match sheath {
        1 => SheathState::Melee,
        2 => SheathState::Ranged,
        _ => SheathState::Unarmed,
    }
}

pub(crate) fn broadcast_creature_packet_to_nearby_recipients(
    creature_pos: Position,
    map_id: u16,
    instance_id: u32,
    range: f32,
    bytes: Vec<u8>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let dist_sq = range.max(60.0).powi(2);
    for recipient in recipients {
        if recipient.is_in_world
            && recipient.map_id == map_id
            && recipient.instance_id == instance_id
            && recipient.position.distance_sq(&creature_pos) <= dist_sq
        {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                registration: recipient.registration,
                recipient_guid: recipient.guid,
                packet_bytes: bytes.clone(),
                realm: false,
            });
        }
    }
}

/// Apply extended creature-local SmartAI actions (`SmartScript.cpp`) directly to
/// `creature`. Any cross-entity or map-level action is returned as `Some(action)`
/// so the map-level pass can process or defer it cleanly.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_extended_creature_smart_action_like_cpp(
    creature: &mut Creature,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    action: SmartActionOutput,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) -> Option<SmartActionOutput> {
    match action {
        SmartActionOutput::Morph { model_id, .. } => {
            if model_id != 0 {
                creature.unit_mut().set_display_id(model_id, false);
            } else if let Ok(native) = u32::try_from(creature.unit().data().native_display_id)
                && native != 0
            {
                creature.unit_mut().set_display_id(native, false);
            }
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::Mount { model_id, .. } => {
            creature.unit_mut().set_mount_display_id(model_id);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetSheath { sheath } => {
            creature
                .unit_mut()
                .set_sheath_like_cpp(sheath_state_from_u32_like_cpp(sheath));
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetUnitFieldBytes1 { apply, bytes, .. } => {
            let stand_byte = (bytes & 0xFF) as u8;
            let vis_byte = ((bytes >> 16) & 0xFF) as u8;
            let anim_byte = ((bytes >> 24) & 0xFF) as u8;
            let unit = creature.unit_mut();
            if apply {
                if stand_byte != 0 {
                    unit.set_stand_state_like_cpp(stand_state_from_byte_like_cpp(stand_byte));
                }
                if vis_byte != 0 {
                    let cur = unit.vis_flags_like_cpp();
                    unit.replace_all_vis_flags_like_cpp(cur | vis_byte);
                }
                if anim_byte != 0 {
                    unit.set_anim_tier_like_cpp(anim_byte);
                }
            } else {
                if stand_byte != 0 {
                    unit.set_stand_state_like_cpp(UnitStandStateType::Stand);
                }
                if vis_byte != 0 {
                    let cur = unit.vis_flags_like_cpp();
                    unit.replace_all_vis_flags_like_cpp(cur & !vis_byte);
                }
                if anim_byte != 0 {
                    unit.set_anim_tier_like_cpp(0);
                }
            }
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetRoot { root } => {
            let unit = creature.unit_mut();
            let mut mov = unit.movement_flags_like_cpp();
            mov.set(MovementFlag::ROOT, root);
            unit.set_movement_flags_like_cpp(mov);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetDisableGravity { disable } => {
            let unit = creature.unit_mut();
            let mut mov = unit.movement_flags_like_cpp();
            mov.set(MovementFlag::DISABLE_GRAVITY, disable);
            unit.set_movement_flags_like_cpp(mov);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetHover { enable } => {
            let unit = creature.unit_mut();
            let mut mov = unit.movement_flags_like_cpp();
            mov.set(MovementFlag::HOVER, enable);
            unit.set_movement_flags_like_cpp(mov);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetCorpseDelay {
            timer,
            ignore_decay_ratio,
        } => {
            creature.set_corpse_delay(timer, ignore_decay_ratio);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetImmunePc { immune } => {
            let unit = creature.unit_mut();
            let mut flags = unit.unit_flags_like_cpp();
            flags.set(UnitFlags::IMMUNE_TO_PC, immune);
            unit.set_unit_flags_like_cpp(flags);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetImmuneNpc { immune } => {
            let unit = creature.unit_mut();
            let mut flags = unit.unit_flags_like_cpp();
            flags.set(UnitFlags::IMMUNE_TO_NPC, immune);
            unit.set_unit_flags_like_cpp(flags);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetUninteractible { uninteractible } => {
            let unit = creature.unit_mut();
            let mut flags = unit.unit_flags_like_cpp();
            flags.set(UnitFlags::UNINTERACTIBLE, uninteractible);
            unit.set_unit_flags_like_cpp(flags);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetPower {
            power_type, amount, ..
        } => {
            if let Some(pt) = smart_power_type_like_cpp(power_type) {
                let value = i32::try_from(amount).unwrap_or(i32::MAX);
                creature.unit_mut().set_power(pt, value);
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::AddPower {
            power_type, amount, ..
        } => {
            if let Some(pt) = smart_power_type_like_cpp(power_type) {
                let delta = i32::try_from(amount).unwrap_or(i32::MAX);
                let next = creature.unit().get_power(pt).saturating_add(delta);
                creature.unit_mut().set_power(pt, next);
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::RemovePower {
            power_type, amount, ..
        } => {
            if let Some(pt) = smart_power_type_like_cpp(power_type) {
                let delta = i32::try_from(amount).unwrap_or(i32::MAX);
                let next = creature.unit().get_power(pt).saturating_sub(delta).max(0);
                creature.unit_mut().set_power(pt, next);
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::SetVisibility { visible } => {
            let unit = creature.unit_mut();
            let mut flags = unit.unit_flags_like_cpp();
            flags.set(UnitFlags::UNINTERACTIBLE, !visible);
            unit.set_unit_flags_like_cpp(flags);
            unit.set_invisible_due_to_despawn_like_cpp(!visible);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::RemoveAurasFromSpell {
            spell_id, charges, ..
        } => {
            let to_remove: Vec<_> = creature
                .unit()
                .subsystems()
                .auras
                .applied_auras
                .iter()
                .copied()
                .filter(|r| spell_id == 0 || r.spell_id == spell_id)
                .collect();
            if !to_remove.is_empty() {
                let auras = &mut creature.unit_mut().subsystems_mut().auras;
                let max_remove = if charges > 0 { charges } else { u32::MAX };
                for (removed_count, aura_ref) in to_remove.into_iter().enumerate() {
                    if (removed_count as u32) >= max_remove {
                        break;
                    }
                    auras.unapply_aura(aura_ref, 1);
                }
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::SetHomePos { target } => {
            let pos =
                if target.position.x != 0.0 || target.position.y != 0.0 || target.position.z != 0.0
                {
                    target.position
                } else {
                    creature.position()
                };
            creature.set_ai_home_position(pos);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::ForceDespawn {
            delay_ms,
            respawn_secs,
            ..
        } => {
            let _ = creature.forced_despawn_runtime(delay_ms, respawn_secs, unix_now());
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::AddThreat { add, target } => {
            let victim = target.invoker.or_else(|| creature.unit().attacking());
            if let Some(victim_guid) = victim
                && add != 0
            {
                creature
                    .unit_mut()
                    .subsystems_mut()
                    .combat
                    .add_threat(victim_guid, add as f32);
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::ThreatSinglePct { delta_pct, target } => {
            let victim = target.invoker.or_else(|| creature.unit().attacking());
            if let Some(victim_guid) = victim
                && creature
                    .unit_mut()
                    .subsystems_mut()
                    .combat
                    .modify_threat_by_percent(victim_guid, delta_pct)
                    .is_some()
            {
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::ThreatAllPct { delta_pct } => {
            let combat = &mut creature.unit_mut().subsystems_mut().combat;
            let victims = combat.sorted_threat_guids();
            for victim_guid in victims {
                if combat
                    .modify_threat_by_percent(victim_guid, delta_pct)
                    .is_some()
                {
                    summary.state_mutations += 1;
                }
            }
            None
        }
        SmartActionOutput::SetActive { active } => {
            creature.unit_mut().world_mut().set_active(active);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetOrientation { orientation } => {
            let pos = creature.position();
            let o = orientation.unwrap_or(creature.ai_home_position().orientation);
            creature
                .unit_mut()
                .world_mut()
                .relocate(Position::new(pos.x, pos.y, pos.z, o));
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::AttackStart { target } => {
            if let Some(victim_guid) = target.invoker {
                let combat = &mut creature.unit_mut().subsystems_mut().combat;
                let _ = combat.set_in_combat_with(victim_guid, false, false);
                combat.add_threat(victim_guid, 1.0);
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::FleeForAssist { .. } => {
            // C++ `Creature::DoFleeToGetAssistance` (`Creature.cpp:998`):
            // `SPELL_AURA_PREVENTS_FLEEING (92)` prevents low-health fleeing for assistance.
            let auras = &creature.unit().subsystems().auras;
            if auras.prevents_fleeing_like_cpp()
                || auras.has_aura_type_like_cpp(
                    wow_data::spell::aura_types::SPELL_AURA_PREVENTS_FLEEING,
                )
            {
                return None;
            }
            let unit = creature.unit_mut();
            let flags = unit.unit_flags_like_cpp() | UnitFlags::FLEEING;
            unit.set_unit_flags_like_cpp(flags);
            let victim = creature
                .unit()
                .subsystems()
                .combat
                .current_victim_guid
                .or_else(|| creature.unit().attacking())
                .or(creature.ai_ownership().combat_target);
            crate::creature_flee_and_evade::request_creature_flee_for_assist_like_cpp(
                guid,
                victim,
                crate::creature_flee_and_evade::DEFAULT_CREATURE_FLEE_ASSISTANCE_RADIUS_LIKE_CPP,
            );
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::PlayAnimKit {
            anim_kit_id,
            kit_type,
            ..
        } => {
            if anim_kit_id != 0 && !recipients.is_empty() {
                let kit_id = anim_kit_id.min(u32::from(u16::MAX)) as u16;
                let bytes = match kit_type {
                    2 => SetMovementAnimKit {
                        unit: guid,
                        anim_kit_id: kit_id,
                    }
                    .to_bytes(),
                    3 => SetMeleeAnimKit {
                        unit: guid,
                        anim_kit_id: kit_id,
                    }
                    .to_bytes(),
                    _ => SetAiAnimKit {
                        unit: guid,
                        anim_kit_id: kit_id,
                    }
                    .to_bytes(),
                };
                broadcast_creature_packet_to_nearby_recipients(
                    creature.position(),
                    map_id,
                    instance_id,
                    catalogs.listen_range_yell,
                    bytes,
                    recipients,
                    deliveries,
                );
            }
            None
        }
        SmartActionOutput::SetRun { run } => {
            let unit = creature.unit_mut();
            let mut mov = unit.movement_flags_like_cpp();
            mov.set(MovementFlag::WALKING, !run);
            unit.set_movement_flags_like_cpp(mov);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::AttackStop => {
            creature.unit_mut().set_attacking(None);
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::CombatStop => {
            creature.combat_stop();
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::KillUnit { ref target }
            if target.target_type == SmartTargetType::Self_ =>
        {
            creature.unit_mut().set_health(0);
            creature.combat_stop();
            summary.state_mutations += 1;
            None
        }
        other => Some(other),
    }
}

/// Execute deferred map-level SmartAI actions (`MoveToPos`, `CallForHelp`,
/// `DoAction`, `SetData`) while holding `map_guard` and `smart_runtime_state`.
/// Remaining session/world-level actions stay in `summary.deferred_actions`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_map_smart_actions_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    admitted_creatures: &[(u16, u32, ObjectGuid)],
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    creature_names: Option<&HashMap<u32, String>>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let store = catalogs.smart_scripts.as_ref();
    let pending = std::mem::take(&mut summary.deferred_actions);
    let mut still_deferred = Vec::new();

    for (map_id, instance_id, guid, action) in pending {
        match action {
            SmartActionOutput::JumpToPos { position, .. } => {
                if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id)
                    && map_entry
                        .map_mut()
                        .relocate_map_object_like_cpp(guid, position)
                        .is_ok()
                {
                    summary.state_mutations += 1;
                }
            }
            SmartActionOutput::MoveToPos {
                point_id, position, ..
            } => {
                let _ = relocate_creature_and_fire_movement_inform_like_cpp(
                    map_guard,
                    state,
                    map_id,
                    instance_id,
                    guid,
                    position,
                    point_id,
                    catalogs,
                    recipients,
                    creature_names,
                    deliveries,
                    summary,
                );
            }
            SmartActionOutput::CallForHelp { radius, .. } => {
                let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                    continue;
                };
                let caller_info = map_entry.map().get_typed_creature(guid).and_then(|c| {
                    let victim = c.unit().attacking()?;
                    Some((c.position(), c.faction(), victim))
                });
                let Some((caller_pos, caller_faction, victim_guid)) = caller_info else {
                    continue;
                };
                let radius_sq = radius.max(5.0).powi(2);
                for &(c_map, c_inst, helper_guid) in admitted_creatures {
                    if c_map != map_id || c_inst != instance_id || helper_guid == guid {
                        continue;
                    }
                    let _ = map_entry
                        .map_mut()
                        .with_creature_mut_like_cpp(helper_guid, |helper| {
                            if !helper.is_alive()
                                || helper.is_in_combat()
                                || helper.faction() != caller_faction
                            {
                                return;
                            }
                            if helper.position().distance_sq(&caller_pos) <= radius_sq {
                                let combat = &mut helper.unit_mut().subsystems_mut().combat;
                                let _ = combat.set_in_combat_with(victim_guid, false, false);
                                combat.add_threat(victim_guid, 1.0);
                                summary.state_mutations += 1;
                            }
                        });
                }
            }
            SmartActionOutput::DoAction { action_id, target } => {
                let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                    continue;
                };
                let diff_id = map_entry.difficulty() as u32;
                let _ = map_entry
                    .map_mut()
                    .with_creature_mut_like_cpp(guid, |creature| {
                        let entry = creature.entry();
                        let spawn_id = creature.spawn_id();
                        if let Some((rt, _)) = state.ensure_runtime(
                            (map_id, instance_id, guid),
                            entry,
                            spawn_id,
                            store,
                        ) {
                            let ctx = build_event_context(
                                creature,
                                target.invoker,
                                action_id,
                                0,
                                diff_id,
                            );
                            let chained = rt.process_events_for(
                                SmartEventType::ActionDone,
                                &ctx,
                                Some(store),
                            );
                            summary.events_processed += 1;
                            for next in chained {
                                apply_smart_action_to_creature(
                                    creature,
                                    map_id,
                                    instance_id,
                                    guid,
                                    next,
                                    catalogs,
                                    recipients,
                                    creature_names,
                                    deliveries,
                                    summary,
                                );
                            }
                        }
                    });
            }
            SmartActionOutput::CallScriptReset => {
                let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                    continue;
                };
                let diff_id = map_entry.difficulty() as u32;
                let _ = map_entry
                    .map_mut()
                    .with_creature_mut_like_cpp(guid, |creature| {
                        let entry = creature.entry();
                        let spawn_id = creature.spawn_id();
                        if let Some((rt, _)) = state.ensure_runtime(
                            (map_id, instance_id, guid),
                            entry,
                            spawn_id,
                            store,
                        ) {
                            let ctx = build_event_context(creature, None, 0, 0, diff_id);
                            let _ = rt.on_reset(Some(store), &ctx);
                            summary.state_mutations += 1;
                        }
                    });
            }
            SmartActionOutput::SetData {
                field,
                data,
                target,
            } => {
                let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                    continue;
                };
                let diff_id = map_entry.difficulty() as u32;
                let _ = map_entry
                    .map_mut()
                    .with_creature_mut_like_cpp(guid, |creature| {
                        let entry = creature.entry();
                        let spawn_id = creature.spawn_id();
                        if let Some((rt, _)) = state.ensure_runtime(
                            (map_id, instance_id, guid),
                            entry,
                            spawn_id,
                            store,
                        ) {
                            let ctx =
                                build_event_context(creature, target.invoker, field, data, diff_id);
                            let chained =
                                rt.process_events_for(SmartEventType::DataSet, &ctx, Some(store));
                            summary.events_processed += 1;
                            for next in chained {
                                apply_smart_action_to_creature(
                                    creature,
                                    map_id,
                                    instance_id,
                                    guid,
                                    next,
                                    catalogs,
                                    recipients,
                                    creature_names,
                                    deliveries,
                                    summary,
                                );
                            }
                        }
                    });
            }
            other => {
                if let Some(remaining) =
                    crate::smart_script_world_actions::execute_world_smart_action_like_cpp(
                        map_guard,
                        state,
                        map_id,
                        instance_id,
                        guid,
                        other,
                        catalogs,
                        recipients,
                        creature_names,
                        deliveries,
                        summary,
                    )
                {
                    still_deferred.push((map_id, instance_id, guid, remaining));
                }
            }
        }
    }

    // Drain any `SmartGameObjectAI::OnLootStateChanged` (`70`) events recorded during map actions.
    if !summary.pending_go_loot_state_events.is_empty() {
        let go_events = std::mem::take(&mut summary.pending_go_loot_state_events);
        for (m_id, i_id, go_guid, loot_state, unit_guid) in go_events {
            let _ = crate::smart_script_triggers::dispatch_smart_go_loot_state_changed_on_locked_map_like_cpp(
                map_guard,
                state,
                m_id,
                i_id,
                go_guid,
                loot_state,
                unit_guid,
                catalogs,
                summary,
            );
        }
        if !summary.deferred_actions.is_empty() {
            let chained_go = std::mem::take(&mut summary.deferred_actions);
            for (m_id, i_id, g, action) in chained_go {
                if let Some(remaining) =
                    crate::smart_script_world_actions::execute_world_smart_action_like_cpp(
                        map_guard,
                        state,
                        m_id,
                        i_id,
                        g,
                        action,
                        catalogs,
                        recipients,
                        creature_names,
                        deliveries,
                        summary,
                    )
                {
                    still_deferred.push((m_id, i_id, g, remaining));
                }
            }
        }
    }

    // Preserve any newly deferred actions emitted by chained events plus unhandled actions.
    still_deferred.extend(summary.deferred_actions.drain(..));
    summary.deferred_actions = still_deferred;
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_ai::SmartTargetSpec;
    use wow_core::guid::HighGuid;
    use wow_entities::AppliedAuraRef;

    #[test]
    fn extended_creature_smart_actions_mutate_canonical_creature_state_like_cpp() {
        let mut creature = Creature::new(false);
        creature.unit_mut().set_display_id(100, true);
        let guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 50, 1);
        let player_guid = ObjectGuid::create_player(0, 7);
        let catalogs = CreatureTextCatalogsLikeCpp::default();
        let mut deliveries = Vec::new();
        let mut summary = SmartScriptTickSummaryLikeCpp::default();
        let self_target = SmartTargetSpec {
            target_type: SmartTargetType::Self_,
            params: [0; 4],
            position: Position::new(10.0, 20.0, 30.0, 1.5),
            invoker: Some(player_guid),
            stored: Vec::new(),
        };

        // Morph & Mount & Sheath & Root & Visibility & SetHomePos
        assert!(
            apply_extended_creature_smart_action_like_cpp(
                &mut creature,
                0,
                0,
                guid,
                SmartActionOutput::Morph {
                    entry: 0,
                    model_id: 999
                },
                &catalogs,
                &[],
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert_eq!(creature.unit().data().display_id, 999);

        assert!(
            apply_extended_creature_smart_action_like_cpp(
                &mut creature,
                0,
                0,
                guid,
                SmartActionOutput::Morph {
                    entry: 0,
                    model_id: 0
                },
                &catalogs,
                &[],
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert_eq!(creature.unit().data().display_id, 100);

        assert!(
            apply_extended_creature_smart_action_like_cpp(
                &mut creature,
                0,
                0,
                guid,
                SmartActionOutput::Mount {
                    entry: 0,
                    model_id: 555
                },
                &catalogs,
                &[],
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert_eq!(creature.unit().data().mount_display_id, 555);

        assert!(
            apply_extended_creature_smart_action_like_cpp(
                &mut creature,
                0,
                0,
                guid,
                SmartActionOutput::SetSheath { sheath: 1 },
                &catalogs,
                &[],
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert_eq!(creature.unit().sheath_like_cpp(), SheathState::Melee);

        assert!(
            apply_extended_creature_smart_action_like_cpp(
                &mut creature,
                0,
                0,
                guid,
                SmartActionOutput::SetRoot { root: true },
                &catalogs,
                &[],
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert!(
            creature
                .unit()
                .movement_flags_like_cpp()
                .contains(MovementFlag::ROOT)
        );

        assert!(
            apply_extended_creature_smart_action_like_cpp(
                &mut creature,
                0,
                0,
                guid,
                SmartActionOutput::SetVisibility { visible: false },
                &catalogs,
                &[],
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert!(
            creature
                .unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::UNINTERACTIBLE)
        );

        // RemoveAurasFromSpell
        let aura = AppliedAuraRef::new(4242, player_guid, 0, 1);
        creature
            .unit_mut()
            .subsystems_mut()
            .auras
            .applied_auras
            .push(aura);
        assert_eq!(creature.unit().subsystems().auras.applied_auras.len(), 1);
        assert!(
            apply_extended_creature_smart_action_like_cpp(
                &mut creature,
                0,
                0,
                guid,
                SmartActionOutput::RemoveAurasFromSpell {
                    spell_id: 4242,
                    charges: 0,
                    target: self_target.clone(),
                },
                &catalogs,
                &[],
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert!(creature.unit().subsystems().auras.applied_auras.is_empty());

        // AttackStart & AddThreat
        assert!(
            apply_extended_creature_smart_action_like_cpp(
                &mut creature,
                0,
                0,
                guid,
                SmartActionOutput::AttackStart {
                    target: self_target.clone()
                },
                &catalogs,
                &[],
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert!(
            apply_extended_creature_smart_action_like_cpp(
                &mut creature,
                0,
                0,
                guid,
                SmartActionOutput::AddThreat {
                    add: 250,
                    target: self_target.clone()
                },
                &catalogs,
                &[],
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert!(
            creature
                .unit()
                .subsystems()
                .combat
                .threat_value(player_guid)
                .unwrap_or(0.0)
                >= 251.0
        );

        // SetDisableGravity & Set/Add/RemovePower (Wave P2.69)
        assert!(
            apply_extended_creature_smart_action_like_cpp(
                &mut creature,
                0,
                0,
                guid,
                SmartActionOutput::SetDisableGravity { disable: true },
                &catalogs,
                &[],
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert!(
            creature
                .unit()
                .movement_flags_like_cpp()
                .contains(MovementFlag::DISABLE_GRAVITY)
        );
        creature
            .unit_mut()
            .set_power_index(PowerType::Mana, Some(0));
        creature.unit_mut().set_max_power(PowerType::Mana, 500);
        let _ = apply_extended_creature_smart_action_like_cpp(
            &mut creature,
            0,
            0,
            guid,
            SmartActionOutput::SetPower {
                power_type: 0,
                amount: 200,
                target: self_target.clone(),
            },
            &catalogs,
            &[],
            &mut deliveries,
            &mut summary,
        );
        assert_eq!(creature.unit().get_power(PowerType::Mana), 200);
        let _ = apply_extended_creature_smart_action_like_cpp(
            &mut creature,
            0,
            0,
            guid,
            SmartActionOutput::AddPower {
                power_type: 0,
                amount: 150,
                target: self_target.clone(),
            },
            &catalogs,
            &[],
            &mut deliveries,
            &mut summary,
        );
        assert_eq!(creature.unit().get_power(PowerType::Mana), 350);
        let _ = apply_extended_creature_smart_action_like_cpp(
            &mut creature,
            0,
            0,
            guid,
            SmartActionOutput::RemovePower {
                power_type: 0,
                amount: 999,
                target: self_target.clone(),
            },
            &catalogs,
            &[],
            &mut deliveries,
            &mut summary,
        );
        assert_eq!(creature.unit().get_power(PowerType::Mana), 0);

        // ThreatSinglePct, ThreatAllPct, SetActive, SetOrientation (Wave P2.72)
        creature
            .unit_mut()
            .subsystems_mut()
            .combat
            .set_threat(player_guid, 100.0);
        let _ = apply_extended_creature_smart_action_like_cpp(
            &mut creature,
            0,
            0,
            guid,
            SmartActionOutput::ThreatSinglePct {
                delta_pct: 50,
                target: self_target,
            },
            &catalogs,
            &[],
            &mut deliveries,
            &mut summary,
        );
        assert!(
            (creature
                .unit()
                .subsystems()
                .combat
                .threat_value(player_guid)
                .unwrap()
                - 150.0)
                .abs()
                < 0.01
        );
        let _ = apply_extended_creature_smart_action_like_cpp(
            &mut creature,
            0,
            0,
            guid,
            SmartActionOutput::ThreatAllPct { delta_pct: -50 },
            &catalogs,
            &[],
            &mut deliveries,
            &mut summary,
        );
        assert!(
            (creature
                .unit()
                .subsystems()
                .combat
                .threat_value(player_guid)
                .unwrap()
                - 75.0)
                .abs()
                < 0.01
        );
        let _ = apply_extended_creature_smart_action_like_cpp(
            &mut creature,
            0,
            0,
            guid,
            SmartActionOutput::SetActive { active: true },
            &catalogs,
            &[],
            &mut deliveries,
            &mut summary,
        );
        assert!(creature.unit().world().is_active());
        creature.set_ai_home_position(Position::new(0.0, 0.0, 0.0, 1.5));
        let _ = apply_extended_creature_smart_action_like_cpp(
            &mut creature,
            0,
            0,
            guid,
            SmartActionOutput::SetOrientation { orientation: None },
            &catalogs,
            &[],
            &mut deliveries,
            &mut summary,
        );
        assert!((creature.position().orientation - 1.5).abs() < 0.01);
        let _ = apply_extended_creature_smart_action_like_cpp(
            &mut creature,
            0,
            0,
            guid,
            SmartActionOutput::SetOrientation {
                orientation: Some(2.25),
            },
            &catalogs,
            &[],
            &mut deliveries,
            &mut summary,
        );
        assert!((creature.position().orientation - 2.25).abs() < 0.01);

        // SetCorpseDelay, SetHover, SetImmunePc, SetImmuneNpc, SetUninteractible (Wave P2.75)
        for action in [
            SmartActionOutput::SetCorpseDelay {
                timer: 42,
                ignore_decay_ratio: true,
            },
            SmartActionOutput::SetHover { enable: true },
            SmartActionOutput::SetImmunePc { immune: true },
            SmartActionOutput::SetImmuneNpc { immune: true },
            SmartActionOutput::SetUninteractible {
                uninteractible: true,
            },
        ] {
            assert!(
                apply_extended_creature_smart_action_like_cpp(
                    &mut creature,
                    0,
                    0,
                    guid,
                    action,
                    &catalogs,
                    &[],
                    &mut deliveries,
                    &mut summary,
                )
                .is_none()
            );
        }
        assert_eq!(creature.corpse_delay(), 42);
        assert!(creature.ignore_corpse_decay_ratio());
        assert!(
            creature
                .unit()
                .movement_flags_like_cpp()
                .contains(MovementFlag::HOVER)
        );
        let flags = creature.unit().unit_flags_like_cpp();
        assert!(flags.contains(
            UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC | UnitFlags::UNINTERACTIBLE
        ));
        for action in [
            SmartActionOutput::SetHover { enable: false },
            SmartActionOutput::SetImmunePc { immune: false },
            SmartActionOutput::SetImmuneNpc { immune: false },
            SmartActionOutput::SetUninteractible {
                uninteractible: false,
            },
        ] {
            let _ = apply_extended_creature_smart_action_like_cpp(
                &mut creature,
                0,
                0,
                guid,
                action,
                &catalogs,
                &[],
                &mut deliveries,
                &mut summary,
            );
        }
        assert!(
            !creature
                .unit()
                .movement_flags_like_cpp()
                .contains(MovementFlag::HOVER)
        );
        assert!(!creature.unit().unit_flags_like_cpp().intersects(
            UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC | UnitFlags::UNINTERACTIBLE
        ));
    }
}
