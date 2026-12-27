// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! #1340 regressions: C++ `Player::UpdateVisibleGameobjectsOrSpellClicks`
//! (`Player.cpp:24433-24496`, `UpdateData.cpp:40-63`) combined `SMSG_UPDATE_OBJECT`
//! publication, canonical quest-chest template hydration, exact captured block
//! byte parity against C++ 3.4.3.54261 (`Super Strong Metal Plate` + `Horde Siege Tank`),
//! and negative control when zero visible objects qualify.

use std::sync::{Arc, Mutex};

use wow_constants::{ConditionSourceType, ConditionType, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    Condition, ConditionEntriesByTypeStore, GameObjectTemplateLifecycleRecordLikeCpp,
    GameObjectTemplateLifecycleStoreLikeCpp, NpcSpellClickRowLikeCpp, NpcSpellClickStoreLikeCpp,
    UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP,
};
use wow_entities::{
    Creature, GAMEOBJECT_TYPE_CHEST, GameObject, MAX_GAMEOBJECT_DATA, MapObjectRecord, Player,
};
use wow_loot::{LootStore, LootStoreItem, LootStoreKind, LootStores, LootTemplateRow};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_packet::packets::update::UpdateObject;
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_quest::{
    VisibilityRefreshCxLikeCpp, VisibilityRefreshHostLikeCpp,
    update_visible_gameobjects_or_spell_clicks_like_cpp,
};

struct TestRefreshHost;

impl VisibilityRefreshHostLikeCpp for TestRefreshHost {
    fn visibility_refresh_gameobject_dynamic_flags_like_cpp(
        &self,
        _gameobject_entry: u32,
        state: &wow_world_entities::RepresentedGameObjectUseState,
    ) -> u32 {
        // Post-turn-in state matching C++ capture #1822: path_progress = 0xFFFF, low flags = 0.
        state.dynamic_flags & 0xFFFF_0000
    }

    fn visibility_refresh_unit_npc_flags_update_like_cpp(
        &self,
        guid: ObjectGuid,
        map_id: u16,
        mut packet_update: wow_packet::packets::update::UnitDataValuesDeltaUpdate,
    ) -> UpdateObject {
        // Viewer lacks quest 11652, so viewer-dependent SPELLCLICK bit clears to 0 (matching C++ #1822).
        packet_update.npc_flags[0] &= !(UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32);
        UpdateObject::unit_values_update(guid, map_id, packet_update)
    }
}

fn read_packed_guid(buf: &[u8], off: &mut usize) -> ObjectGuid {
    let lo_mask = buf[*off];
    let hi_mask = buf[*off + 1];
    *off += 2;
    let mut lo = 0u64;
    let mut hi = 0u64;
    for i in 0..8 {
        if (lo_mask & (1 << i)) != 0 {
            lo |= u64::from(buf[*off]) << (8 * i);
            *off += 1;
        }
    }
    for i in 0..8 {
        if (hi_mask & (1 << i)) != 0 {
            hi |= u64::from(buf[*off]) << (8 * i);
            *off += 1;
        }
    }
    ObjectGuid::new(hi as i64, lo as i64)
}

fn build_borean_fixture() -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
    ObjectGuid,
) {
    let (_ptx, prx) = flume::unbounded::<WorldPacket>();
    let (inst_tx, inst_rx) = flume::unbounded::<Vec<u8>>();
    let mut session = WorldSession::new(
        9,
        "TESTBOT2".to_string(),
        0,
        2,
        2,
        54261,
        Vec::new(),
        "enUS".to_string(),
        prx,
        inst_tx,
        build_dispatch_table(),
    );

    let player_guid = ObjectGuid::create_player(1, 22);
    let go_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 187_684, 93);
    let tank_guid = ObjectGuid::create_world_object(HighGuid::Vehicle, 0, 1, 571, 0, 25_334, 46);

    let mut manager = MapManager::default();
    manager.create_map_entry(571, 0, 0, wow_map::ManagedMapKind::World);
    let mut player = Box::new(Player::new(Some(9), false));
    player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(player_guid);
    let player_handle = manager.install_detached_player_like_cpp(player).unwrap();
    manager
        .attach_player_like_cpp(
            player_handle,
            MapKey::new(571, 0),
            Position::new(2815.7, 6718.8, 9.795, 2.42),
        )
        .unwrap();

    // Canonical untouched GameObject 187684 (Super Strong Metal Plate, CHEST, loot 23093)
    // with C++ default dynamic_flags = 0xFFFF_0000 (path_progress = -1).
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(go_guid);
    go.world_mut().object_mut().set_entry(187_684);
    go.world_mut().set_map(571, 0).unwrap();
    go.world_mut()
        .relocate(Position::new(2841.0, 6741.7, 17.1, 0.0));
    go.set_go_type(GAMEOBJECT_TYPE_CHEST as u8);
    go.world_mut()
        .object_mut()
        .replace_all_dynamic_flags(0xFFFF_0000);
    go.world_mut().object_mut().add_to_world();
    manager
        .find_map_mut(571, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();

    // Canonical Horde Siege Tank (25334) with UNIT_NPC_FLAG_SPELLCLICK.
    let mut tank = Creature::new(false);
    tank.unit_mut().world_mut().object_mut().create(tank_guid);
    tank.unit_mut().world_mut().object_mut().set_entry(25_334);
    tank.unit_mut().world_mut().set_map(571, 0).unwrap();
    tank.unit_mut()
        .world_mut()
        .relocate(Position::new(2807.2, 6730.9, 7.8, 0.0));
    tank.set_npc_flags_runtime_like_cpp(UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32);
    tank.unit_mut()
        .set_npc_flags_like_cpp(UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32);
    tank.unit_mut().world_mut().object_mut().add_to_world();
    manager
        .find_map_mut(571, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(tank).unwrap())
        .unwrap();

    session.set_canonical_map_manager(Arc::new(Mutex::new(manager)));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(player_handle);
        core.current_map_id = 571;
        core.client_visible_guids_like_cpp.insert(go_guid);
        core.client_visible_guids_like_cpp.insert(tank_guid);
    }

    // Hydrate gameobject_template (Data1 = 23093) + gameobject_loot_template quest item (34786).
    let mut go_data = [0u32; MAX_GAMEOBJECT_DATA];
    go_data[1] = 23_093;
    let go_templates = GameObjectTemplateLifecycleStoreLikeCpp::from_templates([
        GameObjectTemplateLifecycleRecordLikeCpp {
            entry: 187_684,
            go_type: GAMEOBJECT_TYPE_CHEST,
            display_id: 0,
            name: "Super Strong Metal Plate".to_string(),
            size: 1.0,
            data: go_data,
            content_tuning_id: 0,
            ai_name: String::new(),
            script_name: String::new(),
            string_id: String::new(),
            addon: None,
        },
    ]);
    let mut go_loot = LootStore::for_kind_like_cpp(LootStoreKind::Gameobject);
    go_loot
        .load_rows_like_cpp(
            [LootTemplateRow {
                entry: 23_093,
                item: LootStoreItem {
                    item_id: 34_786,
                    reference: 0,
                    chance: 100.0,
                    needs_quest: true,
                    loot_mode: 1,
                    group_id: 0,
                    min_count: 1,
                    max_count: 1,
                },
            }],
            |_| true,
        )
        .unwrap();
    let mut loot_stores = LootStores::new();
    loot_stores.insert(LootStoreKind::Gameobject, go_loot);

    let spell_click_store = NpcSpellClickStoreLikeCpp::from_rows_like_cpp(
        [NpcSpellClickRowLikeCpp {
            npc_entry: 25_334,
            spell_id: 46_598,
            cast_flags: 0,
            user_type: wow_data::SPELL_CLICK_USER_ANY_LIKE_CPP,
        }],
        |e| e == 25_334,
        |s| s == 46_598,
    );
    let condition_store = ConditionEntriesByTypeStore::from_conditions_like_cpp([Condition {
        source_type: ConditionSourceType::SpellClickEvent,
        source_group: 25_334,
        source_entry: 46_598,
        source_id: 0,
        condition_type: ConditionType::QuestTaken,
        condition_value1: 11_652,
        ..Condition::default()
    }]);

    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.gameobject_template_lifecycle_store_like_cpp = Some(Arc::new(go_templates));
        cat.loot_stores = Some(Arc::new(loot_stores));
        cat.spell_catalogs.npc_spell_click_store = Some(Arc::new(spell_click_store));
        cat.condition_store = Some(Arc::new(condition_store));
    }

    (session, inst_rx, go_guid, tank_guid)
}

#[test]
fn combined_visibility_refresh_matches_cpp_54261_wire_shape_and_block_bytes() {
    let (session, inst_rx, go_guid, tank_guid) = build_borean_fixture();
    let quest_state = wow_world_quest::SessionQuestState::new();
    let world_entities = wow_world_entities::WorldEntitiesState::new_like_cpp();
    let cx = VisibilityRefreshCxLikeCpp {
        access: SessionHubHostLikeCpp::core(&session).visibility_refresh_access_like_cpp(),
        catalogs: SessionHubHostLikeCpp::hub_ref(&session).catalogs,
        quest_state: &quest_state,
        world_entities: &world_entities,
        consumer_test: false,
    };

    let refreshed = update_visible_gameobjects_or_spell_clicks_like_cpp(&TestRefreshHost, &cx);
    assert_eq!(
        refreshed, 2,
        "both canonical quest-loot GO 187684 and conditioned spell-click Vehicle 25334 refresh"
    );

    let frames: Vec<Vec<u8>> = inst_rx.try_iter().collect();
    assert_eq!(
        frames.len(),
        1,
        "#1340: C++ Player::UpdateVisibleGameobjectsOrSpellClicks emits ONE combined SMSG_UPDATE_OBJECT"
    );

    let raw = &frames[0];
    let opcode = u16::from_le_bytes([raw[0], raw[1]]);
    assert_eq!(opcode, ServerOpcodes::UpdateObject as u16);

    let body = &raw[2..];
    let num_updates = u32::from_le_bytes(body[0..4].try_into().unwrap());
    let map_id = u16::from_le_bytes(body[4..6].try_into().unwrap());
    let has_destroy = (body[6] & 1) != 0;
    let data_size = u32::from_le_bytes(body[7..11].try_into().unwrap()) as usize;
    assert_eq!(num_updates, 2);
    assert_eq!(map_id, 571);
    assert!(!has_destroy);
    assert_eq!(body.len(), 11 + data_size);

    let sub = &body[11..];
    let mut off = 0usize;

    // Block 1: GameObject 187684 VALUES block matching C++ #1822 exact payload `01000000500000ffff`.
    assert_eq!(sub[off], 0, "UPDATETYPE_VALUES");
    off += 1;
    assert_eq!(read_packed_guid(sub, &mut off), go_guid);
    let go_sz = u32::from_le_bytes(sub[off..off + 4].try_into().unwrap()) as usize;
    off += 4;
    assert_eq!(
        &sub[off..off + go_sz],
        &[0x01, 0x00, 0x00, 0x00, 0x50, 0x00, 0x00, 0xFF, 0xFF],
        "GameObject DynamicFlags VALUES payload must match C++ 54261 capture #1822 byte-for-byte"
    );
    off += go_sz;

    // Block 2: Vehicle 25334 VALUES block matching C++ #1822 exact payload `20000000080006000000000000`.
    assert_eq!(sub[off], 0, "UPDATETYPE_VALUES");
    off += 1;
    assert_eq!(read_packed_guid(sub, &mut off), tank_guid);
    let unit_sz = u32::from_le_bytes(sub[off..off + 4].try_into().unwrap()) as usize;
    off += 4;
    assert_eq!(
        &sub[off..off + unit_sz],
        &[
            0x20, 0x00, 0x00, 0x00, 0x08, 0x00, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00
        ],
        "Unit NpcFlags[0] VALUES payload must match C++ 54261 capture #1822 byte-for-byte"
    );
    off += unit_sz;
    assert_eq!(off, sub.len(), "no trailing bytes in combined UpdateObject");
}

#[test]
fn combined_visibility_refresh_negative_control_emits_zero_packets_when_nothing_qualifies() {
    let (mut session, inst_rx, _go_guid, _tank_guid) = build_borean_fixture();
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.client_visible_guids_like_cpp.clear();
        // Visible stale GUIDs absent from canonical map must not publish.
        core.client_visible_guids_like_cpp
            .insert(ObjectGuid::create_world_object(
                HighGuid::GameObject,
                0,
                1,
                571,
                0,
                999_999,
                1,
            ));
        core.client_visible_guids_like_cpp
            .insert(ObjectGuid::create_world_object(
                HighGuid::Creature,
                0,
                1,
                571,
                0,
                999_998,
                2,
            ));
    }
    let quest_state = wow_world_quest::SessionQuestState::new();
    let world_entities = wow_world_entities::WorldEntitiesState::new_like_cpp();
    let cx = VisibilityRefreshCxLikeCpp {
        access: SessionHubHostLikeCpp::core(&session).visibility_refresh_access_like_cpp(),
        catalogs: SessionHubHostLikeCpp::hub_ref(&session).catalogs,
        quest_state: &quest_state,
        world_entities: &world_entities,
        consumer_test: false,
    };

    assert_eq!(
        update_visible_gameobjects_or_spell_clicks_like_cpp(&TestRefreshHost, &cx),
        0
    );
    assert!(
        inst_rx.try_recv().is_err(),
        "negative control: zero qualifying objects must emit zero UpdateObject packets"
    );
}

#[test]
fn represented_unit_values_update_filters_spellclick_npc_flags_delta_like_cpp() {
    let (session, _inst_rx, _go_guid, tank_guid) = build_borean_fixture();
    let mut mask = wow_entities::UpdateMask::new(wow_entities::UNIT_DATA_BITS);
    mask.set(113);
    mask.set(114);
    mask.set(115);
    let mut values = wow_entities::UnitDataValues::default();
    values.npc_flags = [
        (UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32) | wow_constants::unit::NPCFlags1::GOSSIP.bits(),
        0xA5A5_0001,
    ];
    let update = wow_entities::UnitValuesUpdate {
        changed_object_type_mask: 1 << wow_entities::TYPEID_UNIT,
        object_data: None,
        unit_data: Some(wow_entities::UnitDataUpdate {
            mask,
            values,
            aura_state: 0,
            aura_state_per_caster: Vec::new(),
        }),
    };
    let packet = wow_world_quest::unit_update_publication::represented_unit_values_update_to_update_object_like_cpp(
        &session, tank_guid, 571, &update,
    )
    .expect("delta packet");
    let wow_packet::packets::update::UpdateBlock::UnitValuesUpdate { data, .. } = &packet.blocks[0]
    else {
        panic!("unit values update block expected");
    };
    assert_eq!(
        data.npc_flags[0],
        wow_constants::unit::NPCFlags1::GOSSIP.bits()
    );
    assert_eq!(data.npc_flags[1], 0xA5A5_0001);
}
