// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Temporary creature summoning and template application for SmartAI and boss
//! encounter dispatch, split from `smart_script_world_actions.rs` (`L7` / `L15`).

use std::sync::atomic::{AtomicI64, Ordering};

use wow_ai::SmartTargetSpec;
use wow_core::{ObjectGuid, Position};
use wow_entities::{Creature, MapObjectRecord};
use wow_map::MapManager;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_catalogs::CreatureSummonTemplateCatalogsLikeCpp;
use crate::smart_script_go_and_world_actions::resolve_world_object_targets_like_cpp;
use crate::smart_script_runtime::SmartScriptTickSummaryLikeCpp;

/// Non-colliding counter range for runtime SmartAI temporary summons.
static SMART_SUMMON_COUNTER: AtomicI64 = AtomicI64::new(0x4000_0000);

fn next_smart_summon_low_guid() -> i64 {
    SMART_SUMMON_COUNTER.fetch_add(1, Ordering::Relaxed)
}

struct DeterministicSummonRandomLikeCpp(u64);

impl DeterministicSummonRandomLikeCpp {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl wow_data::CreatureModelSelectionRandomLikeCpp for DeterministicSummonRandomLikeCpp {
    fn weighted_model_roll_like_cpp(&mut self, total_weight: f32) -> f32 {
        if total_weight <= 0.0 || !total_weight.is_finite() {
            return 0.0;
        }
        let unit = ((self.next_u64() >> 40) as f32) / ((1_u32 << 24) as f32);
        (unit * total_weight).clamp(0.0, total_weight)
    }

    fn other_gender_roll_zero_like_cpp(&mut self) -> bool {
        (self.next_u64() & 1) == 0
    }
}

#[derive(Clone, Copy)]
enum TemplateApplyModeLikeCpp {
    Summon { summoner_faction: u32 },
    UpdateEntry { update_level: bool },
}

fn apply_creature_template_like_cpp(
    creature: &mut Creature,
    entry: u32,
    difficulty_id: u8,
    seed: u64,
    mode: TemplateApplyModeLikeCpp,
    catalogs: &CreatureSummonTemplateCatalogsLikeCpp,
) -> bool {
    let Some(template) = catalogs.template_store.get(entry) else {
        return false;
    };
    let mut rng = DeterministicSummonRandomLikeCpp(seed);
    let difficulty = catalogs
        .difficulty_store
        .get_like_cpp(template.entry, difficulty_id);
    let level = match mode {
        TemplateApplyModeLikeCpp::Summon { .. }
        | TemplateApplyModeLikeCpp::UpdateEntry { update_level: true } => {
            if difficulty.min_level >= difficulty.max_level {
                difficulty.min_level
            } else {
                let span = u64::from(difficulty.max_level - difficulty.min_level) + 1;
                difficulty.min_level + (rng.next_u64() % span) as u8
            }
        }
        TemplateApplyModeLikeCpp::UpdateEntry {
            update_level: false,
        } => creature.level(),
    };
    match mode {
        TemplateApplyModeLikeCpp::Summon { summoner_faction } => {
            let faction = if template.faction != 0 {
                template.faction
            } else {
                summoner_faction
            };
            if faction != 0 {
                creature.set_faction(faction);
            }
            creature.unit_mut().set_level(level);
        }
        TemplateApplyModeLikeCpp::UpdateEntry { update_level } => {
            creature
                .unit_mut()
                .world_mut()
                .object_mut()
                .set_entry(entry);
            creature.set_faction(template.faction);
            creature.set_npc_flags_runtime_like_cpp(template.npc_flags as u32);
            creature.set_npc_flags2_runtime_like_cpp((template.npc_flags >> 32) as u32);
            if update_level {
                creature.unit_mut().set_level(level);
            }
        }
    }
    creature.unit_mut().set_class(template.unit_class);
    if template.scale > 0.0 {
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_scale(template.scale);
    }
    let base_stats = catalogs
        .base_stats_store
        .get_like_cpp(level, template.unit_class);
    let health_rate = catalogs
        .health_rates
        .modifier_for_classification_like_cpp(template.classification);
    let scaled_hp =
        u64::from((base_stats.generate_health_like_cpp(difficulty) as f32 * health_rate) as u32);
    match mode {
        TemplateApplyModeLikeCpp::Summon { .. } => {
            let final_hp = if scaled_hp > 0 { scaled_hp } else { 1000 };
            creature.unit_mut().set_max_health(final_hp);
            creature.unit_mut().set_health(final_hp);
        }
        TemplateApplyModeLikeCpp::UpdateEntry { .. } => {
            // Keep existing max HP when test/runtime fixtures omit base-stats rows (`scaled_hp == 0`).
            let final_hp = if scaled_hp > 0 {
                scaled_hp
            } else {
                creature.max_health()
            };
            let prev_hp = creature.current_health();
            creature.unit_mut().set_max_health(final_hp);
            if prev_hp > 0 {
                creature.unit_mut().set_health(prev_hp.min(final_hp));
            }
        }
    }
    if let Some(model) =
        template.choose_display_model_like_cpp(&catalogs.model_info_store, None, &mut rng)
    {
        let dims = catalogs
            .model_info_store
            .get(model.creature_display_id)
            .map(|m| wow_entities::CreatureModelDimensions {
                bounding_radius: m.bounding_radius,
                combat_reach: m.combat_reach,
            });
        creature.set_display_id(model.creature_display_id, true, dims);
    }
    use wow_constants::creature::CreatureFlagsExtra;
    use wow_constants::unit::{
        UNIT_FLAGS_ALLOWED_LIKE_CPP, UNIT_FLAGS2_ALLOWED_LIKE_CPP, UNIT_FLAGS3_ALLOWED_LIKE_CPP,
        UnitFlags, UnitFlags2, UnitFlags3,
    };
    let mut f1 = UnitFlags::from_bits_truncate(template.unit_flags & UNIT_FLAGS_ALLOWED_LIKE_CPP);
    if matches!(mode, TemplateApplyModeLikeCpp::UpdateEntry { .. }) {
        f1.remove(UnitFlags::IN_COMBAT);
        if creature.is_in_combat() {
            f1.insert(UnitFlags::IN_COMBAT);
        }
        creature.unit_mut().set_can_dual_wield_like_cpp(
            CreatureFlagsExtra::from_bits_truncate(template.flags_extra)
                .contains(CreatureFlagsExtra::USE_OFFHAND_ATTACK),
        );
    }
    creature.unit_mut().set_unit_flags_like_cpp(f1);
    creature
        .unit_mut()
        .set_unit_flags2_like_cpp(UnitFlags2::from_bits_truncate(
            template.unit_flags2 & UNIT_FLAGS2_ALLOWED_LIKE_CPP,
        ));
    creature
        .unit_mut()
        .set_unit_flags3_like_cpp(UnitFlags3::from_bits_truncate(
            template.unit_flags3 & UNIT_FLAGS3_ALLOWED_LIKE_CPP,
        ));
    creature.set_regenerate_health(template.regen_health);

    // C++ `Creature::UpdateLevelDependantStats` / `Unit::CalculateDisplayPowerType`
    // (`Creature.cpp:621-642, 1954-1978`): resolve display power from `ChrClasses.db2`
    // (default `POWER_MANA`) and populate initial max/current power.
    let display_power_u8 = catalogs
        .chr_classes_store
        .as_deref()
        .and_then(|store| store.get(u32::from(template.unit_class)))
        .map_or(wow_constants::PowerType::Mana as u8, |e| e.display_power);
    let power_type = match display_power_u8 {
        1 => wow_constants::PowerType::Rage,
        2 => wow_constants::PowerType::Focus,
        3 => wow_constants::PowerType::Energy,
        5 => wow_constants::PowerType::Runes,
        6 => wow_constants::PowerType::RunicPower,
        _ => wow_constants::PowerType::Mana,
    };
    let base_mana = i32::try_from(base_stats.base_mana).unwrap_or(i32::MAX);
    let initial_power = catalogs.power_type_store.as_deref().map_or_else(
        || {
            let max_power = if power_type == wow_constants::PowerType::Mana {
                i32::try_from(base_stats.generate_mana_like_cpp(difficulty)).unwrap_or(i32::MAX)
            } else {
                0
            };
            wow_data::character_progression::CreatureInitialPowerLikeCpp {
                max_power,
                power: max_power,
            }
        },
        |store| {
            store.creature_initial_power_like_cpp(
                power_type as i8,
                base_mana,
                difficulty.mana_modifier,
            )
        },
    );
    creature.set_power_type(power_type);
    creature
        .unit_mut()
        .set_max_power(power_type, initial_power.max_power);
    creature
        .unit_mut()
        .set_power(power_type, initial_power.power);

    // C++ `Creature::UpdateLevelDependantStats` + `CalculateMinMaxDamage`
    // (`Creature.cpp:1611-1629`, `StatSystem.cpp:976-1023`): seed melee min/max damage,
    // damage school, and combat-log stats (`attack_power`, `ranged_attack_power`, `armor`).
    let base_damage = base_stats.generate_base_damage_like_cpp(difficulty);
    let base_ap_value = (base_stats.attack_power as f32 / 14.0) * template.base_variance;
    let min_damage = (base_damage + base_ap_value) * difficulty.damage_modifier;
    let max_damage = (base_damage * 1.5 + base_ap_value) * difficulty.damage_modifier;
    if min_damage > 0.0 || max_damage > 0.0 {
        let clamped_min = min_damage.max(0.0);
        let clamped_max = max_damage.max(clamped_min);
        creature.unit_mut().set_weapon_damage(
            wow_constants::WeaponAttackType::BaseAttack,
            clamped_min,
            clamped_max,
        );
        let ai_state = creature.ai_ownership_mut();
        ai_state.min_damage = clamped_min as u32;
        ai_state.max_damage = clamped_max as u32;
    }
    creature.set_melee_damage_school_like_cpp(template.damage_school);
    creature.set_combat_log_stats_like_cpp(wow_entities::CreatureCombatLogStatsLikeCpp {
        attack_power: (base_stats.attack_power as f32) as i32,
        ranged_attack_power: (base_stats.ranged_attack_power as f32) as i32,
        spell_power: 0,
        armor: (base_stats.generate_armor_like_cpp(difficulty) as f32) as i32,
    });

    // C++ `Creature::InitEntry` -> `LoadEquipment(1, false)` (`Creature.cpp:528-529, 1931-1952`):
    // apply default equipment template row `id = 1` when present.
    if let Some(equip) = catalogs
        .equipment_store
        .as_deref()
        .and_then(|store| store.get(entry, 1))
    {
        creature.set_equipment_id_like_cpp(1);
        for (slot, item) in equip.items.iter().enumerate() {
            creature.unit_mut().set_virtual_item(
                slot,
                (item.item_id != 0).then_some(wow_entities::VisibleItemValues {
                    item_id: item.item_id as i32,
                    item_appearance_mod_id: item.appearance_mod_id,
                    item_visual: item.item_visual,
                }),
            );
        }
    }

    // C++ `Creature::Create` / `UpdateEntry` -> `LoadCreaturesAddon` (`Creature.cpp:587-588, 674,
    // 1140, 2722-2797`): apply `creature_template_addon` (`spawn_id == 0`) or default melee sheath.
    let addon = catalogs
        .addon_store
        .as_deref()
        .and_then(|store| store.get_for_creature_like_cpp(0, entry));
    if addon.is_none() {
        creature
            .unit_mut()
            .set_sheath_like_cpp(wow_constants::unit::SheathState::Melee);
    }
    let _ = creature.apply_creatures_addon_lifecycle_like_cpp(addon.as_ref());
    true
}

fn apply_creature_summon_template_like_cpp(
    summon: &mut Creature,
    entry: u32,
    difficulty_id: u8,
    summoner_faction: u32,
    seed: u64,
    catalogs: &CreatureSummonTemplateCatalogsLikeCpp,
) -> bool {
    apply_creature_template_like_cpp(
        summon,
        entry,
        difficulty_id,
        seed,
        TemplateApplyModeLikeCpp::Summon { summoner_faction },
        catalogs,
    )
}

/// C++ `SMART_ACTION_UPDATE_TEMPLATE` (`36`, `SmartScript.cpp:1025-1031`, `Creature.cpp:577-686`).
/// Applies template entry/faction/npc_flags/level (optional)/max HP (preserving `prev_hp > 0`
/// clamped to new max HP)/display/scale/allowed unit flags (preserving `IN_COMBAT`)/dual-wield/
/// `regen_health` without mutating `ObjectGuid`. No-op if `entry == 0` or template is absent.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_update_template_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    entry: u32,
    update_level: bool,
    target: &SmartTargetSpec,
    summon_templates: Option<&CreatureSummonTemplateCatalogsLikeCpp>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let Some(cats) = summon_templates else {
        return;
    };
    if entry == 0 || cats.template_store.get(entry).is_none() {
        return;
    }
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    let difficulty_id = map_entry.difficulty();
    let mut mutated = false;
    for target_guid in resolve_world_object_targets_like_cpp(
        map_entry.map(),
        guid,
        map_id,
        instance_id,
        target,
        recipients,
    ) {
        if !target_guid.is_creature() {
            continue;
        }
        let seed =
            (target_guid.counter() as u64) ^ (u64::from(entry) << 32) ^ (u64::from(map_id) << 48);
        if map_entry
            .map_mut()
            .with_creature_mut_like_cpp(target_guid, |c| {
                apply_creature_template_like_cpp(
                    c,
                    entry,
                    difficulty_id,
                    seed,
                    TemplateApplyModeLikeCpp::UpdateEntry { update_level },
                    cats,
                )
            })
            .unwrap_or(false)
        {
            mutated = true;
        }
    }
    if mutated {
        summary.state_mutations += 1;
        summary.mark_visibility_dirty_like_cpp(map_id, instance_id);
    }
}

/// Spawn a temporary creature on the canonical `Map` owned by `summoner_guid`.
/// Shared by `SMART_ACTION_SUMMON_CREATURE` (`SmartScript.cpp:12`) and boss encounter
/// `SummonCreature` dispatch (`L15`).
///
/// When `summon_templates` contains `entry`, applies `CreatureTemplate` faction (falling back to
/// non-zero `summoner_faction` when `0`), deterministic level in `min..=max`, difficulty/class
/// base-stats health scaled by `health_rates` (falling back to `1000` HP when `0`), display model
/// and dimensions via `choose_display_model_like_cpp`, class, scale, allowed unit flags, and
/// `regen_health`. Otherwise falls back to non-zero `summoner_faction` and `1000` HP.
/// Does not emit `UpdateObject` create packets; schedules `forced_despawn_runtime` if `duration_ms > 0`.
#[allow(clippy::too_many_arguments)]
pub fn summon_temporary_creature_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    summoner_guid: ObjectGuid,
    entry: u32,
    position: Option<Position>,
    duration_ms: u32,
    attack_invoker: bool,
    invoker: Option<ObjectGuid>,
    summon_templates: Option<&CreatureSummonTemplateCatalogsLikeCpp>,
) -> Option<ObjectGuid> {
    let default_type = if duration_ms > 0 {
        wow_constants::object::TempSummonType::TimedOrDeadDespawn
    } else {
        wow_constants::object::TempSummonType::ManualDespawn
    };
    summon_temporary_creature_with_type_like_cpp(
        map_guard,
        map_id,
        instance_id,
        summoner_guid,
        entry,
        position,
        default_type,
        duration_ms,
        attack_invoker,
        invoker,
        summon_templates,
    )
}

/// Spawn a temporary creature on the canonical `Map` with an explicit C++ `TempSummonType` (`1..=8`,
/// `Object.cpp:2031-2060`, `TemporarySummon.cpp:73-196`).
#[allow(clippy::too_many_arguments)]
pub fn summon_temporary_creature_with_type_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    summoner_guid: ObjectGuid,
    entry: u32,
    position: Option<Position>,
    summon_type: wow_constants::object::TempSummonType,
    duration_ms: u32,
    attack_invoker: bool,
    invoker: Option<ObjectGuid>,
    summon_templates: Option<&CreatureSummonTemplateCatalogsLikeCpp>,
) -> Option<ObjectGuid> {
    if entry == 0 {
        return None;
    }
    let map_entry = map_guard.find_map_mut(u32::from(map_id), instance_id)?;
    let difficulty_id = map_entry.difficulty();
    let (summoner_pos, summoner_faction, summoner_victim) = map_entry
        .map()
        .get_typed_creature(summoner_guid)
        .map(|c| (c.position(), c.faction(), c.unit().attacking()))?;
    let spawn_pos = position.unwrap_or(summoner_pos);
    let low_guid = next_smart_summon_low_guid();
    let summon_guid =
        ObjectGuid::create_creature_like_cpp(summoner_guid.realm_id(), map_id, entry, low_guid);

    let mut summon = Creature::new(false);
    summon
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(summon_guid);
    summon.unit_mut().world_mut().object_mut().set_entry(entry);
    summon
        .unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .ok()?;
    summon.unit_mut().world_mut().relocate(spawn_pos);
    summon.set_ai_home_position(spawn_pos);
    let seed = (low_guid as u64) ^ (u64::from(entry) << 32) ^ (u64::from(map_id) << 48);
    if !summon_templates.is_some_and(|cats| {
        apply_creature_summon_template_like_cpp(
            &mut summon,
            entry,
            difficulty_id,
            summoner_faction,
            seed,
            cats,
        )
    }) {
        if summoner_faction != 0 {
            summon.set_faction(summoner_faction);
        }
        summon.unit_mut().set_max_health(1000);
        summon.unit_mut().set_health(1000);
    }
    summon.init_temp_summon_like_cpp(summon_type, duration_ms, summoner_guid);
    if duration_ms > 0 {
        let _ = summon.forced_despawn_runtime(duration_ms, 0, unix_now());
    }
    if attack_invoker && let Some(victim) = invoker.or(summoner_victim) {
        let combat = &mut summon.unit_mut().subsystems_mut().combat;
        let _ = combat.set_in_combat_with(victim, false, false);
        combat.add_threat(victim, 1.0);
        summon.unit_mut().set_attacking(Some(victim));
    }
    let record = MapObjectRecord::new_creature(summon).ok()?;
    map_entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(record)
        .ok()?;
    Some(summon_guid)
}

/// Advance C++ 3.4.3 `TempSummon::Update(uint32 diff)` (`TemporarySummon.cpp:73-186`) across all
/// active canonical maps under a single short `MapManager` lock, removing expired temporary
/// summons and recording dirty `(map_id, instance_id)` entries for visibility refresh.
///
/// Returns `(map_id, instance_id, summon_guid, summoner_guid)` for each unsummoned creature.
pub fn tick_temporary_summons_on_maps_like_cpp(
    manager: &wow_world_core::session::SharedCanonicalMapManager,
    diff_ms: u32,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> Vec<(u16, u32, ObjectGuid, ObjectGuid)> {
    tick_temporary_summons_with_entry_on_maps_like_cpp(manager, diff_ms, dirty_maps)
        .into_iter()
        .map(
            |(map_id, instance_id, summon_guid, _entry, summoner_guid)| {
                (map_id, instance_id, summon_guid, summoner_guid)
            },
        )
        .collect()
}

/// Same as [`tick_temporary_summons_on_maps_like_cpp`], additionally returning the unsummoned
/// creature's `entry` (`(map_id, instance_id, summon_guid, summon_entry, summoner_guid)`) so
/// callers can dispatch `SMART_EVENT_SUMMON_DESPAWNED` (`35`) and `BossAI::SummonedCreatureDespawn`.
pub fn tick_temporary_summons_with_entry_on_maps_like_cpp(
    manager: &wow_world_core::session::SharedCanonicalMapManager,
    diff_ms: u32,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> Vec<(u16, u32, ObjectGuid, u32, ObjectGuid)> {
    if diff_ms == 0 {
        return Vec::new();
    }
    let mut to_remove: Vec<(u16, u32, ObjectGuid, u32, ObjectGuid)> = Vec::new();
    let Ok(mut map_guard) = manager.lock() else {
        return to_remove;
    };
    map_guard.do_for_all_maps_mut(|managed| {
        let Ok(map_id) = u16::try_from(managed.map_id()) else {
            return;
        };
        let instance_id = managed.instance_id();
        let creature_guids: Vec<ObjectGuid> = managed
            .map()
            .typed_combat_unit_guids_like_cpp()
            .into_iter()
            .filter(ObjectGuid::is_creature)
            .collect();
        for guid in creature_guids {
            let mut due = None;
            let _ = managed.map_mut().with_creature_mut_like_cpp(guid, |c| {
                if let Some(state) = c.temp_summon_state_like_cpp()
                    && c.tick_temp_summon_like_cpp(diff_ms)
                {
                    due = Some((c.entry(), state.summoner_guid));
                }
            });
            if let Some((entry, summoner_guid)) = due {
                to_remove.push((map_id, instance_id, guid, entry, summoner_guid));
            }
        }
    });
    for &(map_id, instance_id, summon_guid, entry, summoner_guid) in &to_remove {
        if let Some(managed) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
            let is_puppet = managed
                .map()
                .get_typed_creature(summon_guid)
                .is_some_and(wow_entities::Creature::is_puppet_unit_type_like_cpp);
            if is_puppet {
                let _ = wow_world_entities::remove_charmed_by_on_map_like_cpp(
                    managed.map_mut(),
                    summon_guid,
                    Some(summoner_guid),
                );
            }
            crate::guardian_ai_tick::unlink_dead_guardian_from_owner_like_cpp(
                managed.map_mut(),
                summoner_guid,
                summon_guid,
                entry,
            );
        }
        let _ =
            wow_world_core::session::remove_canonical_creature_map_object_on_locked_map_like_cpp(
                &mut map_guard,
                u32::from(map_id),
                instance_id,
                summon_guid,
            );
        if !dirty_maps.contains(&(map_id, instance_id)) {
            dirty_maps.push((map_id, instance_id));
        }
    }
    to_remove
}

/// Dispatch C++ `TempSummon::UnSummon` -> `SmartAI::SummonedCreatureDespawn`
/// (`TemporarySummon.cpp:320-347`, `SmartAI.cpp:650-653`, `SMART_EVENT_SUMMON_DESPAWNED = 35`)
/// for every temporary summon removed this tick (timer expiry or corpse decay), removing each
/// despawned summon's own SmartAI runtime and delivering any resulting packets outside locks.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_temp_summon_despawned_smart_scripts_like_cpp(
    catalogs: &crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp,
    manager: &wow_world_core::session::SharedCanonicalMapManager,
    despawned: &[(u16, u32, ObjectGuid, u32, ObjectGuid)],
    fire_self_on_despawn_from_index: usize,
    registry: &wow_world_core::session::directory::PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    creature_names: Option<&std::collections::HashMap<u32, String>>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    if despawned.is_empty() {
        return 0;
    }
    let has_scripts = !catalogs.smart_scripts.is_empty();
    let recipients = if has_scripts {
        registry.creature_text_recipients(group_for_player)
    } else {
        Vec::new()
    };
    let mut deliveries = Vec::new();
    let spawn_group_start = summary.pending_spawn_group_actions.len();
    let game_event_start = summary.pending_game_event_controls.len();
    let mut new_game_event_controls = Vec::new();
    if let Ok(mut map_guard) = manager.lock() {
        let mut new_spawn_group_actions = Vec::new();
        if let Ok(mut state) = catalogs.smart_runtime_state.lock() {
            let store = catalogs.smart_scripts.as_ref();
            for (idx, &(map_id, instance_id, summon_guid, summon_entry, summoner_guid)) in
                despawned.iter().enumerate()
            {
                if has_scripts && idx >= fire_self_on_despawn_from_index {
                    crate::smart_script_combat::dispatch_temp_summon_on_despawn_like_cpp(
                        &map_guard,
                        &mut state,
                        map_id,
                        instance_id,
                        summon_guid,
                        summon_entry,
                        catalogs,
                        summary,
                    );
                }
                state.remove(map_id, instance_id, summon_guid);
                if !has_scripts || !summoner_guid.is_creature() {
                    continue;
                }
                let Some(map) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                    continue;
                };
                let diff_id = map.difficulty() as u32;
                let _ = map
                    .map_mut()
                    .with_creature_mut_like_cpp(summoner_guid, |summoner| {
                        let entry = summoner.entry();
                        let spawn_id = summoner.spawn_id();
                        if let Some((rt, newly_created)) = state.ensure_runtime(
                            (map_id, instance_id, summoner_guid),
                            entry,
                            spawn_id,
                            store,
                        ) {
                            let ctx = crate::smart_script_runtime::build_event_context(
                                summoner,
                                Some(summon_guid),
                                summon_entry,
                                0,
                                diff_id,
                            );
                            let mut actions = if newly_created {
                                rt.on_initialize(Some(store), &ctx)
                            } else {
                                Vec::new()
                            };
                            actions.extend(rt.process_events_for(
                                wow_ai::SmartEventType::SummonDespawned,
                                &ctx,
                                Some(store),
                            ));
                            summary.events_processed += 1;
                            for action in actions {
                                crate::smart_script_runtime::apply_smart_action_to_creature(
                                    summoner,
                                    map_id,
                                    instance_id,
                                    summoner_guid,
                                    action,
                                    catalogs,
                                    &recipients,
                                    creature_names,
                                    &mut deliveries,
                                    summary,
                                );
                            }
                        }
                    });
            }
            if !summary.deferred_actions.is_empty() {
                crate::smart_script_actions::execute_map_smart_actions_like_cpp(
                    &mut map_guard,
                    &mut state,
                    &[],
                    catalogs,
                    &recipients,
                    creature_names,
                    &mut deliveries,
                    summary,
                );
            }
            new_spawn_group_actions =
                summary.pending_spawn_group_actions[spawn_group_start..].to_vec();
            new_game_event_controls =
                summary.pending_game_event_controls[game_event_start..].to_vec();
            for &(m, i) in &summary.visibility_dirty_maps {
                if !dirty_maps.contains(&(m, i)) {
                    dirty_maps.push((m, i));
                }
            }
        }
        if !new_spawn_group_actions.is_empty()
            && let Some(hook) = catalogs.spawn_group_hook.as_deref()
        {
            for req in new_spawn_group_actions {
                if let Some(map_entry) =
                    map_guard.find_map_mut(u32::from(req.map_id), req.instance_id)
                    && hook(
                        map_entry.map_mut(),
                        req.group_id,
                        req.spawn,
                        req.spawn_flags,
                    )
                {
                    summary.state_mutations += 1;
                    if !dirty_maps.contains(&(req.map_id, req.instance_id)) {
                        dirty_maps.push((req.map_id, req.instance_id));
                    }
                }
            }
        }
    }
    if !new_game_event_controls.is_empty()
        && let Some(hook) = catalogs.game_event_control_hook.as_deref()
    {
        for (start, event_id) in new_game_event_controls {
            if hook(start, event_id) {
                summary.state_mutations += 1;
            }
        }
    }
    if deliveries.is_empty() {
        0
    } else {
        crate::deliver_creature_text_packets_like_cpp(&deliveries, registry)
    }
}

#[cfg(test)]
#[path = "../unit_tests/smart_script_summon.rs"]
mod tests;
