// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Single-session trade handler tests migrated from `wow-world` under `#1441` T2.

use crate::test_host_support::SocialTestHost;
use crate::{
    player_trade_state_snapshot_like_cpp, resolved_represented_active_trade_partner_like_cpp,
};
use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::{
    TRADE_STATUS_CANCELLED_LIKE_CPP, TRADE_STATUS_INITIATED_LIKE_CPP,
    TRADE_STATUS_PLAYER_BUSY_LIKE_CPP, TRADE_STATUS_PLAYER_IGNORED_LIKE_CPP,
};

#[tokio::test]
async fn cancel_trade_without_active_trade_is_noop_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.trade_cx()
        .handle_cancel_trade(WorldPacket::new_empty())
        .await;

    assert!(
        host.social
            .represented_trade_cancel_statuses_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn cancel_trade_cancels_represented_trade_and_sends_status_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let partner_guid = ObjectGuid::create_player(1, 88);
    host.trade_cx()
        .set_represented_active_trade_partner_like_cpp(Some(partner_guid));

    host.trade_cx()
        .handle_cancel_trade(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.social.represented_trade_cancel_statuses_like_cpp(),
        &[TRADE_STATUS_CANCELLED_LIKE_CPP]
    );
    assert!(
        resolved_represented_active_trade_partner_like_cpp(&host.core, &host.social)
            .flatten()
            .is_none()
    );
    let bytes = send_rx.try_recv().expect("trade status");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::TradeStatus as u16
    );
    assert_eq!(bytes[2], TRADE_STATUS_CANCELLED_LIKE_CPP << 2);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn unaccept_trade_without_active_trade_is_noop_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.trade_cx()
        .handle_unaccept_trade(WorldPacket::new_empty())
        .await;

    assert!(
        !player_trade_state_snapshot_like_cpp(&host.core, &host.social)
            .flatten()
            .is_some_and(|trade| trade.accepted)
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn busy_trade_without_active_trade_is_noop_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.trade_cx()
        .handle_busy_trade(WorldPacket::new_empty())
        .await;

    assert!(
        host.social
            .represented_trade_cancel_statuses_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn busy_trade_cancels_represented_trade_and_sends_status_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let partner_guid = ObjectGuid::create_player(1, 88);
    host.trade_cx()
        .set_represented_active_trade_partner_like_cpp(Some(partner_guid));

    host.trade_cx()
        .handle_busy_trade(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.social.represented_trade_cancel_statuses_like_cpp(),
        &[TRADE_STATUS_PLAYER_BUSY_LIKE_CPP]
    );
    assert!(
        resolved_represented_active_trade_partner_like_cpp(&host.core, &host.social)
            .flatten()
            .is_none()
    );
    let bytes = send_rx.try_recv().expect("trade status");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::TradeStatus as u16
    );
    assert_eq!(bytes[2], TRADE_STATUS_PLAYER_BUSY_LIKE_CPP << 1);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn begin_trade_without_active_trade_is_noop_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.trade_cx()
        .handle_begin_trade(WorldPacket::new_empty())
        .await;

    assert!(
        resolved_represented_active_trade_partner_like_cpp(&host.core, &host.social)
            .flatten()
            .is_none()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn begin_trade_sends_initiated_status_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let partner_guid = ObjectGuid::create_player(1, 88);
    host.trade_cx()
        .set_represented_active_trade_partner_like_cpp(Some(partner_guid));

    host.trade_cx()
        .handle_begin_trade(WorldPacket::new_empty())
        .await;

    assert_eq!(
        resolved_represented_active_trade_partner_like_cpp(&host.core, &host.social).flatten(),
        Some(partner_guid)
    );
    let bytes = send_rx.try_recv().expect("trade status");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::TradeStatus as u16
    );
    assert_eq!(bytes[2], TRADE_STATUS_INITIATED_LIKE_CPP << 2);
    assert_eq!(
        u32::from_le_bytes([bytes[3], bytes[4], bytes[5], bytes[6]]),
        0
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn ignore_trade_without_active_trade_is_noop_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.trade_cx()
        .handle_ignore_trade(WorldPacket::new_empty())
        .await;

    assert!(
        host.social
            .represented_trade_cancel_statuses_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn ignore_trade_cancels_represented_trade_and_sends_status_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let partner_guid = ObjectGuid::create_player(1, 88);
    host.trade_cx()
        .set_represented_active_trade_partner_like_cpp(Some(partner_guid));

    host.trade_cx()
        .handle_ignore_trade(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.social.represented_trade_cancel_statuses_like_cpp(),
        &[TRADE_STATUS_PLAYER_IGNORED_LIKE_CPP]
    );
    assert!(
        resolved_represented_active_trade_partner_like_cpp(&host.core, &host.social)
            .flatten()
            .is_none()
    );
    let bytes = send_rx.try_recv().expect("trade status");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::TradeStatus as u16
    );
    assert_eq!(bytes[2], TRADE_STATUS_PLAYER_IGNORED_LIKE_CPP << 2);
    assert!(send_rx.try_recv().is_err());
}

#[test]
fn validate_trade_spell_rejects_partner_vellum_with_not_tradeable_like_cpp() {
    use crate::trade_contents::TRADE_SLOT_NONTRADED_LIKE_CPP;
    use crate::trade_spells::{TradeSpellRejectLikeCpp, validate_trade_spell_at_accept_like_cpp};
    use wow_constants::{DeathState, SpellCastResult};
    use wow_data::item::stats::ITEM_FLAG3_CAN_STORE_ENCHANTS_LIKE_CPP;
    use wow_data::spell::spell_effect_types::SPELL_EFFECT_ENCHANT_ITEM;
    use wow_data::{
        ItemSparseTemplateEntry, ItemStatsStore, SpellEffectInfo, SpellInfo, SpellStore,
    };
    use wow_entities::{Item, Player, PlayerInventoryItem};

    const SPELL_ENCHANT_CHEST: i32 = 44_623;
    const ITEM_ARMOR_VELLUM: u32 = 38_682;
    const ITEM_CHEST_ARMOR: u32 = 40_550;

    let mut spell_store = SpellStore::new();
    spell_store.insert(
        SPELL_ENCHANT_CHEST,
        SpellInfo {
            spell_id: SPELL_ENCHANT_CHEST,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_ENCHANT_ITEM,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: SPELL_EFFECT_ENCHANT_ITEM,
                effect_misc_value_1: 3_252,
                ..Default::default()
            }],
        },
    );
    let tpl = |flags2: u32| ItemSparseTemplateEntry {
        flags: [0, 0, flags2, 0],
        bag_family: 0,
        start_quest_id: 0,
        stackable: 20,
        max_count: 0,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price: 0,
        buy_price: 0,
        vendor_stack_count: 1,
        price_variance: 0.0,
        price_random_value: 0.0,
        max_durability: 0,
        other_faction_item_id: 0,
        content_tuning_id: 0,
        player_level_to_item_level_curve_id: 0,
        limit_category: 0,
        instance_bound: 0,
        zone_bound: [0, 0],
        required_reputation_faction: 0,
        allowable_class: -1,
        required_expansion: 0,
        bonding: 0,
        container_slots: 0,
        inventory_type: 0,
    };
    let stats_store = ItemStatsStore::from_sparse_and_random_property_templates(
        [
            (
                ITEM_ARMOR_VELLUM,
                tpl(ITEM_FLAG3_CAN_STORE_ENCHANTS_LIKE_CPP),
            ),
            (ITEM_CHEST_ARMOR, tpl(0)),
        ],
        [],
    );

    let caster_guid = ObjectGuid::create_player(1, 218_1);
    let partner_guid = ObjectGuid::create_player(1, 218_2);
    let mut caster = Player::new(Some(218_1), false);
    caster
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(caster_guid);
    caster.unit_mut().set_death_state(DeathState::Alive);
    caster
        .gameplay_state_mut()
        .spells
        .add_known_spell_like_cpp(SPELL_ENCHANT_CHEST);
    caster.open_trade_like_cpp(partner_guid);
    caster.set_trade_spell_value_like_cpp(SPELL_ENCHANT_CHEST as u32, None, 1);

    let mut partner = Player::new(Some(218_2), false);
    partner
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(partner_guid);
    partner.unit_mut().set_death_state(DeathState::Alive);
    partner.open_trade_like_cpp(caster_guid);

    let put_item = |p: &mut Player, slot: u8, db_guid: i64, entry: u32| {
        let g = ObjectGuid::create_item(1, db_guid);
        let mut item = Item::new(0);
        item.object_mut().create(g);
        item.object_mut().set_entry(entry);
        item.set_owner_guid(partner_guid);
        item.set_contained_in(partner_guid);
        item.set_slot(slot);
        item.set_count(1);
        let inv = p.inventory_runtime_mut_like_cpp();
        inv.store_item_object_like_cpp(item);
        inv.store_item_in_slot_like_cpp(
            slot,
            PlayerInventoryItem {
                guid: g,
                entry_id: entry,
                db_guid: db_guid as u64,
                inventory_type: None,
            },
        );
        g
    };

    let vellum_guid = put_item(&mut partner, 23, 218_901, ITEM_ARMOR_VELLUM);
    partner.set_trade_slot_item_like_cpp(TRADE_SLOT_NONTRADED_LIKE_CPP, Some(vellum_guid), true, 1);
    let res = validate_trade_spell_at_accept_like_cpp(
        &caster,
        &partner,
        0,
        Some(&spell_store),
        None,
        Some(&stats_store),
    );
    assert_eq!(
        res,
        Err(TradeSpellRejectLikeCpp::CheckCastFailed(
            SpellCastResult::NotTradeable
        ))
    );

    let chest_guid = put_item(&mut partner, 24, 218_902, ITEM_CHEST_ARMOR);
    partner.set_trade_slot_item_like_cpp(TRADE_SLOT_NONTRADED_LIKE_CPP, Some(chest_guid), true, 2);
    let ok = validate_trade_spell_at_accept_like_cpp(
        &caster,
        &partner,
        0,
        Some(&spell_store),
        None,
        Some(&stats_store),
    );
    assert!(
        ok.expect("normal chest armor enchant allowed in trade")
            .is_some()
    );
}
