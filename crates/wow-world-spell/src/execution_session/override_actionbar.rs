// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `Unit::GetCastSpellInfo` (`Unit.cpp:13517-13546`) and
//! `Player::GetCastSpellInfo` (`Player.cpp:28570-28579`) for action-bar
//! spell override auras (`332`/`333`).

use wow_data::spell::aura_types::{
    SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS as AURA_OVERRIDE,
    SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS_TRIGGERED as AURA_OVERRIDE_TRIG,
};
use wow_data::{DifficultyStore, SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellStore};
use wow_entities::{
    AuraApplicationLikeCpp, Player, TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP as IGNORE_COST,
};

/// C++ `SPELL_ATTR8_IGNORE_SPELLCAST_OVERRIDE_COST` (`SharedDefines.h:745`).
pub const SPELL_ATTR8_IGNORE_SPELLCAST_OVERRIDE_COST_LIKE_CPP: u32 = 0x0004_0000;

fn override_amount(aura: &AuraApplicationLikeCpp, eff: &SpellEffectInfo) -> i32 {
    aura.represented_effect_amounts
        .iter()
        .find(|e| u32::from(e.effect_index) == eff.effect_index)
        .map(|e| e.amount)
        .or_else(|| (aura.represented_amount != 0).then_some(aura.represented_amount))
        .unwrap_or(eff.effect_base_points)
}

fn lookup_spell(
    store: &SpellStore,
    id: i32,
    diff: u8,
    diffs: Option<&DifficultyStore>,
) -> Option<SpellInfo> {
    if id <= 0 {
        return None;
    }
    store
        .spell_info_for_difficulty_like_cpp(id, diff, diffs)
        .ok()
        .flatten()
        .map(|(info, _)| info)
        .or_else(|| store.get(id).cloned())
}

/// C++ `Unit.cpp:13523`: exact `MiscValue` match when non-zero; otherwise
/// `AuraEffect::IsAffectingSpell` via matching non-zero family and class mask.
fn effect_matches_cast_spell_like_cpp(
    aura_id: i32,
    eff: &SpellEffectInfo,
    target: &SpellInfo,
    co: Option<&SpellClassOptionsStore>,
) -> bool {
    if eff.effect_misc_value_1 != 0 {
        return eff.effect_misc_value_1 == target.spell_id;
    }
    let Some(co) = co else { return false };
    let Ok((a_fam, _)) = wow_data::spell::resolve_spell_family(co, aura_id, 0, None) else {
        return false;
    };
    let Ok((t_fam, t_flags)) = wow_data::spell::resolve_spell_family(co, target.spell_id, 0, None)
    else {
        return false;
    };
    a_fam != 0
        && a_fam == t_fam
        && (0..4).any(|w| (eff.effect_spell_class_mask[w] & t_flags[w]) != 0)
}

fn find_override_effect<'a, T>(
    player: &'a Player,
    store: &'a SpellStore,
    diffs: Option<&DifficultyStore>,
    mut f: impl FnMut(&'a AuraApplicationLikeCpp, &'a SpellEffectInfo, i32, bool) -> Option<T>,
) -> Option<T> {
    let apps = player
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp();
    let mut slots: Vec<_> = apps.iter().collect();
    slots.sort_unstable_by_key(|&(&slot, _)| slot);
    for want in [AURA_OVERRIDE, AURA_OVERRIDE_TRIG] {
        for &(_, aura) in &slots {
            let Some(effs) =
                store.effects_for_difficulty_like_cpp(aura.spell_id, aura.difficulty_id, diffs)
            else {
                continue;
            };
            let attr8 = store.has_attribute_for_difficulty_like_cpp(
                aura.spell_id,
                aura.difficulty_id,
                diffs,
                8,
                SPELL_ATTR8_IGNORE_SPELLCAST_OVERRIDE_COST_LIKE_CPP,
            );
            for eff in effs {
                let on = aura.effect_mask == 0
                    || 1u32
                        .checked_shl(eff.effect_index)
                        .is_some_and(|b| aura.effect_mask & b != 0);
                if on && eff.effect_aura == want {
                    let free = want == AURA_OVERRIDE_TRIG || attr8;
                    if let Some(hit) = f(aura, eff, override_amount(aura, eff), free) {
                        return Some(hit);
                    }
                }
            }
        }
    }
    None
}

/// C++ `Unit::GetCastSpellInfo` (`Unit.cpp:13517-13546`): checks `332` before `333`.
pub fn resolve_actionbar_override_from_player_auras_like_cpp(
    player: &Player,
    spell_info: &SpellInfo,
    map_difficulty: u8,
    spell_store: &SpellStore,
    difficulty_store: Option<&DifficultyStore>,
    spell_class_options: Option<&SpellClassOptionsStore>,
) -> Option<(SpellInfo, u32)> {
    find_override_effect(
        player,
        spell_store,
        difficulty_store,
        |aura, eff, amt, free| {
            if !effect_matches_cast_spell_like_cpp(
                aura.spell_id,
                eff,
                spell_info,
                spell_class_options,
            ) {
                return None;
            }
            let info = lookup_spell(spell_store, amt, map_difficulty, difficulty_store)?;
            Some((info, if free { IGNORE_COST } else { 0 }))
        },
    )
}

/// Returns `true` when an active aura overrides into `cast_spell_id` via an
/// enabled `332` (with `SPELL_ATTR8_IGNORE_SPELLCAST_OVERRIDE_COST`) or `333`.
pub fn override_spell_ignores_power_cost_like_cpp(
    player: &Player,
    cast_spell_id: i32,
    _map_difficulty: u8,
    spell_store: Option<&SpellStore>,
    difficulty_store: Option<&DifficultyStore>,
) -> bool {
    let Some(store) = spell_store.filter(|_| cast_spell_id > 0) else {
        return false;
    };
    find_override_effect(player, store, difficulty_store, |_, _, amt, free| {
        (free && amt == cast_spell_id).then_some(())
    })
    .is_some()
}

/// C++ `Player::GetCastSpellInfo` (`Player.cpp:28570-28579`): apply
/// `m_overrideSpells` first, then `Unit::GetCastSpellInfo` override auras.
pub fn represented_cast_spell_info_with_trigger_flags_like_cpp<H: crate::SpellbookHostLikeCpp>(
    host: &H,
    spell_info: &SpellInfo,
) -> (SpellInfo, u32) {
    let hub = host.hub_ref();
    let Some(store) = hub.catalogs.spell_store().map(AsRef::as_ref) else {
        return (spell_info.clone(), 0);
    };
    let diff = hub.core.current_map_difficulty_id_like_cpp();
    let diffs = hub.catalogs.difficulty_store().map(AsRef::as_ref);
    let co = hub.catalogs.spell_class_options_store().map(AsRef::as_ref);

    let cand = crate::represented_override_spells_like_cpp(host)
        .get(&spell_info.spell_id)
        .and_then(|ids| {
            ids.iter()
                .find_map(|&id| lookup_spell(store, id, diff, diffs))
        })
        .unwrap_or_else(|| spell_info.clone());
    if let Some(hit) = host
        .core()
        .with_owned_player_like_cpp(|p| {
            resolve_actionbar_override_from_player_auras_like_cpp(p, &cand, diff, store, diffs, co)
        })
        .flatten()
    {
        return hit;
    }
    (cand, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use wow_core::ObjectGuid;
    use wow_data::SpellClassOptionsEntry;
    use wow_entities::RepresentedAuraEffectAmountLikeCpp;

    fn spell(spell_id: i32) -> SpellInfo {
        SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: 2,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: Vec::new(),
        }
    }

    fn aura_spell(id: i32, aura: i32, misc: i32, pts: i32, mask: u32) -> SpellInfo {
        let mut s = spell(id);
        s.effect_type = 6;
        s.aura_type = Some(aura);
        s.effects = vec![SpellEffectInfo {
            effect_index: 0,
            effect: 6,
            effect_aura: aura,
            effect_base_points: pts,
            effect_misc_value_1: misc,
            effect_spell_class_mask: [mask, 0, 0, 0],
            ..Default::default()
        }];
        s
    }

    fn add_aura(p: &mut Player, slot: u8, spell_id: i32, amt: i32, eff: &[(u8, i32)]) {
        let effs = eff
            .iter()
            .map(
                |&(effect_index, amount)| RepresentedAuraEffectAmountLikeCpp {
                    effect_index,
                    amount,
                },
            )
            .collect();
        p.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                spell_id,
                difficulty_id: 0,
                caster_guid: ObjectGuid::EMPTY,
                slot,
                duration_total: 10_000,
                duration_remaining: 10_000,
                stack_count: 1,
                aura_flags: 0,
                effect_mask: 1,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: amt,
                represented_effect_amounts: effs,
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at: Instant::now(),
            });
    }

    fn resolve(
        p: &Player,
        id: i32,
        s: &SpellStore,
        co: Option<&SpellClassOptionsStore>,
    ) -> Option<(i32, u32)> {
        resolve_actionbar_override_from_player_auras_like_cpp(p, &spell(id), 0, s, None, co)
            .map(|(info, flags)| (info.spell_id, flags))
    }

    fn free_cast(p: &Player, id: i32, s: &SpellStore) -> bool {
        override_spell_ignores_power_cost_like_cpp(p, id, 0, Some(s), None)
    }

    #[test]
    fn override_332_misc_value_and_attr8_sets_ignore_cost_flag() {
        let mut store = SpellStore::new();
        store.insert(200, spell(200));
        store.insert(300, aura_spell(300, AURA_OVERRIDE, 100, 200, 0));
        let mut p = Player::new(Some(1), false);
        add_aura(&mut p, 0, 300, 0, &[]);
        assert_eq!(resolve(&p, 100, &store, None), Some((200, 0)));
        assert_eq!(resolve(&p, 999, &store, None), None);
        assert!(!free_cast(&p, 200, &store));

        let mut attrs = [0u32; 15];
        attrs[8] = SPELL_ATTR8_IGNORE_SPELLCAST_OVERRIDE_COST_LIKE_CPP;
        store.insert_spell_misc_attributes_like_cpp(300, attrs);
        assert_eq!(resolve(&p, 100, &store, None), Some((200, IGNORE_COST)));
        assert!(free_cast(&p, 200, &store));
    }

    #[test]
    fn override_332_family_mask_match_via_spell_class_options() {
        let mut store = SpellStore::new();
        store.insert(201, spell(201));
        store.insert(301, aura_spell(301, AURA_OVERRIDE, 0, 0, 0x04));
        let row = |id, spell_id, mask| SpellClassOptionsEntry {
            id,
            spell_id,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [mask, 0, 0, 0],
        };
        let co = SpellClassOptionsStore::from_entries([
            row(1, 301, 0),
            row(2, 101, 0x04),
            row(3, 102, 0x08),
        ]);
        let mut p = Player::new(Some(1), false);
        add_aura(&mut p, 0, 301, 0, &[(0, 201)]);
        assert_eq!(resolve(&p, 101, &store, Some(&co)), Some((201, 0)));
        assert_eq!(resolve(&p, 102, &store, Some(&co)), None);
        assert_eq!(resolve(&p, 101, &store, None), None);
    }

    #[test]
    fn override_332_takes_precedence_over_333_across_slots() {
        let mut store = SpellStore::new();
        store.insert(205, spell(205));
        store.insert(206, spell(206));
        store.insert(305, aura_spell(305, AURA_OVERRIDE, 105, 205, 0));
        store.insert(306, aura_spell(306, AURA_OVERRIDE_TRIG, 105, 206, 0));
        let mut p = Player::new(Some(1), false);
        add_aura(&mut p, 0, 306, 0, &[]);
        add_aura(&mut p, 1, 305, 0, &[]);
        assert_eq!(resolve(&p, 105, &store, None), Some((205, 0)));
    }

    #[test]
    fn override_333_sets_ignore_cost_and_power_cost_helper() {
        let mut store = SpellStore::new();
        store.insert(207, spell(207));
        store.insert(307, aura_spell(307, AURA_OVERRIDE_TRIG, 107, 0, 0));
        let mut p = Player::new(Some(1), false);
        add_aura(&mut p, 0, 307, 207, &[]);
        assert_eq!(resolve(&p, 107, &store, None), Some((207, IGNORE_COST)));
        assert!(free_cast(&p, 207, &store));
        assert!(!free_cast(&p, 107, &store));
    }
}
