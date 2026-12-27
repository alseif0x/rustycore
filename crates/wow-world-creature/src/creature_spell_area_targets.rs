// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Multi-target area and cone target selection for creature/boss `SmartAI` and
//! `BossAI` spell casts (`Spell::SelectImplicitAreaTargets` /
//! `Spell::SelectImplicitConeTargets`, `Spell.cpp:1287-1469`) for Wave P2.188.

use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::FactionTemplateStore;
use wow_data::spell::implicit_targets as tgt;
use wow_data::{
    DifficultyStore, SpellInfo, SpellRadiusStore, SpellStore, SpellTargetRestrictionsStore,
};
use wow_entities::Unit;
use wow_map::Map;

/// Apply `ObjectAreaTargetSelect` and `ObjectTargetSelect` `SpellScript` hooks
/// to a creature's resolved target list against `map` (zero nested locks).
#[allow(dead_code, clippy::too_many_arguments)]
pub(crate) fn filter_creature_cast_targets_with_scripts_like_cpp(
    map: &Map,
    map_id: u16,
    script_store: Option<&wow_data::SpellScriptNamesStoreLikeCpp>,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    targets: &mut Vec<ObjectGuid>,
) -> Vec<wow_world_spell::spell_scripts::ScriptActionLikeCpp> {
    use wow_world_spell::spell_scripts::{
        SpellHookKindLikeCpp as Hk, run_map_target_select_hook_like_cpp,
    };
    let mut actions = run_map_target_select_hook_like_cpp(
        map,
        map_id,
        script_store,
        Hk::ObjectAreaTargetSelect,
        spell_id,
        effect_index,
        caster_guid,
        targets,
    );
    actions.extend(run_map_target_select_hook_like_cpp(
        map,
        map_id,
        script_store,
        Hk::ObjectTargetSelect,
        spell_id,
        effect_index,
        caster_guid,
        targets,
    ));
    actions
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CreatureTargetKind {
    Area {
        dest_on_primary: bool,
        enemy: bool,
        furthest_first: bool,
    },
    Cone {
        to_primary: bool,
        default_180: bool,
        enemy: bool,
    },
}

fn classify_creature_multi_target(
    spell_info: &SpellInfo,
) -> Option<(u32, u32, bool, CreatureTargetKind)> {
    for eff in spell_info.effects().iter().filter(|e| e.effect != 0) {
        for (is_b, raw) in [
            (true, eff.implicit_target_2),
            (false, eff.implicit_target_1),
        ] {
            let kind = match raw {
                tgt::TARGET_UNIT_SRC_AREA_ENEMY => Some(CreatureTargetKind::Area {
                    dest_on_primary: false,
                    enemy: true,
                    furthest_first: false,
                }),
                tgt::TARGET_UNIT_DEST_AREA_ENEMY => Some(CreatureTargetKind::Area {
                    dest_on_primary: true,
                    enemy: true,
                    furthest_first: false,
                }),
                tgt::TARGET_UNIT_SRC_AREA_FURTHEST_ENEMY => Some(CreatureTargetKind::Area {
                    dest_on_primary: false,
                    enemy: true,
                    furthest_first: true,
                }),
                tgt::TARGET_UNIT_SRC_AREA_ALLY => Some(CreatureTargetKind::Area {
                    dest_on_primary: false,
                    enemy: false,
                    furthest_first: false,
                }),
                tgt::TARGET_UNIT_DEST_AREA_ALLY => Some(CreatureTargetKind::Area {
                    dest_on_primary: true,
                    enemy: false,
                    furthest_first: false,
                }),
                tgt::TARGET_UNIT_CONE_ENEMY_24 => Some(CreatureTargetKind::Cone {
                    to_primary: false,
                    default_180: false,
                    enemy: true,
                }),
                tgt::TARGET_UNIT_CONE_180_DEG_ENEMY => Some(CreatureTargetKind::Cone {
                    to_primary: false,
                    default_180: true,
                    enemy: true,
                }),
                tgt::TARGET_UNIT_CONE_CASTER_TO_DEST_ENEMY => Some(CreatureTargetKind::Cone {
                    to_primary: true,
                    default_180: false,
                    enemy: true,
                }),
                tgt::TARGET_UNIT_CONE_ALLY => Some(CreatureTargetKind::Cone {
                    to_primary: false,
                    default_180: false,
                    enemy: false,
                }),
                tgt::TARGET_UNIT_CONE_CASTER_TO_DEST_ALLY => Some(CreatureTargetKind::Cone {
                    to_primary: true,
                    default_180: false,
                    enemy: false,
                }),
                _ => None,
            };
            if let Some(kind) = kind {
                return Some((eff.effect_index, eff.effect_radius_index_1, is_b, kind));
            }
        }
    }
    None
}

fn creature_target_relation_matches(
    caster_guid: ObjectGuid,
    caster_unit: &Unit,
    cand_guid: ObjectGuid,
    cand_unit: &Unit,
    enemy: bool,
    faction_templates: Option<&FactionTemplateStore>,
) -> bool {
    if enemy && cand_guid == caster_guid {
        return false;
    }
    if !enemy && cand_guid == caster_guid {
        return true;
    }
    let cf_id = caster_unit.data().faction_template as u32;
    let tf_id = cand_unit.data().faction_template as u32;
    if let Some(store) = faction_templates
        && let (Some(cf), Some(tf)) = (store.get(cf_id), store.get(tf_id))
    {
        if enemy {
            return !cf.is_friendly_to_like_cpp(tf)
                && (cf.is_hostile_to_like_cpp(tf) || tf.is_hostile_to_like_cpp(cf));
        }
        return !cf.is_hostile_to_like_cpp(tf)
            && !tf.is_hostile_to_like_cpp(cf)
            && (cf.is_friendly_to_like_cpp(tf) || tf.is_friendly_to_like_cpp(cf));
    }
    // Fallback without FactionTemplateStore: creatures target players as enemies
    // and fellow same-faction creatures as allies.
    if enemy {
        cand_guid.is_player()
    } else {
        cand_guid.is_creature() && (cf_id == 0 || tf_id == 0 || cf_id == tf_id)
    }
}

/// Resolve target GUIDs for a `SmartAI`/`BossAI` cast:
/// - Single-target spells return `[primary_target_guid]`.
/// - Area (`15`/`16`/`30`/`31`/`115`) and Cone (`24`/`54`/`59`/`104`/`136`) spells
///   resolve all eligible alive, in-phase units inside the DB2 radius/cone/cap.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_creature_smart_cast_targets_like_cpp(
    map: &Map,
    caster_guid: ObjectGuid,
    caster_position: Position,
    primary_target_guid: ObjectGuid,
    spell_info: Option<&SpellInfo>,
    spell_id: u32,
    difficulty_id: u8,
    spell_store: Option<&SpellStore>,
    difficulty_store: Option<&DifficultyStore>,
    spell_radius_store: Option<&SpellRadiusStore>,
    spell_target_restrictions_store: Option<&SpellTargetRestrictionsStore>,
    faction_template_store: Option<&FactionTemplateStore>,
) -> Vec<ObjectGuid> {
    let Some(info) = spell_info else {
        return vec![primary_target_guid];
    };
    let Some((eff_idx, radius_idx_1, is_slot_b, kind)) = classify_creature_multi_target(info)
    else {
        return vec![primary_target_guid];
    };
    let Some(caster_unit) = map
        .get_typed_creature(caster_guid)
        .map(wow_entities::Creature::unit)
    else {
        return vec![primary_target_guid];
    };
    let caster_world = caster_unit.world();

    let r_idx = if is_slot_b {
        spell_store
            .map_or(0, |s| {
                s.effect_radius_index_2_like_cpp(spell_id as i32, difficulty_id, eff_idx)
            })
            .max(radius_idx_1)
    } else {
        radius_idx_1
    };
    let resolved_radius = wow_data::spell_effect_radius_like_cpp(r_idx, spell_radius_store);
    let radius = if resolved_radius > 0.0 {
        resolved_radius
    } else {
        15.0
    };

    let mut diff_chain = vec![u32::from(difficulty_id)];
    if difficulty_id != 0 {
        if let Some(fallback) = difficulty_store
            .and_then(|d| d.get(u32::from(difficulty_id)))
            .map(|d| u32::from(d.fallback_difficulty_id))
            && !diff_chain.contains(&fallback)
        {
            diff_chain.push(fallback);
        }
        if !diff_chain.contains(&0) {
            diff_chain.push(0);
        }
    }
    let restrictions = spell_target_restrictions_store
        .and_then(|s| s.resolved_for_difficulty_chain_like_cpp(spell_id, diff_chain));
    let max_targets = restrictions.map_or(0usize, |r| usize::from(r.max_targets));
    let cone_degrees_db2 = restrictions.map_or(0.0_f32, |r| r.cone_degrees);

    let primary_pos = if primary_target_guid.is_player() {
        map.get_typed_player(primary_target_guid)
            .map(|p| p.unit().world().position())
    } else if primary_target_guid.is_creature() {
        map.get_typed_creature(primary_target_guid)
            .map(|c| c.unit().world().position())
    } else {
        None
    };

    match kind {
        CreatureTargetKind::Area {
            dest_on_primary,
            enemy,
            furthest_first,
        } => {
            let center = if dest_on_primary {
                primary_pos.unwrap_or(caster_position)
            } else {
                caster_position
            };
            let mut candidates: Vec<(ObjectGuid, f32)> = Vec::new();
            for cand_guid in map.collect_alive_units_in_radius_like_cpp(center, radius) {
                let cand_unit = if cand_guid.is_player() {
                    map.get_typed_player(cand_guid)
                        .map(wow_entities::Player::unit)
                } else if cand_guid.is_creature() {
                    map.get_typed_creature(cand_guid)
                        .map(wow_entities::Creature::unit)
                } else {
                    None
                };
                let Some(cand_unit) = cand_unit else {
                    continue;
                };
                if !cand_unit.world().in_same_phase(caster_world) {
                    continue;
                }
                let pos = cand_unit.world().position();
                let reach = cand_unit.data().bounding_radius.max(0.0);
                let dist2d = center.distance_2d(&pos);
                if dist2d > radius + reach || (pos.z - center.z).abs() > radius + reach {
                    continue;
                }
                if !creature_target_relation_matches(
                    caster_guid,
                    caster_unit,
                    cand_guid,
                    cand_unit,
                    enemy,
                    faction_template_store,
                ) {
                    continue;
                }
                candidates.push((cand_guid, dist2d));
            }
            if furthest_first {
                candidates.sort_by(|a, b| {
                    b.1.total_cmp(&a.1)
                        .then_with(|| a.0.to_raw_bytes().cmp(&b.0.to_raw_bytes()))
                });
            }
            if max_targets > 0 && candidates.len() > max_targets {
                candidates.truncate(max_targets);
            }
            candidates.into_iter().map(|(g, _)| g).collect()
        }
        CreatureTargetKind::Cone {
            to_primary,
            default_180,
            enemy,
        } => {
            let mut cone_src = caster_position;
            if to_primary
                && let Some(dst) = primary_pos
                && cone_src.distance_2d(&dst) > 0.1
            {
                cone_src.orientation = cone_src.angle_to(&dst);
            }
            let cone_deg = if cone_degrees_db2 != 0.0 {
                cone_degrees_db2
            } else if default_180 {
                180.0
            } else {
                90.0
            };
            let cone_rad = cone_deg.abs().to_radians();
            let front_cone = cone_deg >= 0.0;
            let mut candidates: Vec<ObjectGuid> = Vec::new();
            for cand_guid in map.collect_alive_units_in_radius_like_cpp(caster_position, radius) {
                let cand_unit = if cand_guid.is_player() {
                    map.get_typed_player(cand_guid)
                        .map(wow_entities::Player::unit)
                } else if cand_guid.is_creature() {
                    map.get_typed_creature(cand_guid)
                        .map(wow_entities::Creature::unit)
                } else {
                    None
                };
                let Some(cand_unit) = cand_unit else {
                    continue;
                };
                if !cand_unit.world().in_same_phase(caster_world) {
                    continue;
                }
                let pos = cand_unit.world().position();
                let reach = cand_unit.data().bounding_radius.max(0.0);
                let dist2d = cone_src.distance_2d(&pos);
                if dist2d > radius + reach || (pos.z - cone_src.z).abs() > radius + reach {
                    continue;
                }
                let boundary_overlap =
                    dist2d <= caster_unit.data().bounding_radius.max(0.0) + reach;
                if !boundary_overlap && cone_src.has_in_arc(&pos, cone_rad) != front_cone {
                    continue;
                }
                if !creature_target_relation_matches(
                    caster_guid,
                    caster_unit,
                    cand_guid,
                    cand_unit,
                    enemy,
                    faction_template_store,
                ) {
                    continue;
                }
                candidates.push(cand_guid);
            }
            if max_targets > 0 && candidates.len() > max_targets {
                candidates.truncate(max_targets);
            }
            candidates
        }
    }
}
