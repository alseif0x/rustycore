// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! General active-aura capture for C++ `Player::_SaveAuras` (`Player.cpp:19811-19866`)
//! and `Aura::CanBeSaved` (`SpellAuras.cpp:1134-1171`).

use std::collections::{BTreeMap, HashSet};

use wow_core::ObjectGuid;
use wow_data::spell::spell_effect_types;
use wow_entities::Player;
use wow_persistence::{
    PlayerLifecycleAuraEffectSave, PlayerLifecycleAuraFamilySave, PlayerLifecycleAuraSave,
    PlayerLifecycleAuraSpellSave,
};

const GHOST_SPELL_ID: i32 = 8326;
const WISP_SPELL_ID: i32 = 20584;
/// C++ `SPELL_ATTR5_LIMIT_N` (`SpellInfo::IsSingleTarget`, `SpellInfo.cpp:1864`).
const SPELL_ATTR5_LIMIT_N: u32 = 0x0000_0020;

/// C++ `SpellEffectInfo::IsAreaAuraEffect` (`SpellInfo.cpp:476-488`).
const fn is_area_aura_effect_like_cpp(effect: u32) -> bool {
    matches!(
        effect,
        spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY
            | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_RAID
            | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_FRIEND
            | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_ENEMY
            | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PET
            | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_OWNER
            | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_SUMMONS
            | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY_NONRANDOM
    )
}

/// C++ `SpellImplicitTargetInfo::IsArea` (`SpellInfo.cpp:75-78, 250-394`):
/// `TARGET_SELECT_CATEGORY_AREA || TARGET_SELECT_CATEGORY_CONE`.
const fn is_area_implicit_target_like_cpp(target: u32) -> bool {
    matches!(
        target,
        7 | 8
            | 15
            | 16
            | 20
            | 24
            | 30
            | 31
            | 33
            | 34
            | 37
            | 51
            | 52
            | 54
            | 56
            | 59
            | 60
            | 61
            | 93
            | 104
            | 105
            | 108
            | 109
            | 110
            | 115
            | 116
            | 118
            | 119
            | 120
            | 122
            | 123
            | 128
            | 129
            | 130
            | 136
            | 151
    )
}

const fn effect_is_foreign_area_or_area_aura_like_cpp(effect: &wow_data::SpellEffectInfo) -> bool {
    is_area_aura_effect_like_cpp(effect.effect)
        || is_area_implicit_target_like_cpp(effect.implicit_target_1)
        || is_area_implicit_target_like_cpp(effect.implicit_target_2)
}

enum CapturedGeneralAura {
    Skipped,
    Save(PlayerLifecycleAuraSave),
}

fn capture_aura(
    player: &Player,
    slot: u8,
    application: &wow_entities::AuraApplicationLikeCpp,
    spell_effects: &BTreeMap<u8, &wow_data::SpellEffectInfo>,
    attributes: [u32; 15],
) -> Option<CapturedGeneralAura> {
    if application.stack_count == 0 || application.effect_mask == 0 {
        return Some(CapturedGeneralAura::Skipped);
    }
    // Skip already-expired finite auras.
    if application.duration_total > 0 && application.duration_remaining <= 0 {
        return Some(CapturedGeneralAura::Skipped);
    }

    // C++ `Aura::CanBeSaved` (`SpellAuras.cpp:1136-1140`): passive & channeled.
    if attributes[0] & wow_data::spell::attributes::SPELL_ATTR0_PASSIVE != 0
        || attributes[1]
            & (wow_data::spell::attributes::SPELL_ATTR1_IS_CHANNELLED
                | wow_data::spell::attributes::SPELL_ATTR1_IS_SELF_CHANNELLED)
            != 0
    {
        return Some(CapturedGeneralAura::Skipped);
    }

    // C++ `Aura::CanBeSaved` (`SpellAuras.cpp:1143-1157`): foreign-caster area
    // / area-aura and single-target checks.
    if application.caster_guid != player.guid() {
        if spell_effects.values().any(|effect| {
            effect.effect != 0 && effect_is_foreign_area_or_area_aura_like_cpp(effect)
        }) {
            return Some(CapturedGeneralAura::Skipped);
        }
        if attributes[5] & SPELL_ATTR5_LIMIT_N != 0 {
            return Some(CapturedGeneralAura::Skipped);
        }
    }

    let auras = &player.unit().subsystems().auras;
    let metadata = auras.aura_persistence_metadata(slot);
    let proc_state = auras.aura_proc_state_like_cpp(slot);

    // C++ `Aura::CanBeSaved` (`SpellAuras.cpp:1163-1164`): exhausted proc charges.
    if proc_state.is_some_and(|state| state.using_charges && state.remain_charges == 0) {
        return Some(CapturedGeneralAura::Skipped);
    }

    // C++ `Aura::CanBeSaved` (`SpellAuras.cpp:1167-1168`): permanent item-triggered auras.
    if application.duration_total == -1
        && metadata.is_some_and(|meta| meta.item_guid != ObjectGuid::EMPTY)
    {
        return Some(CapturedGeneralAura::Skipped);
    }

    let mut stored_base_amounts = BTreeMap::new();
    if let Some(meta) = metadata {
        if meta.recalculate_mask & !application.effect_mask != 0 {
            return None;
        }
        for &(index, amount) in &meta.base_amounts {
            let bit = 1_u32.checked_shl(u32::from(index))?;
            if application.effect_mask & bit != 0 {
                stored_base_amounts.insert(index, amount);
            }
        }
    }

    let mut snapshot_amounts = BTreeMap::new();
    if let Some(snapshot) = auras.threat_snapshot_like_cpp(slot) {
        for &(bit, _, amount, _) in snapshot.effects() {
            if bit.count_ones() == 1
                && let Ok(index) = u8::try_from(bit.trailing_zeros())
            {
                snapshot_amounts.insert(index, amount);
            }
        }
    }

    let mut represented_amounts = BTreeMap::new();
    for entry in &application.represented_effect_amounts {
        represented_amounts.insert(entry.effect_index, entry.amount);
    }

    let mut recalculate_mask = metadata.map_or(0, |meta| meta.recalculate_mask);
    let mut effects = Vec::new();
    let mut covered_mask = 0_u32;
    let single_effect_mask = application.effect_mask.count_ones() == 1;

    for index in 0_u8..32 {
        let bit = 1_u32 << index;
        if application.effect_mask & bit == 0 {
            continue;
        }
        let effect_info = spell_effects.get(&index)?;
        let amount = snapshot_amounts
            .get(&index)
            .copied()
            .or_else(|| represented_amounts.get(&index).copied())
            .unwrap_or_else(|| {
                if single_effect_mask {
                    application.represented_amount
                } else {
                    effect_info.effect_base_points
                }
            });
        let base_amount = match stored_base_amounts.get(&index).copied() {
            Some(base) => base,
            None => {
                recalculate_mask |= bit;
                effect_info.effect_base_points
            }
        };
        effects.push(PlayerLifecycleAuraEffectSave {
            index,
            amount,
            base_amount,
        });
        covered_mask |= bit;
    }
    if covered_mask != application.effect_mask {
        return None;
    }

    let charges = proc_state
        .map(|state| state.remain_charges)
        .or_else(|| metadata.map(|meta| meta.charges))
        .unwrap_or(0);

    Some(CapturedGeneralAura::Save(PlayerLifecycleAuraSave {
        difficulty: application.difficulty_id,
        stack_count: application.stack_count,
        max_duration: application.duration_total,
        remaining_duration: application.duration_remaining,
        charges,
        recalculate_mask,
        cast_item_id: metadata.map_or(0, |meta| meta.cast_item_id),
        cast_item_level: metadata.map_or(-1, |meta| meta.cast_item_level),
        effects,
    }))
}

/// Capture all saveable non-selected active player auras for C++
/// `Player::_SaveAuras` (`Player.cpp:19811-19866`).
///
/// Fails closed (`None`) whenever aura load authority is incomplete, required
/// spell/difficulty catalogs are missing, dedicated `resurrection_sickness` or
/// `ghost_wisp` capture failed closed, or any active non-selected aura cannot
/// be resolved against `SpellStore`.
pub(super) fn capture(
    player: &Player,
    chr_races_store: Option<&wow_data::character_progression::ChrRacesStore>,
    spell_store: Option<&wow_data::SpellStore>,
    difficulty_store: Option<&wow_data::DifficultyStore>,
    resurrection_sickness: Option<&PlayerLifecycleAuraSpellSave>,
    ghost_wisp: Option<&Vec<PlayerLifecycleAuraFamilySave>>,
) -> Option<Vec<PlayerLifecycleAuraFamilySave>> {
    let spell_store = spell_store?;
    let difficulty_store = difficulty_store?;
    let auras = &player.unit().subsystems().auras;
    if !auras.persisted_player_aura_authority_complete_like_cpp() {
        return None;
    }
    // Never authorize full-table DEL_CHAR_AURA if dedicated lifecycle aura
    // captures failed closed on malformed metadata.
    ghost_wisp?;
    let sickness_spell_id = chr_races_store
        .and_then(|store| store.get(u32::from(player.race_like_cpp())))
        .and_then(|race| i32::try_from(race.res_sickness_spell_id).ok())
        .filter(|id| *id > 0);
    if let Some(id) = sickness_spell_id
        && spell_store.contains_spell_info_any_difficulty_like_cpp(id as u32)
    {
        resurrection_sickness?;
    }

    let mut families =
        BTreeMap::<(u32, [u8; 16], [u8; 16]), (Vec<PlayerLifecycleAuraSave>, HashSet<u32>)>::new();

    for (&slot, application) in auras.runtime_applications_like_cpp() {
        if application.spell_id <= 0
            || application.spell_id == GHOST_SPELL_ID
            || application.spell_id == WISP_SPELL_ID
            || Some(application.spell_id) == sickness_spell_id
        {
            continue;
        }
        let spell_id_u32 = u32::try_from(application.spell_id).ok()?;
        let spell_id = application.spell_id;
        let difficulty_opt = (application.difficulty_id != 0).then_some(difficulty_store);
        if application.difficulty_id != 0
            && !difficulty_store.contains(u32::from(application.difficulty_id))
        {
            return None;
        }
        let raw_effects = match wow_data::spell::resolve_spell_effect_rows(
            spell_store,
            spell_id,
            application.difficulty_id,
            Some(difficulty_store),
        ) {
            Ok(rows) if !rows.is_empty() => rows,
            _ => {
                let fallback = spell_store.effects_for_difficulty_like_cpp(
                    spell_id,
                    application.difficulty_id,
                    difficulty_opt,
                )?;
                fallback.iter().collect::<Vec<_>>()
            }
        };
        let mut spell_effects = BTreeMap::new();
        for effect in raw_effects {
            let index = u8::try_from(effect.effect_index).ok()?;
            spell_effects.insert(index, effect);
        }
        let attributes = match wow_data::spell::resolve_spell_attributes(
            spell_store,
            spell_id,
            application.difficulty_id,
            Some(difficulty_store),
        ) {
            Ok(Some(attrs)) => attrs,
            Ok(None) => {
                // Allow spells loaded in minimal stores without indexed SpellMisc rows
                // only when the base SpellInfo entry exists.
                spell_store.get(spell_id)?;
                [0_u32; 15]
            }
            Err(_) => return None,
        };

        let saved = match capture_aura(player, slot, application, &spell_effects, attributes)? {
            CapturedGeneralAura::Skipped => continue,
            CapturedGeneralAura::Save(aura) => aura,
        };

        let metadata = auras.aura_persistence_metadata(slot);
        let caster = application.caster_guid.to_raw_bytes();
        let item = metadata.map_or(ObjectGuid::EMPTY.to_raw_bytes(), |meta| {
            meta.item_guid.to_raw_bytes()
        });
        let (saved_auras, effect_masks) = families.entry((spell_id_u32, caster, item)).or_default();
        if !effect_masks.insert(application.effect_mask) {
            return None;
        }
        saved_auras.push(saved);
    }

    let families = families
        .into_iter()
        .map(
            |((spell_id, caster_guid_binary, item_guid_binary), (mut auras, _))| {
                auras.sort_by_key(|aura| {
                    let effect_mask = aura
                        .effects
                        .iter()
                        .fold(0_u32, |mask, effect| mask | (1_u32 << effect.index));
                    (aura.difficulty, effect_mask)
                });
                PlayerLifecycleAuraFamilySave {
                    spell_id,
                    caster_guid_binary,
                    item_guid_binary,
                    auras,
                }
            },
        )
        .collect();
    Some(families)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use wow_data::spell::{attributes as spell_attr, spell_effect_types};
    use wow_data::{DifficultyStore, SpellEffectInfo, SpellInfo, SpellStore};
    use wow_entities::{
        AuraApplicationLikeCpp, AuraPersistenceMetadata, AuraThreatSnapshotLikeCpp,
    };

    fn test_player(guid: ObjectGuid) -> Player {
        let mut player = Player::new(Some(guid.counter() as u64), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.set_player_aura_authority_complete_like_cpp(true);
        player
    }

    fn test_difficulties() -> DifficultyStore {
        DifficultyStore::from_ids([0])
    }

    fn make_spell_info(
        spell_id: i32,
        effect: u32,
        aura_type: i32,
        base_points: i32,
        target_1: u32,
    ) -> SpellInfo {
        SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: effect,
            effect_base_points: base_points,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(aura_type),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect,
                effect_aura: aura_type,
                effect_base_points: base_points,
                implicit_target_1: target_1,
                ..SpellEffectInfo::default()
            }],
        }
    }

    fn insert_runtime_aura(
        player: &mut Player,
        slot: u8,
        spell_id: i32,
        caster_guid: ObjectGuid,
        duration_total: i32,
        duration_remaining: i32,
        amount: i32,
    ) {
        let app = AuraApplicationLikeCpp {
            spell_id,
            difficulty_id: 0,
            caster_guid,
            slot,
            duration_total,
            duration_remaining,
            stack_count: 1,
            aura_flags: 0,
            effect_mask: 0x1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: amount,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        };
        let auras = &mut player.unit_mut().subsystems_mut().auras;
        auras.insert_runtime_application_like_cpp(app);
        auras.insert_threat_snapshot_like_cpp(
            slot,
            AuraThreatSnapshotLikeCpp::new([0, 0], vec![(0x1, 29, amount, 0)]),
        );
    }

    #[test]
    fn captures_saveable_buffs_with_charges_and_skips_cpp_non_saveable_auras() {
        let player_guid = ObjectGuid::create_player(0, 42);
        let foreign_guid = ObjectGuid::create_player(0, 99);
        let mut player = test_player(player_guid);
        let difficulties = test_difficulties();
        let mut store = SpellStore::default();

        // 1. Saveable buff: Power Word: Fortitude (spell 21562)
        store.insert(
            21562,
            make_spell_info(
                21562,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                29,
                165,
                1,
            ),
        );
        store.insert_spell_misc_attributes_like_cpp(21562, [0; 15]);

        // 2. Passive aura (must skip)
        store.insert(
            10001,
            make_spell_info(
                10001,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                29,
                10,
                1,
            ),
        );
        let mut passive_attrs = [0; 15];
        passive_attrs[0] = spell_attr::SPELL_ATTR0_PASSIVE;
        store.insert_spell_misc_attributes_like_cpp(10001, passive_attrs);

        // 3. Channeled aura (must skip)
        store.insert(
            10002,
            make_spell_info(
                10002,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                29,
                10,
                1,
            ),
        );
        let mut channel_attrs = [0; 15];
        channel_attrs[1] = spell_attr::SPELL_ATTR1_IS_CHANNELLED;
        store.insert_spell_misc_attributes_like_cpp(10002, channel_attrs);

        // 4. Foreign area-aura (must skip)
        store.insert(
            10003,
            make_spell_info(
                10003,
                spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY,
                29,
                10,
                1,
            ),
        );
        store.insert_spell_misc_attributes_like_cpp(10003, [0; 15]);

        // 5. Foreign single-target aura (must skip)
        store.insert(
            10004,
            make_spell_info(
                10004,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                29,
                10,
                1,
            ),
        );
        let mut single_target_attrs = [0; 15];
        single_target_attrs[5] = SPELL_ATTR5_LIMIT_N;
        store.insert_spell_misc_attributes_like_cpp(10004, single_target_attrs);

        // 6. Exhausted proc charges aura (must skip)
        store.insert(
            10005,
            make_spell_info(
                10005,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                29,
                10,
                1,
            ),
        );
        store.insert_spell_misc_attributes_like_cpp(10005, [0; 15]);

        // 7. Permanent item-triggered aura (must skip)
        store.insert(
            10006,
            make_spell_info(
                10006,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                29,
                10,
                1,
            ),
        );
        store.insert_spell_misc_attributes_like_cpp(10006, [0; 15]);

        // 8. Expired finite aura (must skip)
        store.insert(
            10007,
            make_spell_info(
                10007,
                spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                29,
                10,
                1,
            ),
        );
        store.insert_spell_misc_attributes_like_cpp(10007, [0; 15]);

        insert_runtime_aura(
            &mut player,
            0,
            21562,
            foreign_guid,
            1_800_000,
            1_200_000,
            165,
        );
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .init_aura_proc_state_like_cpp(0, 3, Instant::now());
        insert_runtime_aura(&mut player, 1, 10001, player_guid, -1, -1, 10);
        insert_runtime_aura(&mut player, 2, 10002, player_guid, 5_000, 2_500, 10);
        insert_runtime_aura(&mut player, 3, 10003, foreign_guid, -1, -1, 10);
        insert_runtime_aura(&mut player, 4, 10004, foreign_guid, 60_000, 30_000, 10);
        insert_runtime_aura(&mut player, 5, 10005, player_guid, 60_000, 30_000, 10);
        {
            let proc_state = player
                .unit_mut()
                .subsystems_mut()
                .auras
                .aura_proc_state_mut_or_init_like_cpp(5, 2, Instant::now());
            proc_state.remain_charges = 0;
        }
        insert_runtime_aura(&mut player, 6, 10006, player_guid, -1, -1, 10);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .set_aura_persistence_metadata(
                6,
                AuraPersistenceMetadata {
                    item_guid: ObjectGuid::create_item(0, 777),
                    cast_item_id: 9000,
                    cast_item_level: 200,
                    recalculate_mask: 0,
                    charges: 0,
                    base_amounts: vec![(0, 10)],
                },
            );
        insert_runtime_aura(&mut player, 7, 10007, player_guid, 30_000, 0, 10);

        let empty_ghost = Vec::new();
        let captured = capture(
            &player,
            None,
            Some(&store),
            Some(&difficulties),
            None,
            Some(&empty_ghost),
        )
        .expect("complete aura authority must capture saveable general auras");

        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].spell_id, 21562);
        assert_eq!(captured[0].caster_guid_binary, foreign_guid.to_raw_bytes());
        assert_eq!(captured[0].auras.len(), 1);
        let saved = &captured[0].auras[0];
        assert_eq!(saved.max_duration, 1_800_000);
        assert_eq!(saved.remaining_duration, 1_200_000);
        assert_eq!(saved.charges, 3);
        assert_eq!(saved.recalculate_mask, 0x1);
        assert_eq!(
            saved.effects,
            vec![PlayerLifecycleAuraEffectSave {
                index: 0,
                amount: 165,
                base_amount: 165,
            }]
        );
    }

    #[test]
    fn returns_none_when_aura_authority_is_incomplete_and_empty_when_no_auras_remain() {
        let player_guid = ObjectGuid::create_player(0, 42);
        let mut player = test_player(player_guid);
        let difficulties = test_difficulties();
        let store = SpellStore::default();
        let empty_ghost = Vec::new();

        // Empty active aura list with complete authority emits Some([]) so stale rows are deleted.
        let empty = capture(
            &player,
            None,
            Some(&store),
            Some(&difficulties),
            None,
            Some(&empty_ghost),
        );
        assert_eq!(empty, Some(Vec::new()));

        // Incomplete authority fails closed (None) to avoid wiping persisted rows.
        player.set_player_aura_authority_complete_like_cpp(false);
        assert!(
            capture(
                &player,
                None,
                Some(&store),
                Some(&difficulties),
                None,
                Some(&empty_ghost),
            )
            .is_none()
        );
    }
}
