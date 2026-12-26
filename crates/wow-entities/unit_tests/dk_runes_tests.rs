// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for canonical WotLK 3.4.3 Death Knight 6-slot typed rune state.

use wow_constants::PowerType;

use crate::{
    MAX_RUNES_LIKE_CPP, Player, PlayerDkRuneStateLikeCpp, RUNE_ALL_READY_MASK_LIKE_CPP,
    RUNE_BASE_COOLDOWN_MS_LIKE_CPP, RUNE_MISS_COOLDOWN_MS_LIKE_CPP, RuneTypeLikeCpp,
};

fn death_knight_player() -> Player {
    let mut player = Player::new(Some(1), false);
    player.unit_mut().set_class(6);
    player.unit_mut().set_power_index(PowerType::Runes, Some(1));
    player.unit_mut().set_max_power(PowerType::Runes, 6);
    assert!(player.init_dk_runes_like_cpp());
    player
}

#[test]
fn init_six_slot_wotlk_layout_and_non_dk_guard() {
    let mut warrior = Player::new(Some(2), false);
    warrior.unit_mut().set_class(1);
    assert!(!warrior.init_dk_runes_like_cpp());
    assert!(warrior.dk_runes().is_none());

    let dk = death_knight_player();
    let runes = dk.dk_runes().expect("DK rune state initialized");
    assert_eq!(runes.available_mask(), RUNE_ALL_READY_MASK_LIKE_CPP);
    assert_eq!(runes.start_mask(), RUNE_ALL_READY_MASK_LIKE_CPP);
    assert_eq!(runes.ready_count(), 6);
    assert_eq!(dk.get_power(PowerType::Runes), 6);
    assert_eq!(
        (0..MAX_RUNES_LIKE_CPP)
            .map(|i| runes.base_rune(i).unwrap())
            .collect::<Vec<_>>(),
        vec![
            RuneTypeLikeCpp::Blood,
            RuneTypeLikeCpp::Blood,
            RuneTypeLikeCpp::Unholy,
            RuneTypeLikeCpp::Unholy,
            RuneTypeLikeCpp::Frost,
            RuneTypeLikeCpp::Frost,
        ]
    );
    let snap = runes.to_rune_data_snapshot();
    assert_eq!(snap.start, 0x3F);
    assert_eq!(snap.count, 0x3F);
    assert_eq!(snap.cooldowns, vec![255; 6]);
}

#[test]
fn typed_blood_frost_unholy_spend_syncs_scalar_power_and_rejects_insufficient() {
    let mut dk = death_knight_player();

    // Spend 1 Blood + 1 Frost + 1 Unholy (slots 0, 2, 4).
    let spend = dk
        .take_dk_rune_power_like_cpp(1, 1, 1, 0)
        .expect("1B/1F/1U spend succeeds");
    assert_eq!(spend.start_mask, 0x3F);
    assert_eq!(spend.spent_slots, vec![0, 2, 4]);
    assert_eq!(spend.available_mask, 0b10_1010);
    assert_eq!(dk.get_power(PowerType::Runes), 3);

    let runes = dk.dk_runes().unwrap();
    assert_eq!(runes.cooldown_ms(0), Some(RUNE_BASE_COOLDOWN_MS_LIKE_CPP));
    assert_eq!(runes.cooldown_wire_byte(0), Some(0));
    assert_eq!(runes.cooldown_wire_byte(1), Some(255));

    // Only 1 Blood remains; requesting 2 Blood must fail atomically with zero mutation.
    assert!(!runes.check_rune_cost(2, 0, 0, true));
    assert!(dk.take_dk_rune_power_like_cpp(2, 0, 0, 0).is_none());
    assert_eq!(dk.get_power(PowerType::Runes), 3);
    assert_eq!(dk.dk_runes().unwrap().available_mask(), 0b10_1010);
}

#[test]
fn death_rune_wildcard_spend_prefers_base_type_and_restores_on_hit() {
    let mut dk = death_knight_player();

    // Convert slot 0 (Blood) and slot 4 (Frost) to Death runes.
    let conv0 = dk
        .convert_dk_rune_like_cpp(0, RuneTypeLikeCpp::Death)
        .expect("convert slot 0");
    assert_eq!(conv0.slot, 0);
    assert_eq!(conv0.old_type, RuneTypeLikeCpp::Blood);
    assert_eq!(conv0.new_type, RuneTypeLikeCpp::Death);

    let conv4 = dk
        .convert_dk_rune_like_cpp(4, RuneTypeLikeCpp::Death)
        .expect("convert slot 4");
    assert_eq!(conv4.new_type, RuneTypeLikeCpp::Death);

    // Spend the single remaining native Blood slot (slot 1), then spend 2 more Blood:
    // Death-disallowed check fails, Death-allowed check succeeds using both Death runes.
    assert!(dk.take_dk_rune_power_like_cpp(1, 0, 0, 0).is_some());
    assert!(!dk.dk_runes().unwrap().check_rune_cost(2, 0, 0, false));
    assert!(dk.dk_runes().unwrap().check_rune_cost(2, 0, 0, true));

    // Spend 1 Blood: must prefer slot 0 (Death rune whose base type is Blood) over slot 4 (base Frost),
    // and restore slot 0 back to Blood on hit.
    let wild = dk
        .take_dk_rune_power_like_cpp(1, 0, 0, 0)
        .expect("Death wildcard spend succeeds");
    assert_eq!(wild.spent_slots, vec![0]);
    assert_eq!(wild.converted_runes.len(), 1);
    assert_eq!(wild.converted_runes[0].slot, 0);
    assert_eq!(wild.converted_runes[0].new_type, RuneTypeLikeCpp::Blood);
    assert_eq!(
        dk.dk_runes().unwrap().current_rune(0),
        Some(RuneTypeLikeCpp::Blood)
    );
    assert_eq!(
        dk.dk_runes().unwrap().current_rune(4),
        Some(RuneTypeLikeCpp::Death)
    );

    // Miss on Death rune spend keeps Death rune type and applies 1.5s miss cooldown.
    let miss = dk
        .take_dk_rune_power_with_options_like_cpp(1, 0, 0, 0, false, 0)
        .expect("Death wildcard miss spend succeeds");
    assert_eq!(miss.spent_slots, vec![4]);
    assert!(miss.converted_runes.is_empty());
    assert_eq!(
        dk.dk_runes().unwrap().current_rune(4),
        Some(RuneTypeLikeCpp::Death)
    );
    assert_eq!(
        dk.dk_runes().unwrap().cooldown_ms(4),
        Some(RUNE_MISS_COOLDOWN_MS_LIKE_CPP)
    );
}

#[test]
fn convert_to_death_mask_and_non_passive_aura_preserve_death_rune() {
    let mut state = PlayerDkRuneStateLikeCpp::init_for_death_knight();

    // Spend 1 Blood with convert_to_death_mask bit 0 set (e.g. Blood Strike + Reaping / Death Runes).
    let spend = state
        .take_rune_power(1, 0, 0, 1 << 0)
        .expect("spend Blood with convert mask");
    assert_eq!(spend.spent_slots, vec![0]);
    assert_eq!(spend.converted_runes.len(), 1);
    assert_eq!(spend.converted_runes[0].slot, 0);
    assert_eq!(spend.converted_runes[0].new_type, RuneTypeLikeCpp::Death);
    assert_eq!(state.current_rune(0), Some(RuneTypeLikeCpp::Death));

    // Attach non-passive Blood Tap aura on slot 0 -> restore_base_rune keeps Death rune.
    assert!(state.set_convert_aura_spell_id(0, Some(45_529)));
    assert!(state.restore_base_rune(0).is_none());
    assert_eq!(state.current_rune(0), Some(RuneTypeLikeCpp::Death));

    // Removing the non-passive aura lets restore_base_rune revert slot 0 back to Blood.
    assert!(state.set_convert_aura_spell_id(0, None));
    let restored = state.restore_base_rune(0).expect("restored to Blood");
    assert_eq!(restored.new_type, RuneTypeLikeCpp::Blood);
    assert_eq!(state.current_rune(0), Some(RuneTypeLikeCpp::Blood));
}

#[test]
fn ten_second_haste_recharge_and_activate_rune() {
    let mut dk = death_knight_player();
    assert!(dk.take_dk_rune_power_like_cpp(1, 1, 0, 0).is_some()); // slots 0 (Blood), 4 (Frost)
    assert_eq!(dk.get_power(PowerType::Runes), 4);

    // 5s at 1.0x haste -> halfway recharged (5000ms remaining, wire byte ~127), not yet ready.
    assert!(!dk.tick_dk_runes_recharge_like_cpp(5_000, 1.0));
    assert_eq!(dk.dk_runes().unwrap().cooldown_ms(0), Some(5_000));
    assert_eq!(dk.dk_runes().unwrap().cooldown_wire_byte(0), Some(127));
    assert_eq!(dk.get_power(PowerType::Runes), 4);

    // Activate 1 Frost rune immediately (slot 4) while Blood (slot 0) stays at 5000ms.
    let activated = dk
        .activate_dk_rune_like_cpp(Some(RuneTypeLikeCpp::Frost), 1)
        .expect("activate frost rune");
    assert_eq!(activated.activated_slots, vec![4]);
    assert_eq!(activated.added_runes_mask, 1_u32 << 4);
    assert_eq!(dk.get_power(PowerType::Runes), 5);

    // Remaining 5000ms on slot 0 finishes in 4000ms at 0.8 haste_mod (+25% haste).
    assert!(dk.tick_dk_runes_recharge_like_cpp(4_000, 0.8));
    assert_eq!(dk.dk_runes().unwrap().cooldown_ms(0), Some(0));
    assert_eq!(dk.dk_runes().unwrap().cooldown_wire_byte(0), Some(255));
    assert_eq!(dk.dk_runes().unwrap().available_mask(), 0x3F);
    assert_eq!(dk.get_power(PowerType::Runes), 6);
}
