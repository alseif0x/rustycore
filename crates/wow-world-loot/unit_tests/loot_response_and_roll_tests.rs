//! Session-free loot response, FFA loot, item context, and roll packet tests
//! moved from `wow-world` (`handlers/loot_tests/{item_1,item_2,loot_1}.rs`)
//! under #1441 T1.

use crate::{
    LOOT_SLOT_TYPE_ALLOW_LOOT_LIKE_CPP, LOOT_SLOT_TYPE_ROLL_ONGOING_LIKE_CPP, loot_item_context,
    loot_type_for_client_like_cpp, represented_loot_response_items_like_cpp,
    start_loot_roll_packet_like_cpp,
};
use wow_core::{ObjectGuid, guid::HighGuid};
use wow_entities::{Item, ItemCreateInfo, MAX_ITEM_SPELLS};
use wow_loot::{
    CreatureLoot, LOOT_METHOD_GROUP_LIKE_CPP, LOOT_SLOT_TYPE_OWNER_LIKE_CPP, LootEntry,
    LootEntryFlags, mark_loot_allowed_for_player_like_cpp,
    mark_loot_item_looted_for_player_like_cpp,
};
use wow_packet::packets::loot::{
    LOOT_TYPE_CHEST_LIKE_CPP, LOOT_TYPE_CORPSE_LIKE_CPP, LOOT_TYPE_CORPSE_PERSONAL_LIKE_CPP,
    LOOT_TYPE_DISENCHANTING_LIKE_CPP, LOOT_TYPE_FISHING_JUNK_LIKE_CPP, LOOT_TYPE_FISHING_LIKE_CPP,
    LOOT_TYPE_FISHINGHOLE_LIKE_CPP, LOOT_TYPE_GATHERING_NODE_LIKE_CPP, LOOT_TYPE_INSIGNIA_LIKE_CPP,
    LOOT_TYPE_ITEM_LIKE_CPP, LOOT_TYPE_MILLING_LIKE_CPP, LOOT_TYPE_NONE_LIKE_CPP,
    LOOT_TYPE_PROSPECTING_LIKE_CPP, LOOT_TYPE_SKINNING_LIKE_CPP,
};

const ROLL_ALL_TYPE_NO_DISENCHANT_LIKE_CPP: u8 = 0x07;

fn represented_loot_entry(loot_list_id: u8, item_id: u32, looter: ObjectGuid) -> LootEntry {
    LootEntry {
        loot_list_id,
        item_id,
        quantity: 1,
        random_properties_id: 0,
        random_properties_seed: 0,
        item_context: 0,
        flags: LootEntryFlags {
            counted: true,
            ..LootEntryFlags::default()
        },
        allowed_looters: vec![looter],
        roll_winner: ObjectGuid::EMPTY,
        ffa_looted_by: Vec::new(),
        taken: false,
    }
}

#[test]
fn represented_loot_response_items_use_cpp_ui_type_decision_tree() {
    let player_guid = ObjectGuid::create_player(1, 42);
    let other_guid = ObjectGuid::create_player(1, 77);
    let loot_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 1, 100);

    let mut rolling_entry = represented_loot_entry(0, 25, player_guid);
    rolling_entry.flags.blocked = true;

    let mut won_entry = represented_loot_entry(1, 26, player_guid);
    won_entry.roll_winner = player_guid;

    let mut hidden_entry = represented_loot_entry(2, 27, player_guid);
    hidden_entry.roll_winner = other_guid;

    let mut allowed_entry = represented_loot_entry(3, 28, player_guid);
    allowed_entry.flags.under_threshold = true;

    let loot = CreatureLoot {
        loot_guid,
        coins: 0,
        unlooted_count: 0,
        loot_type: LOOT_TYPE_CORPSE_LIKE_CPP,
        dungeon_encounter_id: 0,
        loot_method: LOOT_METHOD_GROUP_LIKE_CPP,
        loot_master: ObjectGuid::EMPTY,
        round_robin_player: ObjectGuid::EMPTY,
        player_ffa_items: Vec::new(),
        players_looting: Vec::new(),
        allowed_looters: vec![player_guid],
        items: vec![rolling_entry, won_entry, hidden_entry, allowed_entry],
        looted_by_player: false,
    };

    let items = represented_loot_response_items_like_cpp(&loot, player_guid);

    assert_eq!(items.len(), 3);
    assert_eq!(items[0].loot_list_id, 0);
    assert_eq!(items[0].ui_type, LOOT_SLOT_TYPE_ROLL_ONGOING_LIKE_CPP);
    assert_eq!(items[1].loot_list_id, 1);
    assert_eq!(items[1].ui_type, LOOT_SLOT_TYPE_OWNER_LIKE_CPP);
    assert_eq!(items[2].loot_list_id, 3);
    assert_eq!(items[2].ui_type, LOOT_SLOT_TYPE_ALLOW_LOOT_LIKE_CPP);
}

#[test]
fn represented_ffa_loot_uses_player_ffa_items_like_cpp() {
    let player_guid = ObjectGuid::create_player(1, 42);
    let other_guid = ObjectGuid::create_player(1, 77);
    let loot_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 1, 101);

    let mut ffa_entry = represented_loot_entry(0, 25, player_guid);
    ffa_entry.flags.freeforall = true;
    ffa_entry.allowed_looters.clear();

    let mut loot = CreatureLoot {
        loot_guid,
        coins: 0,
        unlooted_count: 0,
        loot_type: LOOT_TYPE_CORPSE_LIKE_CPP,
        dungeon_encounter_id: 0,
        loot_method: LOOT_METHOD_GROUP_LIKE_CPP,
        loot_master: ObjectGuid::EMPTY,
        round_robin_player: ObjectGuid::EMPTY,
        player_ffa_items: Vec::new(),
        players_looting: Vec::new(),
        allowed_looters: Vec::new(),
        items: vec![ffa_entry],
        looted_by_player: false,
    };

    mark_loot_allowed_for_player_like_cpp(&mut loot, player_guid);
    mark_loot_allowed_for_player_like_cpp(&mut loot, other_guid);
    assert_eq!(loot.unlooted_count, 2);

    let player_items = represented_loot_response_items_like_cpp(&loot, player_guid);
    let other_items = represented_loot_response_items_like_cpp(&loot, other_guid);
    assert_eq!(player_items.len(), 1);
    assert_eq!(other_items.len(), 1);
    assert_eq!(player_items[0].ui_type, LOOT_SLOT_TYPE_ALLOW_LOOT_LIKE_CPP);
    assert_eq!(other_items[0].ui_type, LOOT_SLOT_TYPE_ALLOW_LOOT_LIKE_CPP);

    mark_loot_item_looted_for_player_like_cpp(&mut loot, 0, player_guid);
    assert_eq!(loot.unlooted_count, 1);

    let player_ffa = loot
        .player_ffa_items
        .iter()
        .find(|(player, _)| *player == player_guid)
        .and_then(|(_, items)| items.iter().find(|item| item.loot_list_id == 0))
        .unwrap();
    let other_ffa = loot
        .player_ffa_items
        .iter()
        .find(|(player, _)| *player == other_guid)
        .and_then(|(_, items)| items.iter().find(|item| item.loot_list_id == 0))
        .unwrap();

    assert!(player_ffa.is_looted);
    assert!(!other_ffa.is_looted);
    assert!(represented_loot_response_items_like_cpp(&loot, player_guid).is_empty());
    assert_eq!(
        represented_loot_response_items_like_cpp(&loot, other_guid).len(),
        1
    );
}

#[test]
fn loot_item_random_context_runtime_fields_match_entry() {
    let item_guid = ObjectGuid::create_item(1, 902);
    let owner_guid = ObjectGuid::create_player(1, 42);
    let mut item = Item::new(0);
    item.initialize_created_state(ItemCreateInfo {
        guid: item_guid,
        item_id: 25,
        context: loot_item_context(2),
        owner: Some(owner_guid),
        max_durability: 0,
        expiration: 0,
        spell_charges: [0; MAX_ITEM_SPELLS],
    });
    item.set_random_properties_id(-77);
    item.set_property_seed(456);

    let data = item.data();
    assert_eq!(data.random_properties_id, -77);
    assert_eq!(data.property_seed, 456);
    assert_eq!(u8::try_from(data.context).unwrap_or(0), 2);
}

#[test]
fn represented_loot_type_for_client_matches_cpp_aliases() {
    assert_eq!(
        loot_type_for_client_like_cpp(LOOT_TYPE_NONE_LIKE_CPP),
        LOOT_TYPE_NONE_LIKE_CPP
    );
    assert_eq!(
        loot_type_for_client_like_cpp(LOOT_TYPE_CORPSE_LIKE_CPP),
        LOOT_TYPE_CORPSE_LIKE_CPP
    );
    assert_eq!(
        loot_type_for_client_like_cpp(LOOT_TYPE_ITEM_LIKE_CPP),
        LOOT_TYPE_ITEM_LIKE_CPP
    );
    assert_eq!(
        loot_type_for_client_like_cpp(LOOT_TYPE_GATHERING_NODE_LIKE_CPP),
        LOOT_TYPE_GATHERING_NODE_LIKE_CPP
    );
    assert_eq!(
        loot_type_for_client_like_cpp(LOOT_TYPE_CHEST_LIKE_CPP),
        LOOT_TYPE_CHEST_LIKE_CPP
    );
    assert_eq!(
        loot_type_for_client_like_cpp(LOOT_TYPE_CORPSE_PERSONAL_LIKE_CPP),
        LOOT_TYPE_CORPSE_PERSONAL_LIKE_CPP
    );
    assert_eq!(
        loot_type_for_client_like_cpp(LOOT_TYPE_PROSPECTING_LIKE_CPP),
        LOOT_TYPE_DISENCHANTING_LIKE_CPP
    );
    assert_eq!(
        loot_type_for_client_like_cpp(LOOT_TYPE_MILLING_LIKE_CPP),
        LOOT_TYPE_DISENCHANTING_LIKE_CPP
    );
    assert_eq!(
        loot_type_for_client_like_cpp(LOOT_TYPE_INSIGNIA_LIKE_CPP),
        LOOT_TYPE_SKINNING_LIKE_CPP
    );
    assert_eq!(
        loot_type_for_client_like_cpp(LOOT_TYPE_FISHINGHOLE_LIKE_CPP),
        LOOT_TYPE_FISHING_LIKE_CPP
    );
    assert_eq!(
        loot_type_for_client_like_cpp(LOOT_TYPE_FISHING_JUNK_LIKE_CPP),
        LOOT_TYPE_FISHING_LIKE_CPP
    );
}

#[test]
fn represented_start_loot_roll_carries_cpp_dungeon_encounter_id() {
    let player_guid = ObjectGuid::create_player(1, 42);
    let loot_obj = ObjectGuid::create_world_object(HighGuid::LootObject, 0, 1, 0, 0, 1, 900);
    let entry = represented_loot_entry(0, 25, player_guid);

    let packet = start_loot_roll_packet_like_cpp(
        loot_obj,
        571,
        LOOT_METHOD_GROUP_LIKE_CPP,
        &entry,
        ROLL_ALL_TYPE_NO_DISENCHANT_LIKE_CPP,
        615,
    );

    assert_eq!(packet.dungeon_encounter_id, 615);
}
