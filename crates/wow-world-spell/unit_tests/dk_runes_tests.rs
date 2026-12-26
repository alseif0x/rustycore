// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Focused unit tests for WotLK 3.4.3 Death Knight `CheckRuneCost`,
//! `TakeRunePower`, `ConvertRune` (`0x2C5D`), `ResyncRunes` (`0x2C5C`),
//! `AddRunePower` (`0x26B8`), `UpdateObject` `HasRuneState` (`0x14070df6f`),
//! and `SpellGo` `RemainingRunes` (`0x140719a37`).

use wow_constants::{PowerType, ServerOpcodes, SpellCastResult};
use wow_core::{ObjectGuid, Position};
use wow_data::SpellPowerCostLikeCpp;
use wow_entities::{Player, RUNE_BASE_COOLDOWN_MS_LIKE_CPP, RuneTypeLikeCpp};
use wow_packet::packets::spell::{
    AddRunePowerPkt, ConvertRunePkt, ResyncRunesPkt, SpellCastData, SpellCastVisual, SpellGoPkt,
    SpellTargetData, read_rune_data_wire_like_cpp,
};
use wow_packet::packets::update::{PlayerCombatStats, UpdateObject};
use wow_packet::{ServerPacket, WorldPacket};

use super::{
    DkRuneSpellCostLikeCpp, add_rune_power_packet_from_mask_like_cpp, check_dk_rune_costs_like_cpp,
    convert_rune_packet_from_result_like_cpp, resync_runes_packet_from_snapshot_like_cpp,
    rune_data_from_snapshot_like_cpp, rune_regen_debug_packet_for_player_like_cpp,
    take_dk_rune_power_like_cpp,
};
use crate::player_cast::player_runes_state_mask_like_cpp;

fn make_initialized_dk() -> Player {
    let mut dk = Player::new(Some(10), false);
    dk.unit_mut().set_class(6);
    dk.unit_mut().set_power_index(PowerType::Runes, Some(1));
    dk.unit_mut().set_max_power(PowerType::Runes, 6);
    assert!(dk.init_dk_runes_like_cpp());
    dk
}

#[test]
fn typed_spell_power_db2_rune_costs_check_spend_and_reject() {
    let mut dk = make_initialized_dk();

    // Obliterate-like cost: 1 Frost + 1 Unholy from `SpellPower.db2`.
    let obliterate_costs = vec![
        SpellPowerCostLikeCpp {
            power_type: PowerType::RuneFrost as i8,
            amount: 1,
        },
        SpellPowerCostLikeCpp {
            power_type: PowerType::RuneUnholy as i8,
            amount: 1,
        },
    ];
    let parsed = DkRuneSpellCostLikeCpp::from_power_costs(&obliterate_costs);
    assert_eq!(parsed.frost, 1);
    assert_eq!(parsed.unholy, 1);
    assert_eq!(parsed.blood, 0);
    assert_eq!(parsed.generic, 0);

    assert_eq!(check_dk_rune_costs_like_cpp(&dk, &obliterate_costs), Ok(()));
    let spend1 = take_dk_rune_power_like_cpp(&mut dk, &obliterate_costs, true, 0)
        .expect("first obliterate succeeds")
        .expect("spend result present");
    assert_eq!(spend1.start_mask, 0x3F);
    assert_eq!(spend1.spent_slots, vec![2, 4]);
    assert_eq!(spend1.available_mask, 0b10_1011);
    assert_eq!(player_runes_state_mask_like_cpp(&dk), 0b10_1011);
    assert_eq!(dk.get_power(PowerType::Runes), 4);

    // Second Obliterate spends slots 3 and 5.
    let spend2 = take_dk_rune_power_like_cpp(&mut dk, &obliterate_costs, true, 0)
        .expect("second obliterate succeeds")
        .expect("spend result present");
    assert_eq!(spend2.spent_slots, vec![3, 5]);
    assert_eq!(spend2.available_mask, 0b00_0011);
    assert_eq!(dk.get_power(PowerType::Runes), 2);

    // Third Obliterate fails with NoPower even though 2 Blood runes are still ready.
    assert_eq!(
        check_dk_rune_costs_like_cpp(&dk, &obliterate_costs),
        Err(SpellCastResult::NoPower)
    );
    assert_eq!(
        take_dk_rune_power_like_cpp(&mut dk, &obliterate_costs, true, 0),
        Err(SpellCastResult::NoPower)
    );
    assert_eq!(dk.get_power(PowerType::Runes), 2);
}

#[test]
fn death_rune_wildcard_spend_emits_convert_rune_0x2c5d_wire_packet() {
    let mut dk = make_initialized_dk();
    let frost_cost = vec![SpellPowerCostLikeCpp {
        power_type: PowerType::RuneFrost as i8,
        amount: 1,
    }];

    // Drain both Frost runes (slots 4 and 5).
    assert!(
        take_dk_rune_power_like_cpp(&mut dk, &frost_cost, true, 0)
            .unwrap()
            .is_some()
    );
    assert!(
        take_dk_rune_power_like_cpp(&mut dk, &frost_cost, true, 0)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        check_dk_rune_costs_like_cpp(&dk, &frost_cost),
        Err(SpellCastResult::NoPower)
    );

    // Convert Blood slot 0 into a Death rune (e.g. Blood of the North / Reaping).
    let conv_to_death = dk
        .convert_dk_rune_like_cpp(0, RuneTypeLikeCpp::Death)
        .expect("slot 0 converted to Death");
    let snap_death = dk.dk_runes_data_snapshot_like_cpp().unwrap();
    let convert_pkt_death = convert_rune_packet_from_result_like_cpp(snap_death, conv_to_death);
    let raw_death = convert_pkt_death.to_bytes();
    assert_eq!(
        &raw_death[..2],
        &(ServerOpcodes::ConvertRune as u16).to_le_bytes()
    );
    let mut reader = WorldPacket::from_bytes(&raw_death[2..]);
    let decoded = ConvertRunePkt::read_body(&mut reader).unwrap();
    assert_eq!(decoded.index, 0);
    assert_eq!(decoded.rune_type, 3); // Death

    // Now the Frost spell is affordable via Death rune wildcard and restores slot 0 back to Blood on hit.
    assert_eq!(check_dk_rune_costs_like_cpp(&dk, &frost_cost), Ok(()));
    let spend = take_dk_rune_power_like_cpp(&mut dk, &frost_cost, true, 0)
        .expect("wildcard Frost spend succeeds")
        .expect("spend result");
    assert_eq!(spend.spent_slots, vec![0]);
    assert_eq!(spend.converted_runes.len(), 1);
    let restored = spend.converted_runes[0];
    assert_eq!(restored.slot, 0);
    assert_eq!(restored.new_type, RuneTypeLikeCpp::Blood);

    let snap_after = dk.dk_runes_data_snapshot_like_cpp().unwrap();
    let restore_pkt = convert_rune_packet_from_result_like_cpp(snap_after, restored);
    let raw_restore = restore_pkt.to_bytes();
    let mut restore_reader = WorldPacket::from_bytes(&raw_restore[2..]);
    let decoded_restore = ConvertRunePkt::read_body(&mut restore_reader).unwrap();
    assert_eq!(decoded_restore.index, 0);
    assert_eq!(decoded_restore.rune_type, 0); // Restored to Blood
    assert_eq!(decoded_restore.runes.cooldowns.len(), 6);
}

#[test]
fn spell_go_remaining_runes_and_update_object_has_rune_state_match_54261() {
    let mut dk = make_initialized_dk();
    let blood_cost = vec![SpellPowerCostLikeCpp {
        power_type: PowerType::RuneBlood as i8,
        amount: 1,
    }];

    // Spend 1 Blood rune (slot 0), then recharge halfway (5s at 1.0x haste).
    let _ = take_dk_rune_power_like_cpp(&mut dk, &blood_cost, true, 0).unwrap();
    assert!(!dk.tick_dk_runes_recharge_like_cpp(5_000, 1.0));

    let snapshot = dk.dk_runes_data_snapshot_like_cpp().unwrap();
    assert_eq!(snapshot.start, 0x3F);
    assert_eq!(snapshot.count, 0x3E);
    assert_eq!(snapshot.cooldowns, vec![127, 255, 255, 255, 255, 255]);

    // 1. Verify `SpellGoPkt` carries real `RemainingRunes` matching `0x140719a37`.
    let caster = ObjectGuid::create_player(1, 9001);
    let cast_id = ObjectGuid::create_player(1, 9002);
    let go = SpellGoPkt {
        caster,
        cast_id,
        original_cast_id: cast_id,
        spell_id: 45_902,
        visual: SpellCastVisual::default(),
        cast_flags: 0x0024_0100,
        cast_flags_ex: 0,
        cast_time_ms: 1234,
        target: SpellTargetData::default(),
        cast_data: SpellCastData {
            remaining_runes: Some(rune_data_from_snapshot_like_cpp(snapshot.clone())),
            ..SpellCastData::default()
        },
        hit_targets: Vec::new(),
        miss_targets: Vec::new(),
    };
    let raw_go = go.to_bytes();
    assert_eq!(&raw_go[..2], &(ServerOpcodes::SpellGo as u16).to_le_bytes());

    let mut pkt = WorldPacket::from_bytes(&raw_go[2..]);
    let _ = pkt.read_packed_guid().unwrap();
    let _ = pkt.read_packed_guid().unwrap();
    let _ = pkt.read_packed_guid().unwrap();
    let _ = pkt.read_packed_guid().unwrap();
    let _ = pkt.read_int32().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_float().unwrap();
    let _ = pkt.read_uint8().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_uint8().unwrap();
    let _ = pkt.read_packed_guid().unwrap();
    assert_eq!(pkt.read_bits(16).unwrap(), 0);
    assert_eq!(pkt.read_bits(16).unwrap(), 0);
    assert_eq!(pkt.read_bits(16).unwrap(), 0);
    assert_eq!(pkt.read_bits(9).unwrap(), 0);
    assert!(pkt.read_bit().unwrap()); // HasRemainingRunes
    assert_eq!(pkt.read_bits(16).unwrap(), 0);
    assert!(!pkt.read_bit().unwrap());
    assert!(!pkt.read_bit().unwrap());
    let _ = SpellTargetData::read(&mut pkt).unwrap();
    let decoded_runes = read_rune_data_wire_like_cpp(&mut pkt).unwrap();
    assert_eq!(decoded_runes.start, 0x3F);
    assert_eq!(decoded_runes.count, 0x3E);
    assert_eq!(decoded_runes.cooldowns, vec![127, 255, 255, 255, 255, 255]);

    // 2. Verify `ResyncRunesPkt` (`0x2C5C`), `AddRunePowerPkt` (`0x26B8`), `RuneRegenDebugPkt` (`0x25B6`),
    //    and `UpdateObject` `HasRuneState` (`0x14070df6f`).
    let dbg = rune_regen_debug_packet_for_player_like_cpp(&dk).unwrap();
    assert_eq!(dbg.rune_regen, vec![5_000, 0, 0, 0, 0, 0]);

    let activated = dk
        .activate_dk_rune_like_cpp(Some(RuneTypeLikeCpp::Blood), 1)
        .unwrap();
    assert_eq!(activated.added_runes_mask, 1);
    let add_pkt = add_rune_power_packet_from_mask_like_cpp(activated.added_runes_mask);
    let mut add_reader = WorldPacket::from_bytes(&add_pkt.to_bytes()[2..]);
    assert_eq!(
        AddRunePowerPkt::read_body(&mut add_reader)
            .unwrap()
            .added_runes_mask,
        1
    );

    let resync_snap = dk.dk_runes_resync_snapshot_like_cpp().unwrap();
    let resync_pkt = resync_runes_packet_from_snapshot_like_cpp(resync_snap.clone());
    let mut resync_reader = WorldPacket::from_bytes(&resync_pkt.to_bytes()[2..]);
    let decoded_resync = ResyncRunesPkt::read_body(&mut resync_reader).unwrap();
    assert_eq!(decoded_resync.runes.start, 0x3F);
    assert_eq!(decoded_resync.runes.count, 0x3F);
    assert_eq!(decoded_resync.runes.cooldowns, vec![255; 6]);

    // Verify `UpdateObject` CREATE block includes `HasRuneState` cleanly when set.
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let make_create = || {
        UpdateObject::create_player(
            caster,
            1,
            6,
            0,
            80,
            49,
            &pos,
            0,
            12,
            true,
            [(0, 0, 0); 19],
            [ObjectGuid::EMPTY; 141],
            PlayerCombatStats::default(),
            Vec::new(),
            0,
            Vec::new(),
        )
    };
    let without = make_create().to_bytes();
    let mut with_obj = make_create();
    with_obj.set_player_rune_state_like_cpp(Some(rune_data_from_snapshot_like_cpp(resync_snap)));
    let with_bytes = with_obj.to_bytes();
    assert_eq!(with_bytes.len(), without.len() + 12);
    assert_eq!(RUNE_BASE_COOLDOWN_MS_LIKE_CPP, 10_000);
}
