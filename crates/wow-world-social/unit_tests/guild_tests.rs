// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild and guild-bank handler regression tests migrated from `wow-world`
//! under `#1441` T2 onto [`SocialTestHost`].

use std::sync::{Arc, Mutex};

use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_packet::WorldPacket;
use wow_packet::packets::misc::GuildCommandResult;
use wow_world_inventory::{
    RepresentedGuildBankInventoryMoveLikeCpp, RepresentedGuildBankListRequestLikeCpp,
    RepresentedGuildBankMoneyMoveLikeCpp, RepresentedGuildBankTabActionKindLikeCpp,
    RepresentedGuildBankTabActionLikeCpp,
};

use crate::test_host_support::SocialTestHost;

fn auto_guild_bank_item_packet(
    banker: ObjectGuid,
    bank_tab: u8,
    bank_slot: u8,
    container_item_slot: u8,
    container_slot: Option<u8>,
) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&banker);
    pkt.write_uint8(bank_tab);
    pkt.write_uint8(bank_slot);
    pkt.write_uint8(container_item_slot);
    pkt.write_bit(container_slot.is_some());
    pkt.flush_bits();
    if let Some(container_slot) = container_slot {
        pkt.write_uint8(container_slot);
    }
    pkt.reset_read();
    pkt
}

fn guild_bank_activate_packet(banker: ObjectGuid, full_update: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&banker);
    pkt.write_bit(full_update);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

fn guild_bank_query_tab_packet(banker: ObjectGuid, tab: u8, full_update: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&banker);
    pkt.write_uint8(tab);
    pkt.write_bit(full_update);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

fn guild_bank_money_packet(banker: ObjectGuid, money: u64) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&banker);
    pkt.write_uint64(money);
    pkt.reset_read();
    pkt
}

fn guild_bank_buy_tab_packet(banker: ObjectGuid, tab: u8) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&banker);
    pkt.write_uint8(tab);
    pkt.reset_read();
    pkt
}

fn guild_bank_update_tab_packet(
    banker: ObjectGuid,
    tab: u8,
    name: &str,
    icon: &str,
) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&banker);
    pkt.write_uint8(tab);
    pkt.write_bits(name.len() as u32, 7);
    pkt.write_bits(icon.len() as u32, 9);
    pkt.flush_bits();
    pkt.write_string(name);
    pkt.write_string(icon);
    pkt.reset_read();
    pkt
}

fn guild_bank_tab_query_packet(tab: i32) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(tab);
    pkt.reset_read();
    pkt
}

fn guild_bank_set_tab_text_packet(tab: i32, text: &str) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(tab);
    pkt.write_bits(text.len() as u32, 14);
    pkt.flush_bits();
    pkt.write_string(text);
    pkt.reset_read();
    pkt
}

fn auto_store_guild_bank_item_packet(
    banker: ObjectGuid,
    bank_tab: u8,
    bank_slot: u8,
) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&banker);
    pkt.write_uint8(bank_tab);
    pkt.write_uint8(bank_slot);
    pkt.reset_read();
    pkt
}

fn add_canonical_test_player_on_map(
    canonical: &Arc<Mutex<wow_map::MapManager>>,
    guid: ObjectGuid,
    position: Position,
    map_id: u32,
    instance_id: u32,
) {
    let mut player = wow_entities::Player::new(Some(1), false);
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().world_mut().set_name("ToyDynamicTester");
    player
        .unit_mut()
        .world_mut()
        .set_map(map_id, instance_id)
        .unwrap();
    player.unit_mut().world_mut().relocate(position);
    player.unit_mut().set_max_health(100);
    player.unit_mut().set_health(100);
    player.unit_mut().set_faction(1);
    player.unit_mut().world_mut().object_mut().add_to_world();

    canonical
        .lock()
        .unwrap()
        .create_world_map(map_id, instance_id)
        .map_mut()
        .insert_map_object_record(wow_entities::MapObjectRecord::new_player(player).unwrap())
        .unwrap();
}

fn install_represented_guild_bank(host: &mut SocialTestHost, banker: ObjectGuid, guild_id: u64) {
    let canonical = Arc::new(Mutex::new(wow_map::MapManager::default()));
    let position = Position::new(14.0, 0.0, 0.0, 0.0);

    host.core.current_map_id = 571;
    host.hub_mut()
        .set_player_position_like_cpp(Position::new(10.0, 0.0, 0.0, 0.0));
    host.set_guild_id(guild_id);
    host.core.canonical_map_manager = Some(Arc::clone(&canonical));
    {
        let mut hub = wow_world_core::session::HubMut {
            core: &mut host.core,
            catalogs: &mut host.catalogs,
            config: &mut host.config,
            fixtures: &mut host.fixtures,
        };
        host.world_entities
            .record_represented_gameobject_runtime_state_like_cpp(
                &mut hub,
                571,
                banker,
                777,
                position,
                wow_entities::GAMEOBJECT_TYPE_GUILD_BANK as u8,
            );
    }

    let mut gameobject = wow_entities::GameObject::new();
    gameobject.world_mut().object_mut().create(banker);
    gameobject.world_mut().object_mut().set_entry(777);
    gameobject.world_mut().set_map(571, 0).unwrap();
    gameobject.world_mut().relocate(position);
    gameobject.world_mut().object_mut().add_to_world();
    canonical
        .lock()
        .unwrap()
        .create_world_map(571, 0)
        .map_mut()
        .insert_map_object_record(
            wow_entities::MapObjectRecord::new_game_object(gameobject).unwrap(),
        )
        .unwrap();
}

fn guild_id_invited(host: &SocialTestHost) -> u64 {
    host.social
        .represented_guild_state_for_test_like_cpp()
        .invited_guild_id
        .unwrap_or(0)
}

fn set_player_gold(host: &mut SocialTestHost, gold: u64) {
    let mut hub = wow_world_core::session::HubMut {
        core: &mut host.core,
        catalogs: &mut host.catalogs,
        config: &mut host.config,
        fixtures: &mut host.fixtures,
    };
    host.inventory.set_player_gold_like_cpp(&mut hub, gold);
}

#[tokio::test]
async fn decline_guild_invites_sets_and_clears_auto_decline_flag_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let canonical = Arc::new(Mutex::new(wow_map::MapManager::default()));
    let player_guid = ObjectGuid::create_player(1, 9011);
    host.core.player_guid = Some(player_guid);
    host.core.current_map_id = 571;
    host.hub_mut()
        .set_player_position_like_cpp(Position::new(1.0, 2.0, 3.0, 0.0));
    host.core.canonical_map_manager = Some(Arc::clone(&canonical));
    add_canonical_test_player_on_map(
        &canonical,
        player_guid,
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        0,
    );

    let mut enable = WorldPacket::new_empty();
    enable.write_bit(true);
    enable.flush_bits();
    enable.reset_read();
    host.guild_cx().handle_decline_guild_invites(enable).await;
    assert!(
        host.social
            .represented_auto_decline_guild_invites_like_cpp(host.hub_ref())
    );

    let mut disable = WorldPacket::new_empty();
    disable.write_bit(false);
    disable.flush_bits();
    disable.reset_read();
    host.guild_cx().handle_decline_guild_invites(disable).await;
    assert!(
        !host
            .social
            .represented_auto_decline_guild_invites_like_cpp(host.hub_ref())
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn decline_guild_invites_short_packet_does_not_change_flag_like_cpp() {
    let (mut host, _send_rx) = SocialTestHost::new();
    host.guild_cx()
        .handle_decline_guild_invites(WorldPacket::from_bytes(&[]))
        .await;

    assert!(
        !host
            .social
            .represented_auto_decline_guild_invites_like_cpp(host.hub_ref())
    );
}

#[tokio::test]
async fn guild_decline_invitation_clears_pending_invite_when_unguilded_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.set_guild_id(0);
    host.set_guild_id_invited(7_001);

    host.guild_cx()
        .handle_guild_decline_invitation(WorldPacket::new_empty())
        .await;

    assert_eq!(guild_id_invited(&host), 0);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_decline_invitation_preserves_pending_invite_when_already_guilded_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.set_guild_id(42);
    host.set_guild_id_invited(7_001);

    host.guild_cx()
        .handle_guild_decline_invitation(WorldPacket::new_empty())
        .await;

    assert_eq!(guild_id_invited(&host), 7_001);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn accept_guild_invite_records_invited_guild_when_unguilded_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.set_guild_id(0);
    host.set_guild_id_invited(7_001);

    host.guild_cx()
        .handle_accept_guild_invite(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.social.represented_guild_accept_invites_like_cpp(),
        &[7_001]
    );
    assert_eq!(guild_id_invited(&host), 7_001);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn accept_guild_invite_ignores_guilded_player_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.set_guild_id(42);
    host.set_guild_id_invited(7_001);

    host.guild_cx()
        .handle_accept_guild_invite(WorldPacket::new_empty())
        .await;

    assert!(
        host.social
            .represented_guild_accept_invites_like_cpp()
            .is_empty()
    );
    assert_eq!(guild_id_invited(&host), 7_001);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn accept_guild_invite_ignores_missing_invited_guild_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.set_guild_id(0);
    host.set_guild_id_invited(0);

    host.guild_cx()
        .handle_accept_guild_invite(WorldPacket::new_empty())
        .await;

    assert!(
        host.social
            .represented_guild_accept_invites_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_remaining_withdraw_money_without_guild_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.guild_cx()
        .handle_guild_bank_remaining_withdraw_money_query(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn auto_guild_bank_item_without_guild_or_banker_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 11);

    host.guild_bank_cx()
        .handle_auto_guild_bank_item(auto_guild_bank_item_packet(banker, 1, 2, 20, Some(255)))
        .await;
    host.guild_bank_cx()
        .handle_auto_store_guild_bank_item(auto_store_guild_bank_item_packet(banker, 1, 2))
        .await;

    assert!(
        host.inventory
            .represented_guild_bank_inventory_moves_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_activate_without_banker_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 14);

    host.guild_bank_cx()
        .handle_guild_bank_activate(guild_bank_activate_packet(banker, true))
        .await;

    assert!(
        host.inventory
            .represented_guild_bank_list_requests_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_activate_without_guild_sends_view_tab_error_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 15);
    install_represented_guild_bank(&mut host, banker, 0);

    host.guild_bank_cx()
        .handle_guild_bank_activate(guild_bank_activate_packet(banker, true))
        .await;

    assert!(
        host.inventory
            .represented_guild_bank_list_requests_like_cpp()
            .is_empty()
    );
    let bytes = send_rx.try_recv().unwrap();
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        wow_constants::ServerOpcodes::GuildCommandResult as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(
        pkt.read_int32().unwrap(),
        GuildCommandResult::ERR_PLAYER_NOT_IN_GUILD_LIKE_CPP
    );
    assert_eq!(
        pkt.read_int32().unwrap(),
        GuildCommandResult::COMMAND_VIEW_TAB_LIKE_CPP
    );
    assert_eq!(pkt.read_bits(8).unwrap(), 0);
    assert_eq!(pkt.remaining(), 0);
}

#[tokio::test]
async fn guild_bank_activate_records_represented_bank_list_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 16);
    install_represented_guild_bank(&mut host, banker, 42);

    host.guild_bank_cx()
        .handle_guild_bank_activate(guild_bank_activate_packet(banker, true))
        .await;

    assert_eq!(
        host.inventory
            .represented_guild_bank_list_requests_like_cpp(),
        &[RepresentedGuildBankListRequestLikeCpp {
            banker,
            guild_id: 42,
            tab: 0,
            full_update: true,
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_query_tab_without_banker_or_guild_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 17);

    host.guild_bank_cx()
        .handle_guild_bank_query_tab(guild_bank_query_tab_packet(banker, 4, true))
        .await;

    assert!(
        host.inventory
            .represented_guild_bank_list_requests_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());

    install_represented_guild_bank(&mut host, banker, 0);
    host.guild_bank_cx()
        .handle_guild_bank_query_tab(guild_bank_query_tab_packet(banker, 4, true))
        .await;

    assert!(
        host.inventory
            .represented_guild_bank_list_requests_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_query_tab_records_bank_list_with_forced_full_update_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 18);
    install_represented_guild_bank(&mut host, banker, 42);

    host.guild_bank_cx()
        .handle_guild_bank_query_tab(guild_bank_query_tab_packet(banker, 4, false))
        .await;

    assert_eq!(
        host.inventory
            .represented_guild_bank_list_requests_like_cpp(),
        &[RepresentedGuildBankListRequestLikeCpp {
            banker,
            guild_id: 42,
            tab: 4,
            full_update: true,
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_money_without_banker_guild_or_money_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 19);

    host.guild_bank_cx()
        .handle_guild_bank_deposit_money(guild_bank_money_packet(banker, 25))
        .await;
    host.guild_bank_cx()
        .handle_guild_bank_withdraw_money(guild_bank_money_packet(banker, 25))
        .await;
    assert!(
        host.inventory
            .represented_guild_bank_money_moves_like_cpp()
            .is_empty()
    );

    install_represented_guild_bank(&mut host, banker, 0);
    host.guild_bank_cx()
        .handle_guild_bank_deposit_money(guild_bank_money_packet(banker, 25))
        .await;
    host.guild_bank_cx()
        .handle_guild_bank_withdraw_money(guild_bank_money_packet(banker, 25))
        .await;
    host.guild_bank_cx()
        .handle_guild_bank_deposit_money(guild_bank_money_packet(banker, 0))
        .await;
    host.guild_bank_cx()
        .handle_guild_bank_withdraw_money(guild_bank_money_packet(banker, 0))
        .await;

    assert!(
        host.inventory
            .represented_guild_bank_money_moves_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_deposit_money_requires_player_money_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 20);
    install_represented_guild_bank(&mut host, banker, 42);
    set_player_gold(&mut host, 10);

    host.guild_bank_cx()
        .handle_guild_bank_deposit_money(guild_bank_money_packet(banker, 25))
        .await;
    assert!(
        host.inventory
            .represented_guild_bank_money_moves_like_cpp()
            .is_empty()
    );

    set_player_gold(&mut host, 100);
    host.guild_bank_cx()
        .handle_guild_bank_deposit_money(guild_bank_money_packet(banker, 25))
        .await;

    assert_eq!(
        host.inventory.represented_guild_bank_money_moves_like_cpp(),
        &[RepresentedGuildBankMoneyMoveLikeCpp {
            banker,
            guild_id: 42,
            deposit: true,
            money: 25,
        }]
    );
    assert_eq!(host.inventory.player_gold_for_test_like_cpp(), 100);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_withdraw_money_records_without_player_money_check_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 21);
    install_represented_guild_bank(&mut host, banker, 42);
    set_player_gold(&mut host, 0);

    host.guild_bank_cx()
        .handle_guild_bank_withdraw_money(guild_bank_money_packet(banker, 30))
        .await;

    assert_eq!(
        host.inventory.represented_guild_bank_money_moves_like_cpp(),
        &[RepresentedGuildBankMoneyMoveLikeCpp {
            banker,
            guild_id: 42,
            deposit: false,
            money: 30,
        }]
    );
    assert_eq!(host.inventory.player_gold_for_test_like_cpp(), 0);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_buy_tab_accepts_empty_banker_but_requires_guild_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.guild_bank_cx()
        .handle_guild_bank_buy_tab(guild_bank_buy_tab_packet(ObjectGuid::EMPTY, 1))
        .await;
    assert!(
        host.inventory
            .represented_guild_bank_tab_actions_like_cpp()
            .is_empty()
    );

    host.set_guild_id(42);
    host.guild_bank_cx()
        .handle_guild_bank_buy_tab(guild_bank_buy_tab_packet(ObjectGuid::EMPTY, 1))
        .await;

    assert_eq!(
        host.inventory.represented_guild_bank_tab_actions_like_cpp(),
        &[RepresentedGuildBankTabActionLikeCpp {
            banker: None,
            guild_id: 42,
            tab: 1,
            action: RepresentedGuildBankTabActionKindLikeCpp::Buy,
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_buy_tab_requires_interactable_nonempty_banker_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 22);
    host.set_guild_id(42);

    host.guild_bank_cx()
        .handle_guild_bank_buy_tab(guild_bank_buy_tab_packet(banker, 2))
        .await;
    assert!(
        host.inventory
            .represented_guild_bank_tab_actions_like_cpp()
            .is_empty()
    );

    install_represented_guild_bank(&mut host, banker, 42);
    host.guild_bank_cx()
        .handle_guild_bank_buy_tab(guild_bank_buy_tab_packet(banker, 2))
        .await;

    assert_eq!(
        host.inventory.represented_guild_bank_tab_actions_like_cpp(),
        &[RepresentedGuildBankTabActionLikeCpp {
            banker: Some(banker),
            guild_id: 42,
            tab: 2,
            action: RepresentedGuildBankTabActionKindLikeCpp::Buy,
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_update_tab_requires_name_icon_banker_and_guild_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 23);

    host.guild_bank_cx()
        .handle_guild_bank_update_tab(guild_bank_update_tab_packet(
            banker,
            3,
            "Raid",
            "inv_misc_bag",
        ))
        .await;
    assert!(
        host.inventory
            .represented_guild_bank_tab_actions_like_cpp()
            .is_empty()
    );

    install_represented_guild_bank(&mut host, banker, 42);
    host.guild_bank_cx()
        .handle_guild_bank_update_tab(guild_bank_update_tab_packet(banker, 3, "", "icon"))
        .await;
    host.guild_bank_cx()
        .handle_guild_bank_update_tab(guild_bank_update_tab_packet(banker, 3, "Raid", ""))
        .await;
    assert!(
        host.inventory
            .represented_guild_bank_tab_actions_like_cpp()
            .is_empty()
    );

    host.guild_bank_cx()
        .handle_guild_bank_update_tab(guild_bank_update_tab_packet(
            banker,
            3,
            "Raid",
            "inv_misc_bag",
        ))
        .await;

    assert_eq!(
        host.inventory.represented_guild_bank_tab_actions_like_cpp(),
        &[RepresentedGuildBankTabActionLikeCpp {
            banker: Some(banker),
            guild_id: 42,
            tab: 3,
            action: RepresentedGuildBankTabActionKindLikeCpp::Update {
                name: "Raid".to_string(),
                icon: "inv_misc_bag".to_string(),
            },
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_bank_log_text_and_set_text_require_guild_only_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.guild_bank_cx()
        .handle_guild_bank_log_query(guild_bank_tab_query_packet(7))
        .await;
    host.guild_bank_cx()
        .handle_guild_bank_text_query(guild_bank_tab_query_packet(2))
        .await;
    host.guild_bank_cx()
        .handle_guild_bank_set_tab_text(guild_bank_set_tab_text_packet(2, "hello"))
        .await;
    assert!(
        host.inventory
            .represented_guild_bank_tab_actions_like_cpp()
            .is_empty()
    );

    host.set_guild_id(42);
    host.guild_bank_cx()
        .handle_guild_bank_log_query(guild_bank_tab_query_packet(7))
        .await;
    host.guild_bank_cx()
        .handle_guild_bank_text_query(guild_bank_tab_query_packet(2))
        .await;
    host.guild_bank_cx()
        .handle_guild_bank_set_tab_text(guild_bank_set_tab_text_packet(2, "hello"))
        .await;

    assert_eq!(
        host.inventory.represented_guild_bank_tab_actions_like_cpp(),
        &[
            RepresentedGuildBankTabActionLikeCpp {
                banker: None,
                guild_id: 42,
                tab: 7,
                action: RepresentedGuildBankTabActionKindLikeCpp::LogQuery,
            },
            RepresentedGuildBankTabActionLikeCpp {
                banker: None,
                guild_id: 42,
                tab: 2,
                action: RepresentedGuildBankTabActionKindLikeCpp::TextQuery,
            },
            RepresentedGuildBankTabActionLikeCpp {
                banker: None,
                guild_id: 42,
                tab: 2,
                action: RepresentedGuildBankTabActionKindLikeCpp::SetText {
                    text: "hello".to_string(),
                },
            },
        ]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn auto_guild_bank_item_records_represented_swap_with_inventory_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 12);
    install_represented_guild_bank(&mut host, banker, 42);

    host.guild_bank_cx()
        .handle_auto_guild_bank_item(auto_guild_bank_item_packet(
            banker,
            2,
            14,
            wow_entities::INVENTORY_SLOT_ITEM_START,
            None,
        ))
        .await;

    assert_eq!(
        host.inventory
            .represented_guild_bank_inventory_moves_like_cpp(),
        &[RepresentedGuildBankInventoryMoveLikeCpp {
            banker,
            guild_id: 42,
            to_char: false,
            bank_tab: 2,
            bank_slot: 14,
            player_bag: wow_entities::INVENTORY_SLOT_BAG_0,
            player_slot: wow_entities::INVENTORY_SLOT_ITEM_START,
            stack_count: 0,
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn auto_store_guild_bank_item_records_null_slot_to_char_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 13);
    install_represented_guild_bank(&mut host, banker, 42);

    host.guild_bank_cx()
        .handle_auto_store_guild_bank_item(auto_store_guild_bank_item_packet(banker, 3, 19))
        .await;

    assert_eq!(
        host.inventory
            .represented_guild_bank_inventory_moves_like_cpp(),
        &[RepresentedGuildBankInventoryMoveLikeCpp {
            banker,
            guild_id: 42,
            to_char: true,
            bank_tab: 3,
            bank_slot: 19,
            player_bag: wow_entities::INVENTORY_SLOT_BAG_0,
            player_slot: wow_entities::NULL_SLOT,
            stack_count: 0,
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn guild_set_achievement_tracking_without_guild_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(2);
    pkt.write_uint32(100);
    pkt.write_uint32(200);
    pkt.reset_read();

    host.guild_cx()
        .handle_guild_set_achievement_tracking(pkt)
        .await;

    assert!(send_rx.try_recv().is_err());
}
