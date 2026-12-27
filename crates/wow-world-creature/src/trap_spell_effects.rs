// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Spell effect execution for canonical `GAMEOBJECT_TYPE_TRAP` objects:
//! direct & AoE `SPELL_EFFECT_SCHOOL_DAMAGE` (`2`), `SPELL_EFFECT_APPLY_AURA` (`6`)
//! with Diminishing Returns, `SPELL_EFFECT_PERSISTENT_AREA_AURA` (`27`, Frost Trap
//! `DynamicObject` lifecycle), and `SPELL_EFFECT_SUMMON` (`28`, Snake Trap guardians).

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

use wow_constants::DeathState;
use wow_constants::object::TempSummonType;
use wow_constants::unit::UnitDynFlags;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::FactionTemplateStore;
use wow_data::spell::{implicit_targets as tgt, spell_effect_types};
use wow_data::{
    DifficultyStore, SpellClassOptionsStore, SpellDurationStore, SpellRadiusStore, SpellStore,
};
use wow_entities::{
    Creature, CreatureGuardianRuntimeLikeCpp, DynamicObject, DynamicObjectType, MapObjectRecord,
    PhaseShift, TrapUseSource, Unit,
};
use wow_map::Map;
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{HealthUpdate, SpellNonMeleeDamageLog};
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::spell::{
    SpellCastVisual, SpellGoPkt, SpellMissReason, SpellMissTarget, SpellTargetData,
};
use wow_world_core::entity_update_bridge::unit_values_update_to_update_object;
use wow_world_core::session::{game_time_ms_like_cpp, unix_now_ms_like_cpp};

use crate::creature_area_aura_tick::{
    AreaAuraBroadcastLikeCpp, strip_target_area_aura_on_map_like_cpp,
};
use crate::creature_spell_effects::{
    apply_creature_spell_damage_mitigation_like_cpp, calc_creature_spell_effect_value_like_cpp,
    sync_unit_cc_flags_from_auras_like_cpp,
};
use crate::creature_text_catalogs::CreatureSummonTemplateCatalogsLikeCpp;
use crate::smart_script_pending_casts::{
    apply_smart_cast_aura_to_unit_state_like_cpp, next_smart_cast_guid_like_cpp,
};
use crate::trap_world_tick::{
    is_valid_hostile_trap_target_like_cpp, unit_mut_on_map, unit_ref_on_map,
};

const SPELL_GO_FLAG_DEFAULT_LIKE_CPP: u32 = 0x0000_0100;
const DEFAULT_AOE_TRAP_RADIUS_LIKE_CPP: f32 = 10.0;
const DEFAULT_PERSISTENT_AA_DURATION_MS_LIKE_CPP: i32 = 30_000;
const DEFAULT_TRAP_SUMMON_DURATION_MS_LIKE_CPP: u32 = 15_000;
const MAX_AOE_TRAP_TARGETS_LIKE_CPP: usize = 20;

static TRAP_SUMMON_COUNTER: AtomicI64 = AtomicI64::new(0x4800_0000);

fn next_trap_summon_low_guid() -> i64 {
    TRAP_SUMMON_COUNTER.fetch_add(1, Ordering::Relaxed)
}

struct ActiveTrapDynamicObjectLikeCpp {
    map_id: u16,
    instance_id: u32,
    dynamic_object_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    owner_faction: u32,
    spell_id: i32,
    difficulty_id: u8,
    cast_id: ObjectGuid,
    cast_level: u16,
    center: Position,
    phase: PhaseShift,
    radius: f32,
    duration_remaining_ms: i32,
    aura_effects: Vec<(u32, i32, i32, i32)>,
    applied_targets: Vec<ObjectGuid>,
}

fn active_trap_dynobjs() -> &'static Mutex<Vec<ActiveTrapDynamicObjectLikeCpp>> {
    static STATE: OnceLock<Mutex<Vec<ActiveTrapDynamicObjectLikeCpp>>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(Vec::new()))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_trap_spell_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    difficulty_id: u8,
    trap_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    primary_target_guid: ObjectGuid,
    trap_pos: Position,
    trap_phase: &PhaseShift,
    trap_faction: u32,
    trap_level: u8,
    spell_id: i32,
    source: TrapUseSource,
    now_ms: i64,
    now_unix: i64,
    now_dr_ms: u64,
    spell_store: Option<&SpellStore>,
    diff_store: Option<&DifficultyStore>,
    duration_store: Option<&SpellDurationStore>,
    spell_radius_store: Option<&SpellRadiusStore>,
    spell_class_options_store: Option<&SpellClassOptionsStore>,
    faction_templates: Option<&FactionTemplateStore>,
    summon_templates: Option<&CreatureSummonTemplateCatalogsLikeCpp>,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) -> bool {
    let Some(spell_info) = spell_store.and_then(|s| s.get(spell_id)) else {
        return false;
    };
    let original_caster = if !owner_guid.is_empty() {
        owner_guid
    } else {
        trap_guid
    };
    let cast_id = next_smart_cast_guid_like_cpp(trap_guid.realm_id(), map_id, spell_id);
    let school_mask_u8 = spell_store
        .and_then(|s| s.school_mask_for_difficulty_like_cpp(spell_id, difficulty_id, diff_store))
        .unwrap_or(1)
        .max(1);
    let school_mask = u32::from(school_mask_u8);
    let base_duration_ms = resolve_spell_duration_ms_like_cpp(
        spell_id,
        difficulty_id,
        spell_store,
        diff_store,
        duration_store,
    );

    let mut damage_raw: u32 = 0;
    let mut aura_effects: Vec<(u32, i32, i32, i32)> = Vec::new();
    let mut persistent_aa_effects: Vec<(u32, i32, i32, i32)> = Vec::new();
    let mut persistent_aa_radius: f32 = 0.0;
    let mut summon_effects: Vec<(u32, u32)> = Vec::new();
    let mut aoe_radius: Option<f32> = None;

    let effects = spell_store
        .and_then(|s| s.effects_for_difficulty_like_cpp(spell_id, difficulty_id, diff_store))
        .unwrap_or_else(|| spell_info.effects());

    for eff in effects {
        let is_area = matches!(
            eff.implicit_target_1,
            tgt::TARGET_UNIT_SRC_AREA_ENEMY
                | tgt::TARGET_UNIT_DEST_AREA_ENEMY
                | tgt::TARGET_UNIT_SRC_AREA_ENTRY
        ) || matches!(
            eff.implicit_target_2,
            tgt::TARGET_UNIT_SRC_AREA_ENEMY
                | tgt::TARGET_UNIT_DEST_AREA_ENEMY
                | tgt::TARGET_UNIT_SRC_AREA_ENTRY
        );
        let eff_radius = resolve_effect_radius_like_cpp(
            spell_store,
            spell_id,
            difficulty_id,
            eff.effect_index,
            eff.effect_radius_index_1,
            spell_radius_store,
        );
        let resolved_aoe = if eff_radius > 0.0 {
            eff_radius
        } else {
            DEFAULT_AOE_TRAP_RADIUS_LIKE_CPP
        };
        match eff.effect {
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE => {
                let val = calc_creature_spell_effect_value_like_cpp(eff, 0, 0);
                if val > 0 {
                    damage_raw = damage_raw.saturating_add(val as u32);
                }
                if is_area {
                    aoe_radius = Some(aoe_radius.unwrap_or(0.0).max(resolved_aoe));
                }
            }
            spell_effect_types::SPELL_EFFECT_APPLY_AURA => {
                let val = calc_creature_spell_effect_value_like_cpp(eff, 0, 0);
                aura_effects.push((
                    eff.effect_index,
                    eff.effect_aura,
                    val,
                    eff.effect_misc_value_1,
                ));
                if is_area {
                    aoe_radius = Some(aoe_radius.unwrap_or(0.0).max(resolved_aoe));
                }
            }
            spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA => {
                let val = calc_creature_spell_effect_value_like_cpp(eff, 0, 0);
                persistent_aa_effects.push((
                    eff.effect_index,
                    eff.effect_aura,
                    val,
                    eff.effect_misc_value_1,
                ));
                persistent_aa_radius = persistent_aa_radius.max(resolved_aoe);
            }
            spell_effect_types::SPELL_EFFECT_SUMMON => {
                let entry = u32::try_from(eff.effect_misc_value_1).unwrap_or(0);
                if entry != 0 {
                    let count =
                        calc_creature_spell_effect_value_like_cpp(eff, 0, 0).clamp(1, 10) as u32;
                    summon_effects.push((entry, count));
                }
            }
            _ => {}
        }
    }
    if damage_raw == 0 && spell_info.effect_type == spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE {
        damage_raw = spell_info.effect_base_points.max(0) as u32;
    }

    let targets = collect_trap_spell_targets_like_cpp(
        map,
        owner_guid,
        primary_target_guid,
        trap_pos,
        trap_phase,
        trap_faction,
        source,
        aoe_radius,
        faction_templates,
        group_for_player,
    );

    let mut hit_targets: Vec<ObjectGuid> = Vec::new();
    let mut miss_targets: Vec<SpellMissTarget> = Vec::new();
    let mut pending_broadcasts: Vec<AreaAuraBroadcastLikeCpp> = Vec::new();
    let is_positive = wow_data::represented_spell_is_positive_like_cpp(spell_info);

    for target_guid in &targets {
        let mut target_immune = false;
        if damage_raw > 0 {
            apply_trap_damage_to_target_like_cpp(
                map,
                map_id,
                instance_id,
                difficulty_id,
                original_caster,
                *target_guid,
                cast_id,
                spell_id,
                school_mask,
                school_mask_u8,
                trap_level,
                damage_raw,
                now_unix,
                spell_store,
                diff_store,
                &mut pending_broadcasts,
            );
        }

        if !aura_effects.is_empty()
            && unit_ref_on_map(map, *target_guid).is_some_and(Unit::is_alive)
        {
            let target_is_player = target_guid.is_player();
            let target_flags_extra = if target_guid.is_creature() {
                map.get_typed_creature(*target_guid)
                    .map_or(0, |c| c.lifecycle_metadata().flags_extra)
            } else {
                0
            };
            let dr_input = if base_duration_ms == 0 {
                -1
            } else {
                base_duration_ms
            };
            let dr_res = unit_mut_on_map(map, *target_guid).map(|u| {
                wow_world_spell::resolve_and_advance_diminishing_on_unit_like_cpp(
                    &mut u.subsystems_mut().auras,
                    target_is_player,
                    target_flags_extra,
                    original_caster.is_player(),
                    spell_info,
                    dr_input,
                    now_dr_ms,
                    difficulty_id,
                    diff_store,
                    spell_class_options_store,
                )
            });

            if let Some(dr) = dr_res
                && dr.immune
            {
                target_immune = true;
            } else {
                let effective_dur = dr_res.map_or(dr_input, |r| r.duration_ms);
                let dr_group = dr_res.map_or(wow_entities::DIMINISHING_NONE, |r| r.group);
                let applied = unit_mut_on_map(map, *target_guid).and_then(|u| {
                    let app = apply_smart_cast_aura_to_unit_state_like_cpp(
                        &mut u.subsystems_mut().auras,
                        original_caster,
                        *target_guid,
                        cast_id,
                        spell_id,
                        difficulty_id,
                        u16::from(trap_level),
                        effective_dur,
                        is_positive,
                        &aura_effects,
                    )?;
                    if dr_group != wow_entities::DIMINISHING_NONE {
                        u.subsystems_mut()
                            .auras
                            .apply_diminishing_aura(dr_group, true, now_dr_ms);
                    }
                    sync_unit_cc_flags_from_auras_like_cpp(u);
                    Some((app, u.world().position(), u.world().phase_shift().clone()))
                });
                if let Some((app, pos, phase)) = applied {
                    if !is_positive
                        && target_guid.is_creature()
                        && (original_caster.is_player() || original_caster.is_creature())
                        && let Some(creature) = map.get_typed_creature_mut(*target_guid)
                    {
                        let combat = &mut creature.unit_mut().subsystems_mut().combat;
                        let _ = combat.set_in_combat_with(original_caster, false, false);
                        combat.add_threat(original_caster, 1.0);
                    }
                    pending_broadcasts.push(make_aura_broadcast(
                        map_id,
                        instance_id,
                        *target_guid,
                        pos,
                        phase,
                        cast_id,
                        spell_id,
                        original_caster,
                        &app,
                    ));
                }
            }
        }

        if target_immune && damage_raw == 0 {
            miss_targets.push(SpellMissTarget::new(*target_guid, SpellMissReason::Immune));
        } else {
            hit_targets.push(*target_guid);
        }
    }

    let mut map_dirty = false;
    if !persistent_aa_effects.is_empty() {
        let paa_dur = if base_duration_ms > 0 {
            base_duration_ms
        } else {
            DEFAULT_PERSISTENT_AA_DURATION_MS_LIKE_CPP
        };
        if spawn_trap_persistent_area_aura_like_cpp(
            map,
            map_id,
            instance_id,
            difficulty_id,
            original_caster,
            trap_faction,
            trap_level,
            spell_id,
            cast_id,
            trap_pos,
            trap_phase,
            persistent_aa_radius,
            paa_dur,
            now_ms,
            persistent_aa_effects,
            spell_store,
            diff_store,
            faction_templates,
            group_for_player,
            &mut pending_broadcasts,
        ) {
            map_dirty = true;
        }
    }
    if !summon_effects.is_empty() {
        let summon_dur = if base_duration_ms > 0 {
            base_duration_ms as u32
        } else {
            DEFAULT_TRAP_SUMMON_DURATION_MS_LIKE_CPP
        };
        if spawn_trap_guardian_summons_like_cpp(
            map,
            map_id,
            instance_id,
            difficulty_id,
            original_caster,
            primary_target_guid,
            trap_pos,
            trap_phase,
            trap_faction,
            trap_level,
            spell_id,
            summon_dur,
            now_unix,
            &summon_effects,
            summon_templates,
        ) > 0
        {
            map_dirty = true;
        }
    }

    let spell_go = SpellGoPkt {
        cast_data: Default::default(),
        caster: trap_guid,
        cast_id,
        original_cast_id: ObjectGuid::EMPTY,
        spell_id,
        visual: SpellCastVisual::default(),
        cast_flags: SPELL_GO_FLAG_DEFAULT_LIKE_CPP,
        cast_flags_ex: 0,
        cast_time_ms: u32::try_from(now_ms).unwrap_or_else(|_| game_time_ms_like_cpp()),
        target: SpellTargetData {
            unit: primary_target_guid,
            ..SpellTargetData::default()
        },
        hit_targets,
        miss_targets,
    };
    broadcasts.push(AreaAuraBroadcastLikeCpp {
        map_id,
        instance_id,
        origin: trap_pos,
        phase: trap_phase.clone(),
        direct_player: None,
        bytes: spell_go.to_bytes(),
    });
    broadcasts.extend(pending_broadcasts);
    map_dirty
}

#[allow(clippy::too_many_arguments)]
fn collect_trap_spell_targets_like_cpp(
    map: &Map,
    owner_guid: ObjectGuid,
    primary_target_guid: ObjectGuid,
    trap_pos: Position,
    trap_phase: &PhaseShift,
    trap_faction: u32,
    source: TrapUseSource,
    aoe_radius: Option<f32>,
    faction_templates: Option<&FactionTemplateStore>,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> Vec<ObjectGuid> {
    let Some(radius) = aoe_radius else {
        return if !primary_target_guid.is_empty() {
            vec![primary_target_guid]
        } else {
            Vec::new()
        };
    };
    let owner_group = owner_guid
        .is_player()
        .then(|| group_for_player(owner_guid))
        .flatten();
    let mut cands = map.collect_alive_units_in_radius_like_cpp(trap_pos, radius);
    cands.extend(map.typed_pet_guids_like_cpp());
    let mut scored: Vec<(f32, ObjectGuid)> = Vec::new();
    for cand in cands {
        if !owner_guid.is_empty() || source.check_all_units {
            if let Some(d) = is_valid_hostile_trap_target_like_cpp(
                map,
                cand,
                owner_guid,
                owner_group,
                trap_pos,
                trap_phase,
                trap_faction,
                radius,
                true,
                faction_templates,
                group_for_player,
            ) {
                scored.push((d, cand));
            }
        } else if cand.is_player()
            && let Some(p) = map.get_typed_player(cand)
            && !p.is_game_master_like_cpp()
            && p.unit().is_alive()
            && p.unit().world().phase_shift().can_see(trap_phase)
        {
            let d = trap_pos.distance(&p.unit().world().position());
            if d <= radius + p.unit().data().bounding_radius.max(0.0) {
                scored.push((d, cand));
            }
        }
    }
    scored.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.to_raw_bytes().cmp(&b.1.to_raw_bytes()))
    });
    let mut targets = Vec::new();
    for (_, g) in scored.into_iter().take(MAX_AOE_TRAP_TARGETS_LIKE_CPP) {
        if !targets.contains(&g) {
            targets.push(g);
        }
    }
    if !primary_target_guid.is_empty()
        && !targets.contains(&primary_target_guid)
        && targets.len() < MAX_AOE_TRAP_TARGETS_LIKE_CPP
    {
        targets.push(primary_target_guid);
    }
    targets
}

#[allow(clippy::too_many_arguments)]
fn apply_trap_damage_to_target_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    difficulty_id: u8,
    original_caster: ObjectGuid,
    victim_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_id: i32,
    school_mask: u32,
    school_mask_u8: u8,
    caster_level: u8,
    damage_raw: u32,
    now_unix: i64,
    spell_store: Option<&SpellStore>,
    diff_store: Option<&DifficultyStore>,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) {
    let mut damage_res = Default::default();
    let mut overkill: u32 = 0;
    let mut target_health_after: Option<u64> = None;
    let mut values_update_bytes: Option<Vec<u8>> = None;
    let mut broken_slots: Vec<u8> = Vec::new();
    let mut victim_pos = Position::default();
    let mut victim_phase = PhaseShift::default();
    let mut hit = false;

    if victim_guid.is_creature()
        && let Some(creature) = map.get_typed_creature_mut(victim_guid)
        && creature.is_alive()
    {
        hit = true;
        victim_pos = creature.position();
        victim_phase = creature.unit().world().phase_shift().clone();
        let armor = creature.combat_log_stats_like_cpp().armor;
        let eff_caster_level = if caster_level > 0 {
            caster_level
        } else {
            creature.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8
        };
        damage_res = apply_creature_spell_damage_mitigation_like_cpp(
            creature.unit_mut(),
            armor,
            [0; 7],
            eff_caster_level,
            school_mask,
            0,
            false,
            damage_raw,
        );
        let cur_hp = creature.current_health();
        let final_dmg = damage_res.final_damage;
        overkill = u64::from(final_dmg)
            .saturating_sub(cur_hp)
            .min(u64::from(u32::MAX)) as u32;
        if original_caster.is_player() {
            creature.set_tapped_by_player(original_caster, &[original_caster]);
        }
        let died = final_dmg > 0 && creature.take_damage_before_death_state_like_cpp(final_dmg);
        if died {
            creature.combat_stop();
            creature.set_death_state_runtime(DeathState::Corpse, now_unix);
            if original_caster.is_player() {
                creature
                    .unit_mut()
                    .world_mut()
                    .object_mut()
                    .set_dynamic_flag(UnitDynFlags::Lootable as u32);
            }
        } else {
            if original_caster.is_player() || original_caster.is_creature() {
                let combat = &mut creature.unit_mut().subsystems_mut().combat;
                let _ = combat.set_in_combat_with(original_caster, false, false);
                combat.add_threat(original_caster, final_dmg.max(1) as f32);
            }
            if final_dmg > 0 || damage_res.absorbed > 0 {
                let broken = wow_world_spell::interrupt_unit_auras_on_damage_like_cpp(
                    creature.unit_mut(),
                    false,
                    spell_store,
                    diff_store,
                    None,
                    difficulty_id,
                    Some(spell_id),
                    true,
                    final_dmg > 0,
                    true,
                    unix_now_ms_like_cpp(),
                );
                if !broken.is_empty() {
                    broken_slots.extend(broken.into_iter().map(|(s, _)| s));
                    sync_unit_cc_flags_from_auras_like_cpp(creature.unit_mut());
                }
            }
        }
        target_health_after = Some(creature.current_health());
        values_update_bytes = unit_values_update_to_update_object(
            victim_guid,
            map_id,
            &creature.unit().values_update(),
        )
        .map(|pkt| pkt.to_bytes());
    } else if victim_guid.is_player()
        && let Some(player) = map.get_typed_player_mut(victim_guid)
        && player.unit().is_alive()
    {
        hit = true;
        victim_pos = player.unit().world().position();
        victim_phase = player.unit().world().phase_shift().clone();
        let eff_caster_level = if caster_level > 0 {
            caster_level
        } else {
            player.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8
        };
        damage_res = apply_creature_spell_damage_mitigation_like_cpp(
            player.unit_mut(),
            0,
            [0; 7],
            eff_caster_level,
            school_mask,
            0,
            false,
            damage_raw,
        );
        let cur_hp = player.unit().data().health;
        let final_dmg = damage_res.final_damage;
        overkill = u64::from(final_dmg)
            .saturating_sub(cur_hp)
            .min(u64::from(u32::MAX)) as u32;
        let next_hp = cur_hp.saturating_sub(u64::from(final_dmg));
        player.unit_mut().set_health(next_hp);
        target_health_after = Some(next_hp);
        if next_hp == 0 {
            player.unit_mut().set_death_state(DeathState::JustDied);
        } else if final_dmg > 0 || damage_res.absorbed > 0 {
            let broken = wow_world_spell::interrupt_unit_auras_on_damage_like_cpp(
                player.unit_mut(),
                true,
                spell_store,
                diff_store,
                None,
                difficulty_id,
                Some(spell_id),
                true,
                final_dmg > 0,
                true,
                unix_now_ms_like_cpp(),
            );
            if !broken.is_empty() {
                broken_slots.extend(broken.into_iter().map(|(s, _)| s));
                sync_unit_cc_flags_from_auras_like_cpp(player.unit_mut());
            }
        }
        values_update_bytes = unit_values_update_to_update_object(
            victim_guid,
            map_id,
            &player.unit().values_update(),
        )
        .map(|pkt| pkt.to_bytes());
    }

    if !hit {
        return;
    }
    let direct_player = victim_guid.is_player().then_some(victim_guid);
    if !broken_slots.is_empty() {
        let clear_pkt = AuraUpdate {
            unit_guid: victim_guid,
            update_all: false,
            auras: broken_slots
                .into_iter()
                .map(|slot| AuraInfoLikeCpp {
                    slot,
                    aura_data: None,
                })
                .collect(),
        };
        broadcasts.push(AreaAuraBroadcastLikeCpp {
            map_id,
            instance_id,
            origin: victim_pos,
            phase: victim_phase.clone(),
            direct_player,
            bytes: clear_pkt.to_bytes(),
        });
    }
    let dmg_pkt = SpellNonMeleeDamageLog {
        target: victim_guid,
        caster: original_caster,
        cast_id,
        spell_id,
        visual_id: 0,
        damage: damage_res.final_damage.min(i32::MAX as u32) as i32,
        original_damage: damage_res.original_damage.min(i32::MAX as u32) as i32,
        overkill: if overkill > 0 {
            overkill.min(i32::MAX as u32) as i32
        } else {
            -1
        },
        school_mask: school_mask_u8,
        absorbed: damage_res.absorbed.min(i32::MAX as u32) as i32,
        resisted: damage_res.resisted.min(i32::MAX as u32) as i32,
        shield_block: 0,
        periodic: false,
        flags: 0,
    };
    broadcasts.push(AreaAuraBroadcastLikeCpp {
        map_id,
        instance_id,
        origin: victim_pos,
        phase: victim_phase.clone(),
        direct_player,
        bytes: dmg_pkt.to_bytes(),
    });
    if let Some(hp) = target_health_after {
        broadcasts.push(AreaAuraBroadcastLikeCpp {
            map_id,
            instance_id,
            origin: victim_pos,
            phase: victim_phase.clone(),
            direct_player,
            bytes: HealthUpdate {
                guid: victim_guid,
                health: hp.min(i64::MAX as u64) as i64,
            }
            .to_bytes(),
        });
    }
    if let Some(bytes) = values_update_bytes {
        broadcasts.push(AreaAuraBroadcastLikeCpp {
            map_id,
            instance_id,
            origin: victim_pos,
            phase: victim_phase,
            direct_player,
            bytes,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_trap_persistent_area_aura_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    difficulty_id: u8,
    original_caster: ObjectGuid,
    owner_faction: u32,
    cast_level: u8,
    spell_id: i32,
    cast_id: ObjectGuid,
    center: Position,
    phase: &PhaseShift,
    radius: f32,
    duration_ms: i32,
    now_ms: i64,
    aura_effects: Vec<(u32, i32, i32, i32)>,
    spell_store: Option<&SpellStore>,
    diff_store: Option<&DifficultyStore>,
    faction_templates: Option<&FactionTemplateStore>,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) -> bool {
    let spell_u32 = u32::try_from(spell_id).unwrap_or(0);
    let cast_time_u64 = u64::try_from(now_ms).unwrap_or(0);
    let dyn_guid = match map.create_area_spell_dynamic_object_like_cpp(
        original_caster,
        spell_u32,
        0,
        center,
        radius,
        duration_ms,
        cast_time_u64,
        original_caster.realm_id().max(1),
        instance_id,
    ) {
        Ok(guid) => {
            if let Some(dyn_obj) = map.get_typed_dynamic_object_mut(guid) {
                *dyn_obj.world_mut().phase_shift_mut() = phase.clone();
            }
            guid
        }
        Err(_) => {
            let Ok(low_guid) = map.generate_low_guid_like_cpp(HighGuid::DynamicObject) else {
                return false;
            };
            let guid = ObjectGuid::create_world_object(
                HighGuid::DynamicObject,
                0,
                1,
                map_id,
                instance_id,
                spell_u32,
                low_guid,
            );
            let mut dyn_obj = DynamicObject::new(false);
            dyn_obj.world_mut().object_mut().create(guid);
            if dyn_obj
                .world_mut()
                .set_map(u32::from(map_id), instance_id)
                .is_err()
            {
                return false;
            }
            dyn_obj.world_mut().relocate(center);
            *dyn_obj.world_mut().phase_shift_mut() = phase.clone();
            dyn_obj.world_mut().object_mut().set_entry(spell_u32);
            dyn_obj.world_mut().object_mut().set_scale(1.0);
            dyn_obj.set_caster_guid(original_caster);
            dyn_obj.set_dynamic_object_type(DynamicObjectType::AreaSpell);
            dyn_obj.set_spell_id(spell_id);
            dyn_obj.set_radius(radius);
            dyn_obj.set_cast_time_ms(u32::try_from(cast_time_u64).unwrap_or(u32::MAX));
            dyn_obj.set_duration(duration_ms);
            let Ok(record) = MapObjectRecord::new_dynamic_object(dyn_obj) else {
                return false;
            };
            if map.add_map_object_record_to_map_like_cpp(record).is_err() {
                return false;
            }
            guid
        }
    };

    let mut tracker = ActiveTrapDynamicObjectLikeCpp {
        map_id,
        instance_id,
        dynamic_object_guid: dyn_guid,
        caster_guid: original_caster,
        owner_faction,
        spell_id,
        difficulty_id,
        cast_id,
        cast_level: u16::from(cast_level),
        center,
        phase: phase.clone(),
        radius,
        duration_remaining_ms: duration_ms,
        aura_effects,
        applied_targets: Vec::new(),
    };
    reconcile_trap_dynobj_targets_like_cpp(
        map,
        &mut tracker,
        spell_store,
        diff_store,
        faction_templates,
        group_for_player,
        broadcasts,
    );
    if let Ok(mut list) = active_trap_dynobjs().lock() {
        list.push(tracker);
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn tick_active_trap_dynobjs_on_map_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    diff_i32: i32,
    spell_store: Option<&SpellStore>,
    diff_store: Option<&DifficultyStore>,
    faction_templates: Option<&FactionTemplateStore>,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) -> bool {
    let mut matching: Vec<ActiveTrapDynamicObjectLikeCpp> = Vec::new();
    {
        let Ok(mut list) = active_trap_dynobjs().lock() else {
            return false;
        };
        let mut i = 0;
        while i < list.len() {
            if list[i].map_id == map_id
                && list[i].instance_id == instance_id
                && map
                    .get_typed_dynamic_object(list[i].dynamic_object_guid)
                    .is_some()
            {
                matching.push(list.swap_remove(i));
            } else {
                i += 1;
            }
        }
    }
    if matching.is_empty() {
        return false;
    }

    let mut dirty = false;
    let mut survivors: Vec<ActiveTrapDynamicObjectLikeCpp> = Vec::new();
    for mut entry in matching {
        entry.duration_remaining_ms = entry.duration_remaining_ms.saturating_sub(diff_i32);
        if entry.duration_remaining_ms <= 0 {
            for target_guid in entry.applied_targets.drain(..) {
                strip_target_area_aura_on_map_like_cpp(
                    map,
                    map_id,
                    instance_id,
                    target_guid,
                    entry.spell_id,
                    entry.caster_guid,
                    spell_store,
                    diff_store,
                    broadcasts,
                );
            }
            let _ = map.remove_area_dynamic_object_like_cpp(entry.dynamic_object_guid);
            dirty = true;
            continue;
        }
        if let Some(dyn_obj) = map.get_typed_dynamic_object_mut(entry.dynamic_object_guid) {
            dyn_obj.set_duration(entry.duration_remaining_ms);
        }
        reconcile_trap_dynobj_targets_like_cpp(
            map,
            &mut entry,
            spell_store,
            diff_store,
            faction_templates,
            group_for_player,
            broadcasts,
        );
        survivors.push(entry);
    }
    if !survivors.is_empty()
        && let Ok(mut list) = active_trap_dynobjs().lock()
    {
        list.extend(survivors);
    }
    dirty
}

#[allow(clippy::too_many_arguments)]
fn reconcile_trap_dynobj_targets_like_cpp(
    map: &mut Map,
    entry: &mut ActiveTrapDynamicObjectLikeCpp,
    spell_store: Option<&SpellStore>,
    diff_store: Option<&DifficultyStore>,
    faction_templates: Option<&FactionTemplateStore>,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) {
    let owner_group = entry
        .caster_guid
        .is_player()
        .then(|| group_for_player(entry.caster_guid))
        .flatten();
    let mut candidates = map.collect_alive_units_in_radius_like_cpp(entry.center, entry.radius);
    candidates.extend(map.typed_pet_guids_like_cpp());
    let mut eligible: Vec<ObjectGuid> = Vec::new();
    for cand in candidates {
        if is_valid_hostile_trap_target_like_cpp(
            map,
            cand,
            entry.caster_guid,
            owner_group,
            entry.center,
            &entry.phase,
            entry.owner_faction,
            entry.radius,
            true,
            faction_templates,
            group_for_player,
        )
        .is_some()
            && !eligible.contains(&cand)
        {
            eligible.push(cand);
        }
    }

    let mut still_applied = Vec::new();
    for prev in entry.applied_targets.drain(..) {
        if eligible.contains(&prev) {
            still_applied.push(prev);
        } else {
            strip_target_area_aura_on_map_like_cpp(
                map,
                entry.map_id,
                entry.instance_id,
                prev,
                entry.spell_id,
                entry.caster_guid,
                spell_store,
                diff_store,
                broadcasts,
            );
        }
    }

    for cand in eligible {
        if still_applied.contains(&cand) {
            continue;
        }
        let applied = unit_mut_on_map(map, cand).and_then(|u| {
            let app = apply_smart_cast_aura_to_unit_state_like_cpp(
                &mut u.subsystems_mut().auras,
                entry.caster_guid,
                cand,
                entry.cast_id,
                entry.spell_id,
                entry.difficulty_id,
                entry.cast_level,
                entry.duration_remaining_ms.max(1_000),
                false,
                &entry.aura_effects,
            )?;
            sync_unit_cc_flags_from_auras_like_cpp(u);
            Some((app, u.world().position(), u.world().phase_shift().clone()))
        });
        if let Some((app, pos, phase)) = applied {
            still_applied.push(cand);
            broadcasts.push(make_aura_broadcast(
                entry.map_id,
                entry.instance_id,
                cand,
                pos,
                phase,
                entry.cast_id,
                entry.spell_id,
                entry.caster_guid,
                &app,
            ));
        }
    }
    entry.applied_targets = still_applied;
}

#[allow(clippy::too_many_arguments)]
fn spawn_trap_guardian_summons_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    difficulty_id: u8,
    owner_guid: ObjectGuid,
    primary_target_guid: ObjectGuid,
    trap_pos: Position,
    trap_phase: &PhaseShift,
    owner_faction: u32,
    owner_level: u8,
    spell_id: i32,
    duration_ms: u32,
    now_unix: i64,
    summon_effects: &[(u32, u32)],
    summon_templates: Option<&CreatureSummonTemplateCatalogsLikeCpp>,
) -> usize {
    let mut spawned = 0usize;
    let realm_id = owner_guid.realm_id().max(1);
    for &(entry, count) in summon_effects {
        for idx in 0..count {
            let low_guid = next_trap_summon_low_guid();
            let summon_guid =
                ObjectGuid::create_creature_like_cpp(realm_id, map_id, entry, low_guid);
            let angle = (idx as f32) * std::f32::consts::TAU / (count.max(1) as f32);
            let offset = if count > 1 { 0.8 } else { 0.0 };
            let spawn_pos = Position::new(
                trap_pos.x + angle.cos() * offset,
                trap_pos.y + angle.sin() * offset,
                trap_pos.z,
                trap_pos.orientation,
            );
            let mut creature = Creature::new(false);
            creature
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(summon_guid);
            creature
                .unit_mut()
                .world_mut()
                .object_mut()
                .set_entry(entry);
            if creature
                .unit_mut()
                .world_mut()
                .set_map(u32::from(map_id), instance_id)
                .is_err()
            {
                continue;
            }
            creature.unit_mut().world_mut().relocate(spawn_pos);
            *creature.unit_mut().world_mut().phase_shift_mut() = trap_phase.clone();
            creature.set_ai_home_position(spawn_pos);

            let mut applied_hp = false;
            if let Some(cats) = summon_templates
                && let Some(tpl) = cats.template_store.get(entry)
            {
                let diff = cats.difficulty_store.get_like_cpp(tpl.entry, difficulty_id);
                let lvl = owner_level.max(diff.min_level).max(1);
                creature.unit_mut().set_level(lvl);
                creature.unit_mut().set_class(tpl.unit_class);
                let hp = u64::from(
                    cats.base_stats_store
                        .get_like_cpp(lvl, tpl.unit_class)
                        .generate_health_like_cpp(diff),
                )
                .max(100);
                creature.unit_mut().set_max_health(hp);
                creature.unit_mut().set_health(hp);
                applied_hp = true;
            }
            if !applied_hp {
                creature.unit_mut().set_level(owner_level.max(1));
                let hp = u64::from(owner_level.max(1)) * 12;
                creature.unit_mut().set_max_health(hp);
                creature.unit_mut().set_health(hp);
            }
            let min_dmg = u32::from(owner_level.max(1)).max(5);
            creature.ai_ownership_mut().min_damage = min_dmg;
            creature.ai_ownership_mut().max_damage =
                min_dmg.saturating_add(min_dmg / 2).max(min_dmg + 1);
            if owner_faction != 0 {
                creature.set_faction(owner_faction);
            }
            creature.unit_mut().set_summoned_by_like_cpp(owner_guid);
            creature.unit_mut().set_created_by_like_cpp(owner_guid);
            creature.unit_mut().set_created_by_spell_like_cpp(spell_id);
            creature.unit_mut().subsystems_mut().control.owner_guid = Some(owner_guid);
            creature.init_temp_summon_like_cpp(
                TempSummonType::TimedOrDeadDespawn,
                duration_ms,
                owner_guid,
            );
            let _ = creature.forced_despawn_runtime(duration_ms, 0, now_unix);
            creature.runtime_like_cpp_mut().guardian_runtime_like_cpp =
                Some(CreatureGuardianRuntimeLikeCpp {
                    owner_guid,
                    bonus_spell_damage: 0,
                    cast_cooldown_ms: 0,
                    is_controllable: false,
                    is_puppet: false,
                });
            if !primary_target_guid.is_empty() {
                let combat = &mut creature.unit_mut().subsystems_mut().combat;
                let _ = combat.set_in_combat_with(primary_target_guid, false, false);
                combat.add_threat(primary_target_guid, 1.0);
                creature.unit_mut().set_attacking(Some(primary_target_guid));
            }
            if let Ok(record) = MapObjectRecord::new_creature(creature)
                && map.add_map_object_record_to_map_like_cpp(record).is_ok()
            {
                spawned += 1;
            }
        }
    }
    spawned
}

#[allow(clippy::too_many_arguments)]
fn make_aura_broadcast(
    map_id: u16,
    instance_id: u32,
    target_guid: ObjectGuid,
    origin: Position,
    phase: PhaseShift,
    cast_id: ObjectGuid,
    spell_id: i32,
    caster_guid: ObjectGuid,
    app: &crate::smart_script_pending_casts::SmartScriptAppliedAuraLikeCpp,
) -> AreaAuraBroadcastLikeCpp {
    let pkt = AuraUpdate {
        unit_guid: target_guid,
        update_all: false,
        auras: vec![AuraInfoLikeCpp {
            slot: app.slot,
            aura_data: Some(AuraDataInfoLikeCpp {
                cast_id,
                spell_id,
                spell_visual_id: 0,
                flags: app.aura_flags,
                active_flags: app.effect_mask,
                caster_guid,
                cast_level: app.cast_level,
                applications: app.stack_count,
                duration_ms: Some(app.duration_ms),
                remaining_ms: Some(app.duration_ms),
                points: app.points.clone(),
            }),
        }],
    };
    AreaAuraBroadcastLikeCpp {
        map_id,
        instance_id,
        origin,
        phase,
        direct_player: target_guid.is_player().then_some(target_guid),
        bytes: pkt.to_bytes(),
    }
}

fn resolve_spell_duration_ms_like_cpp(
    spell_id: i32,
    difficulty_id: u8,
    spell_store: Option<&SpellStore>,
    diff_store: Option<&DifficultyStore>,
    duration_store: Option<&SpellDurationStore>,
) -> i32 {
    let Some(dur_idx) = spell_store.and_then(|s| {
        s.duration_index_for_difficulty_like_cpp(spell_id, difficulty_id, diff_store)
    }) else {
        return 0;
    };
    if dur_idx == 0 {
        return 0;
    }
    duration_store
        .and_then(|d| d.get(u32::from(dur_idx)))
        .map_or(0, |e| e.duration)
}

fn resolve_effect_radius_like_cpp(
    spell_store: Option<&SpellStore>,
    spell_id: i32,
    difficulty_id: u8,
    effect_index: u32,
    radius_idx_1: u32,
    radius_store: Option<&SpellRadiusStore>,
) -> f32 {
    let idx = if radius_idx_1 > 0 {
        radius_idx_1
    } else {
        spell_store.map_or(0, |s| {
            s.effect_radius_index_2_like_cpp(spell_id, difficulty_id, effect_index)
        })
    };
    if idx == 0 {
        return 0.0;
    }
    wow_data::spell_effect_radius_like_cpp(idx, radius_store).max(0.0)
}
