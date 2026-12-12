//! Trade-window proposed spell/enchantment validation and post-commit execution
//! on `TRADE_SLOT_NONTRADED` (`TradeHandler.cpp:358-427, 514-518`, `#1481`).

use std::sync::Arc;

use super::commit::{accept_as_coordinator, install_port};
use super::contents::{drain, insert_trade_item, open_pair, status, trade};
use super::*;
use crate::handlers::test_support::session_helpers::set_known_spells;
use crate::session::WorldSession;
use wow_constants::{EnchantmentSlot, SpellCastResult, UnitFlags};
use wow_data::spell::spell_effect_types;
use wow_data::{SpellEffectInfo, SpellStore};
use wow_packet::packets::misc::{TRADE_STATUS_CANCELLED_LIKE_CPP, TRADE_STATUS_COMPLETE_LIKE_CPP};
use wow_persistence::PlayerTradeItemPersistenceLikeCpp;

const SPELL_GO: u16 = ServerOpcodes::SpellGo as u16;
const ENCHANTMENT_LOG: u16 = ServerOpcodes::EnchantmentLog as u16;
const CAST_FAILED: u16 = ServerOpcodes::CastFailed as u16;
const TRADE_STATUS: u16 = ServerOpcodes::TradeStatus as u16;
const UPDATE_OBJECT: u16 = ServerOpcodes::UpdateObject as u16;

fn opcode(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn install_enchant_spell(
    session: &mut WorldSession,
    spell_id: i32,
    effect: u32,
    enchant_id: i32,
    duration_secs: i32,
) {
    let mut store = SpellStore::new();
    let mut info = trade_test_spell_info(spell_id);
    info.effects.push(SpellEffectInfo {
        effect_index: 0,
        effect,
        effect_base_points: duration_secs,
        effect_misc_value_1: enchant_id,
        ..SpellEffectInfo::default()
    });
    store.insert(spell_id, info);
    session.set_spell_store(Arc::new(store));
    set_known_spells(session, vec![spell_id]);
}

fn item_enchantment(session: &WorldSession, guid: ObjectGuid, slot: EnchantmentSlot) -> (i32, u32) {
    session
        .core
        .with_owned_player_like_cpp(|player| {
            let item = player
                .inventory_runtime_like_cpp()
                .item_objects()
                .get(&guid)
                .expect("target item exists");
            let ench = item.data().enchantments[slot as usize];
            (ench.id, ench.duration)
        })
        .unwrap()
}

fn item_count(session: &WorldSession, guid: ObjectGuid) -> Option<u32> {
    session
        .core
        .with_owned_player_like_cpp(|player| {
            player
                .inventory_runtime_like_cpp()
                .item_objects()
                .get(&guid)
                .map(|item| item.count())
        })
        .flatten()
}

#[tokio::test]
async fn trade_accept_executes_permanent_enchant_and_decrements_cast_item_like_cpp() {
    let mut pair = open_pair().await;
    let port = install_port(&mut pair, false);
    install_enchant_spell(
        &mut pair.source,
        7418,
        spell_effect_types::SPELL_EFFECT_ENCHANT_ITEM,
        3789,
        0,
    );
    let cast_item = ObjectGuid::create_item(1, 2001);
    let target_item = ObjectGuid::create_item(1, 2002);
    insert_trade_item(&mut pair.source, pair.source_guid, 35, cast_item, 700);
    pair.source
        .core
        .with_owned_player_mut_like_cpp(|player| {
            assert!(player.trade_set_stack_count_like_cpp(cast_item, 2));
        })
        .unwrap();
    insert_trade_item(&mut pair.partner, pair.partner_guid, 35, target_item, 701);
    pair.partner
        .core
        .with_owned_player_mut_like_cpp(|player| {
            let item = player
                .inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .get_mut(&target_item)
                .unwrap();
            item.set_soulbound_tradeable([pair.partner_guid]);
            assert!(item.is_bop_tradeable());
        })
        .unwrap();

    // Partner puts target item in TRADE_SLOT_NONTRADED (slot 6); source proposes enchant with cast item.
    pair.partner
        .handle_set_trade_item(set_trade_item_packet(6, 255, 35))
        .await;
    pair.source
        .handle_set_trade_spell(set_trade_spell_packet(7418, 255, 35))
        .await;
    let _ = drain(&mut pair).await;

    // Partner accepts first, then source accepts as coordinator.
    let partner_idx = trade(&pair.source).server_state_index;
    pair.partner
        .handle_accept_trade(accept_trade_packet(partner_idx))
        .await;
    let _ = drain(&mut pair).await;

    accept_as_coordinator(&mut pair).await;
    let (source_pkts, partner_pkts) = drain(&mut pair).await;

    // Enchantment applied to partner's non-traded item and soulbound-tradeable cleared.
    assert_eq!(
        item_enchantment(
            &pair.partner,
            target_item,
            EnchantmentSlot::EnhancementPermanent
        ),
        (3789, 0)
    );
    let still_tradeable = pair
        .partner
        .core
        .with_owned_player_like_cpp(|player| {
            player
                .inventory_runtime_like_cpp()
                .item_objects()
                .get(&target_item)
                .unwrap()
                .is_bop_tradeable()
        })
        .unwrap();
    assert!(!still_tradeable);

    // Cast item stack decremented from 2 -> 1 in runtime and persistence.
    assert_eq!(item_count(&pair.source, cast_item), Some(1));
    let requests = port.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0]
            .items
            .contains(&PlayerTradeItemPersistenceLikeCpp::MergeInto {
                item_guid: cast_item.counter() as u64,
                new_count: 1,
            })
    );

    // Packet order: SMSG_SPELL_GO + SMSG_ENCHANTMENT_LOG before TRADE_STATUS_COMPLETE.
    let src_ops: Vec<u16> = source_pkts.iter().map(|p| opcode(p)).collect();
    let dst_ops: Vec<u16> = partner_pkts.iter().map(|p| opcode(p)).collect();
    let src_go = src_ops
        .iter()
        .position(|&op| op == SPELL_GO)
        .expect("source SpellGo");
    let src_log = src_ops
        .iter()
        .position(|&op| op == ENCHANTMENT_LOG)
        .expect("source EnchantmentLog");
    let src_complete = source_pkts
        .iter()
        .position(|p| opcode(p) == TRADE_STATUS && status(p) == TRADE_STATUS_COMPLETE_LIKE_CPP)
        .expect("source TradeStatus Complete");
    assert!(src_go < src_log && src_log < src_complete);

    let dst_upd = dst_ops
        .iter()
        .position(|&op| op == UPDATE_OBJECT)
        .expect("partner item enchantment UpdateObject");
    let dst_go = dst_ops
        .iter()
        .position(|&op| op == SPELL_GO)
        .expect("partner SpellGo");
    let dst_log = dst_ops
        .iter()
        .position(|&op| op == ENCHANTMENT_LOG)
        .expect("partner EnchantmentLog");
    let dst_complete = partner_pkts
        .iter()
        .position(|p| opcode(p) == TRADE_STATUS && status(p) == TRADE_STATUS_COMPLETE_LIKE_CPP)
        .expect("partner TradeStatus Complete");
    assert!(dst_upd < dst_go && dst_go < dst_log && dst_log < dst_complete);

    // Trade cleared on both sides.
    assert!(
        wow_world_social::player_trade_state_snapshot_like_cpp(
            &pair.source.core,
            &pair.source.social
        )
        .flatten()
        .is_none()
    );
    assert!(
        wow_world_social::player_trade_state_snapshot_like_cpp(
            &pair.partner.core,
            &pair.partner.social
        )
        .flatten()
        .is_none()
    );
}

#[tokio::test]
async fn trade_accept_executes_temporary_enchant_and_removes_last_cast_item_like_cpp() {
    let mut pair = open_pair().await;
    let port = install_port(&mut pair, false);
    install_enchant_spell(
        &mut pair.source,
        7419,
        spell_effect_types::SPELL_EFFECT_ENCHANT_ITEM_TEMPORARY,
        42,
        1800,
    );
    let cast_item = ObjectGuid::create_item(1, 2101);
    let target_item = ObjectGuid::create_item(1, 2102);
    insert_trade_item(&mut pair.source, pair.source_guid, 35, cast_item, 700);
    insert_trade_item(&mut pair.partner, pair.partner_guid, 35, target_item, 701);

    pair.partner
        .handle_set_trade_item(set_trade_item_packet(6, 255, 35))
        .await;
    pair.source
        .handle_set_trade_spell(set_trade_spell_packet(7419, 255, 35))
        .await;
    let _ = drain(&mut pair).await;

    let partner_idx = trade(&pair.source).server_state_index;
    pair.partner
        .handle_accept_trade(accept_trade_packet(partner_idx))
        .await;
    let _ = drain(&mut pair).await;

    accept_as_coordinator(&mut pair).await;
    let _ = drain(&mut pair).await;

    assert_eq!(
        item_enchantment(
            &pair.partner,
            target_item,
            EnchantmentSlot::EnhancementTemporary
        ),
        (42, 1_800_000)
    );
    assert_eq!(item_count(&pair.source, cast_item), None);
    let requests = port.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0]
            .items
            .contains(&PlayerTradeItemPersistenceLikeCpp::FullyMerged {
                item_guid: cast_item.counter() as u64,
                from_owner_guid: pair.source_guid.counter() as u64,
            })
    );
}

#[tokio::test]
async fn trade_accept_check_cast_failure_sends_cast_failed_and_keeps_trade_open_like_cpp() {
    let mut pair = open_pair().await;
    let port = install_port(&mut pair, false);
    install_enchant_spell(
        &mut pair.source,
        7418,
        spell_effect_types::SPELL_EFFECT_ENCHANT_ITEM,
        3789,
        0,
    );
    let target_item = ObjectGuid::create_item(1, 2201);
    insert_trade_item(&mut pair.partner, pair.partner_guid, 35, target_item, 701);

    pair.partner
        .handle_set_trade_item(set_trade_item_packet(6, 255, 35))
        .await;
    pair.source
        .handle_set_trade_spell(set_trade_spell_packet(7418, 255, 255))
        .await;
    let _ = drain(&mut pair).await;

    // Partner accepts, then source becomes stunned before accepting.
    let partner_idx = trade(&pair.source).server_state_index;
    pair.partner
        .handle_accept_trade(accept_trade_packet(partner_idx))
        .await;
    let _ = drain(&mut pair).await;

    pair.source
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player
                .unit_mut()
                .set_unit_flags_like_cpp(UnitFlags::STUNNED);
        })
        .unwrap();

    let source_idx = trade(&pair.partner).server_state_index;
    pair.source
        .handle_accept_trade(accept_trade_packet(source_idx))
        .await;
    let (source_pkts, partner_pkts) = drain(&mut pair).await;

    // Trade stays open (not committed, not cancelled), accept process cleared, spell reset to 0.
    assert!(port.requests.lock().unwrap().is_empty());
    let src_trade = trade(&pair.source);
    assert_eq!(src_trade.spell_id, 0);
    assert!(!src_trade.in_accept_process);
    assert!(!trade(&pair.partner).in_accept_process);

    // Caster receives SMSG_CAST_FAILED(Stunned); neither side receives TRADE_STATUS_CANCELLED.
    let cast_failed = source_pkts
        .iter()
        .find(|p| opcode(p) == CAST_FAILED)
        .expect("source receives SMSG_CAST_FAILED");
    let mut pkt = WorldPacket::from_bytes(&cast_failed[2..]);
    let _cast_id = pkt.read_packed_guid().unwrap();
    let spell_id = pkt.read_int32().unwrap();
    let _visual_id = pkt.read_uint32().unwrap();
    let reason = pkt.read_int32().unwrap();
    assert_eq!(spell_id, 7418);
    assert_eq!(reason, SpellCastResult::Stunned as i32);

    for pkts in [&source_pkts, &partner_pkts] {
        assert!(!pkts.iter().any(|p| {
            opcode(p) == TRADE_STATUS && status(p) == TRADE_STATUS_CANCELLED_LIKE_CPP
        }));
    }
    assert_eq!(
        item_enchantment(
            &pair.partner,
            target_item,
            EnchantmentSlot::EnhancementPermanent
        ),
        (0, 0)
    );
}

#[tokio::test]
async fn trade_accept_pre_check_failure_clears_spell_without_cast_failed_or_cancel_like_cpp() {
    let mut pair = open_pair().await;
    let port = install_port(&mut pair, false);
    install_enchant_spell(
        &mut pair.source,
        7418,
        spell_effect_types::SPELL_EFFECT_ENCHANT_ITEM,
        3789,
        0,
    );

    // Partner has NO non-traded item; source proposes enchant spell anyway.
    pair.source
        .handle_set_trade_spell(set_trade_spell_packet(7418, 255, 255))
        .await;
    let _ = drain(&mut pair).await;

    let partner_idx = trade(&pair.source).server_state_index;
    pair.partner
        .handle_accept_trade(accept_trade_packet(partner_idx))
        .await;
    let _ = drain(&mut pair).await;

    let source_idx = trade(&pair.partner).server_state_index;
    pair.source
        .handle_accept_trade(accept_trade_packet(source_idx))
        .await;
    let (source_pkts, partner_pkts) = drain(&mut pair).await;

    assert!(port.requests.lock().unwrap().is_empty());
    assert_eq!(trade(&pair.source).spell_id, 0);
    assert!(!trade(&pair.source).in_accept_process);
    assert!(!trade(&pair.partner).in_accept_process);
    for pkts in [&source_pkts, &partner_pkts] {
        assert!(!pkts.iter().any(|p| opcode(p) == CAST_FAILED));
        assert!(!pkts.iter().any(|p| {
            opcode(p) == TRADE_STATUS && status(p) == TRADE_STATUS_CANCELLED_LIKE_CPP
        }));
    }
}

#[tokio::test]
async fn trade_accept_executes_partner_side_prismatic_enchant_through_mirrored_commit_like_cpp() {
    let mut pair = open_pair().await;
    let _port = install_port(&mut pair, false);
    install_enchant_spell(
        &mut pair.partner,
        55628,
        spell_effect_types::SPELL_EFFECT_ENCHANT_ITEM_PRISMATIC,
        3717,
        0,
    );
    // Coordinator validates both spells using its SpellStore, so mirror spell info into source store too.
    let mut source_store = SpellStore::new();
    let mut info = trade_test_spell_info(55628);
    info.effects.push(SpellEffectInfo {
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_ENCHANT_ITEM_PRISMATIC,
        effect_misc_value_1: 3717,
        ..SpellEffectInfo::default()
    });
    source_store.insert(55628, info);
    pair.source.set_spell_store(Arc::new(source_store));

    let source_target_item = ObjectGuid::create_item(1, 2301);
    insert_trade_item(
        &mut pair.source,
        pair.source_guid,
        35,
        source_target_item,
        701,
    );

    pair.source
        .handle_set_trade_item(set_trade_item_packet(6, 255, 35))
        .await;
    pair.partner
        .handle_set_trade_spell(set_trade_spell_packet(55628, 255, 255))
        .await;
    let _ = drain(&mut pair).await;

    // Partner accepts first; source accepts second (coordinator -> mirrors snapshot to partner executor).
    let partner_idx = trade(&pair.source).server_state_index;
    pair.partner
        .handle_accept_trade(accept_trade_packet(partner_idx))
        .await;
    let _ = drain(&mut pair).await;

    accept_as_coordinator(&mut pair).await;
    let (source_pkts, partner_pkts) = drain(&mut pair).await;

    assert_eq!(
        item_enchantment(
            &pair.source,
            source_target_item,
            EnchantmentSlot::EnhancementSocketPrismatic
        ),
        (3717, 0)
    );
    assert!(source_pkts.iter().any(|p| opcode(p) == SPELL_GO));
    assert!(source_pkts.iter().any(|p| opcode(p) == ENCHANTMENT_LOG));
    assert!(partner_pkts.iter().any(|p| opcode(p) == SPELL_GO));
    assert!(partner_pkts.iter().any(|p| opcode(p) == ENCHANTMENT_LOG));
}
