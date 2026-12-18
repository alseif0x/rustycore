// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Multi-recipient end-to-end integration tests for `CreatureTextMgr`,
//! `CreatureAI::Talk`, and SmartAI `SMART_ACTION_TALK` lifecycle hooks (#27).

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ChatMsg, ServerOpcodes, Team};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    BroadcastTextEntry, BroadcastTextStore, CreatureTextEntryLikeCpp, CreatureTextRangeLikeCpp,
    CreatureTextStoreLikeCpp, SmartTalkBindingLikeCpp, SmartTalkCatalogLikeCpp,
    SmartTalkTriggerKindLikeCpp, SoundKitPlayTypeLikeCpp,
};
use wow_entities::{Creature, MapObjectRecord, Player};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::{
    CreatureLifecycleTalkEventLikeCpp, CreatureTextCatalogsLikeCpp, CreatureTextSendOptionsLikeCpp,
    CreatureTextSpeakerLikeCpp, creature_ai_talk_like_cpp, deliver_creature_text_packets_like_cpp,
    dispatch_canonical_creature_lifecycle_talks_like_cpp, send_creature_chat_like_cpp,
};

struct TestPlayerEndpoint {
    guid: ObjectGuid,
    send_rx: flume::Receiver<Vec<u8>>,
}

#[allow(clippy::too_many_arguments)]
fn register_player(
    manager: &Arc<Mutex<MapManager>>,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    name: &str,
    locale: &str,
    race: u8,
    map_id: u16,
    pos: Position,
    zone_id: u32,
    area_id: u32,
    is_gm: bool,
) -> TestPlayerEndpoint {
    register_player_in_instance(manager, registry, guid, name, locale, race, map_id, 0, pos, zone_id, area_id, is_gm)
}

#[allow(clippy::too_many_arguments)]
fn register_player_in_instance(
    manager: &Arc<Mutex<MapManager>>,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    name: &str,
    locale: &str,
    race: u8,
    map_id: u16,
    instance_id: u32,
    pos: Position,
    zone_id: u32,
    area_id: u32,
    is_gm: bool,
) -> TestPlayerEndpoint {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().world_mut().set_map(u32::from(map_id), instance_id).unwrap();
        player.unit_mut().world_mut().relocate(pos);
        player.unit_mut().world_mut().set_active(true);
        player.unit_mut().set_race(race);
        player.unit_mut().set_class(1);
        player.set_zone_area_like_cpp(zone_id, area_id);
        player.set_game_master_like_cpp(is_gm);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };

    let (send_tx, send_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                race,
                1,
                0,
                2,
                locale,
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: send_tx.clone(),
            realm_send_tx: send_tx,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );
    TestPlayerEndpoint { guid, send_rx }
}

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn decode_chat_pkt_summary(payload: &[u8]) -> (u8, ObjectGuid, ObjectGuid, String, String, String) {
    let mut pkt = WorldPacket::from_bytes(payload);
    let msg_type = pkt.read_uint8().unwrap();
    let _lang = pkt.read_uint32().unwrap();
    let sender_guid = pkt.read_packed_guid().unwrap();
    let _guild = pkt.read_packed_guid().unwrap();
    let _acct = pkt.read_packed_guid().unwrap();
    let target_guid = pkt.read_packed_guid().unwrap();
    let _target_vrealm = pkt.read_uint32().unwrap();
    let _sender_vrealm = pkt.read_uint32().unwrap();
    let _ach = pkt.read_int32().unwrap();
    let _display_time = pkt.read_float().unwrap();
    let _spell_id = pkt.read_int32().unwrap();
    let sender_len = pkt.read_bits(11).unwrap() as usize;
    let target_len = pkt.read_bits(11).unwrap() as usize;
    let prefix_len = pkt.read_bits(5).unwrap() as usize;
    let channel_len = pkt.read_bits(7).unwrap() as usize;
    let text_len = pkt.read_bits(12).unwrap() as usize;
    let _flags = pkt.read_bits(15).unwrap();
    let _hide = pkt.read_bit().unwrap();
    let _fake = pkt.read_bit().unwrap();
    let _unused = pkt.read_bit().unwrap();
    let _has_chan = pkt.read_bit().unwrap();
    pkt.reset_bits();
    let sender_name = pkt.read_string(sender_len).unwrap();
    let target_name = pkt.read_string(target_len).unwrap();
    let _prefix = pkt.read_string(prefix_len).unwrap();
    let _channel = pkt.read_string(channel_len).unwrap();
    let text = pkt.read_string(text_len).unwrap();
    (msg_type, sender_guid, target_guid, sender_name, target_name, text)
}

#[test]
fn creature_text_multi_recipient_localization_ranges_sound_emote_and_whisper() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    // Four recipients across distances, locales, zones, maps, and factions:
    // p1: enUS Alliance, near (10yd), zone 12, area 100
    // p2: esES Alliance, near (15yd), zone 12, area 100
    // p3: enUS Horde, medium (120yd: out of 25yd Say, inside 300yd Yell), zone 12, area 101
    // p4: enUS Alliance GM, map 1 (different continent)
    let p1 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 101),
        "Aldric",
        "enUS",
        1,
        0,
        Position::new(10.0, 0.0, 0.0, 0.0),
        12,
        100,
        false,
    );
    let p2 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 102),
        "Elena",
        "esES",
        1,
        0,
        Position::new(15.0, 0.0, 0.0, 0.0),
        12,
        100,
        false,
    );
    let p3 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 103),
        "Thrallian",
        "enUS",
        2,
        0,
        Position::new(120.0, 0.0, 0.0, 0.0),
        12,
        101,
        false,
    );
    let p4 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 104),
        "GameMaster",
        "enUS",
        1,
        1,
        Position::new(500.0, 500.0, 0.0, 0.0),
        99,
        999,
        true,
    );

    let bct = Arc::new(BroadcastTextStore::from_entries([BroadcastTextEntry {
        id: 7001,
        text: "Defias male battle cry!".into(),
        text1: "Defias female battle cry!".into(),
        language_id: 0,
        condition_id: 0,
        emotes_id: 0,
        flags: 0,
        chat_bubble_duration_ms: 0,
        voice_over_priority_id: 0,
        sound_kit_id: [3001, 3002],
        emote_id: [0; 3],
        emote_delay: [0; 3],
    }]));

    let texts = Arc::new(CreatureTextStoreLikeCpp::from_rows_like_cpp(
        [
            // Group 0: Say (25yd) with esES locale, emote 15 (ROAR), and sound 4001.
            CreatureTextEntryLikeCpp {
                creature_id: 469,
                group_id: 0,
                id: 0,
                text: "Stand back!".into(),
                chat_type: ChatMsg::MonsterSay,
                language: 0,
                probability: 100.0,
                emote: 15,
                duration: 2000,
                sound: 4001,
                sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
                broadcast_text_id: 0,
                text_range: CreatureTextRangeLikeCpp::Normal,
            },
            // Group 1: Yell (300yd) backed by BroadcastText 7001 (female -> text1 & sound 3002).
            CreatureTextEntryLikeCpp {
                creature_id: 469,
                group_id: 1,
                id: 0,
                text: "Fallback yell".into(),
                chat_type: ChatMsg::MonsterYell,
                language: 0,
                probability: 100.0,
                emote: 0,
                duration: 3000,
                sound: 0,
                sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
                broadcast_text_id: 7001,
                text_range: CreatureTextRangeLikeCpp::Normal,
            },
            // Group 2: RaidBossWhisper with ObjectSound to whisper_target only.
            CreatureTextEntryLikeCpp {
                creature_id: 469,
                group_id: 2,
                id: 0,
                text: "You are next, hero!".into(),
                chat_type: ChatMsg::RaidBossWhisper,
                language: 0,
                probability: 100.0,
                emote: 0,
                duration: 0,
                sound: 5005,
                sound_play_type: SoundKitPlayTypeLikeCpp::ObjectSound,
                broadcast_text_id: 0,
                text_range: CreatureTextRangeLikeCpp::Normal,
            },
            // Group 3: World broadcast.
            CreatureTextEntryLikeCpp {
                creature_id: 469,
                group_id: 3,
                id: 0,
                text: "The skies darken across Azeroth!".into(),
                chat_type: ChatMsg::RaidBossEmote,
                language: 0,
                probability: 100.0,
                emote: 0,
                duration: 0,
                sound: 0,
                sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
                broadcast_text_id: 0,
                text_range: CreatureTextRangeLikeCpp::World,
            },
        ],
        [(469, 0, 0, "esES".into(), "¡Atrás!".into())],
        Some(&bct),
        None,
    ));

    let catalogs = CreatureTextCatalogsLikeCpp {
        texts,
        smart_talks: Arc::new(SmartTalkCatalogLikeCpp::default()),
        broadcast_texts: Some(bct),
        ..CreatureTextCatalogsLikeCpp::default()
    };

    let creature_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 469, 1);
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(creature_guid);
    creature.unit_mut().world_mut().object_mut().set_entry(469);
    let speaker = CreatureTextSpeakerLikeCpp {
        guid: creature_guid,
        entry: 469,
        name: "Defias Pillager".into(),
        gender: 1, // Female
        map_id: 0,
        instance_id: 0,
        zone_id: 12,
        area_id: 100,
        position: Position::new(0.0, 0.0, 0.0, 0.0),
    };

    let recipients = registry.creature_text_recipients(|_| None);

    // 1. Group 0 (Say 25yd + Emote 15 + PlaySound 4001): p1 (enUS) and p2 (esES) receive
    //    PlaySound -> Emote -> localized Chat; p3 (120yd) does NOT receive Say chat/sound.
    let out0 = creature_ai_talk_like_cpp(&mut creature, &speaker, 0, None, &catalogs, &recipients);
    assert_eq!(out0.duration_ms, 2000);
    deliver_creature_text_packets_like_cpp(&out0.deliveries, &registry);

    let p1_pkts = drain_packets(&p1.send_rx);
    assert_eq!(p1_pkts.len(), 3);
    assert_eq!(p1_pkts[0].0, ServerOpcodes::PlaySound as u16);
    assert_eq!(p1_pkts[1].0, ServerOpcodes::Emote as u16);
    assert_eq!(p1_pkts[2].0, ServerOpcodes::Chat as u16);
    assert_eq!(decode_chat_pkt_summary(&p1_pkts[2].1).5, "Stand back!");

    let p2_pkts = drain_packets(&p2.send_rx);
    assert_eq!(p2_pkts.len(), 3);
    assert_eq!(p2_pkts[0].0, ServerOpcodes::PlaySound as u16);
    assert_eq!(p2_pkts[1].0, ServerOpcodes::Emote as u16);
    assert_eq!(p2_pkts[2].0, ServerOpcodes::Chat as u16);
    assert_eq!(decode_chat_pkt_summary(&p2_pkts[2].1).5, "¡Atrás!");

    let p3_pkts = drain_packets(&p3.send_rx);
    assert!(
        !p3_pkts.iter().any(|(op, _)| *op == ServerOpcodes::Chat as u16),
        "p3 at 120yd must not receive 25yd MonsterSay"
    );
    assert!(drain_packets(&p4.send_rx).is_empty());

    // 2. Group 1 (Yell 300yd + BroadcastText 7001 Female): p1, p2, AND p3 all receive
    //    female sound 3002 and female BroadcastText text1!
    let out1 = creature_ai_talk_like_cpp(&mut creature, &speaker, 1, None, &catalogs, &recipients);
    deliver_creature_text_packets_like_cpp(&out1.deliveries, &registry);
    for ep in [&p1, &p2, &p3] {
        let pkts = drain_packets(&ep.send_rx);
        assert_eq!(pkts.len(), 2);
        assert_eq!(pkts[0].0, ServerOpcodes::PlaySound as u16);
        let mut ps = WorldPacket::from_bytes(&pkts[0].1);
        assert_eq!(ps.read_int32().unwrap(), 3002);
        assert_eq!(pkts[1].0, ServerOpcodes::Chat as u16);
        let (msg_type, _, _, _, _, text) = decode_chat_pkt_summary(&pkts[1].1);
        assert_eq!(msg_type, ChatMsg::MonsterYell as u8);
        assert_eq!(text, "Defias female battle cry!");
    }
    assert!(drain_packets(&p4.send_rx).is_empty());

    // 3. Group 2 (RaidBossWhisper + PlayObjectSound): ONLY p2 receives it, with p2 as target!
    let out2 = creature_ai_talk_like_cpp(
        &mut creature,
        &speaker,
        2,
        Some(p2.guid),
        &catalogs,
        &recipients,
    );
    deliver_creature_text_packets_like_cpp(&out2.deliveries, &registry);
    assert!(drain_packets(&p1.send_rx).is_empty());
    assert!(drain_packets(&p3.send_rx).is_empty());
    let p2_whisper = drain_packets(&p2.send_rx);
    assert_eq!(p2_whisper.len(), 2);
    assert_eq!(p2_whisper[0].0, ServerOpcodes::PlayObjectSound as u16);
    assert_eq!(p2_whisper[1].0, ServerOpcodes::Chat as u16);
    let (w_type, _, target_guid, _, target_name, w_text) =
        decode_chat_pkt_summary(&p2_whisper[1].1);
    assert_eq!(w_type, ChatMsg::RaidBossWhisper as u8);
    assert_eq!(target_guid, p2.guid);
    assert_eq!(target_name, "Elena");
    assert_eq!(w_text, "You are next, hero!");

    // 4. Group 3 (World range with Alliance filter): p1, p2, p4 receive it; Horde p3 does NOT!
    let out3 = send_creature_chat_like_cpp(
        &mut creature,
        &speaker,
        3,
        CreatureTextSendOptionsLikeCpp {
            team: Team::Alliance,
            ..CreatureTextSendOptionsLikeCpp::default()
        },
        &catalogs,
        &recipients,
    );
    deliver_creature_text_packets_like_cpp(&out3.deliveries, &registry);
    assert_eq!(drain_packets(&p1.send_rx).len(), 1);
    assert_eq!(drain_packets(&p2.send_rx).len(), 1);
    assert!(drain_packets(&p3.send_rx).is_empty());
    assert_eq!(drain_packets(&p4.send_rx).len(), 1);
}

#[test]
fn smart_ai_talk_hooks_fire_on_spawn_aggro_evade_death_without_duplicate_evade() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let p1 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 201),
        "Tank",
        "enUS",
        1,
        0,
        Position::new(5.0, 0.0, 0.0, 0.0),
        12,
        100,
        false,
    );
    let p2 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 202),
        "Healer",
        "enUS",
        1,
        0,
        Position::new(8.0, 0.0, 0.0, 0.0),
        12,
        100,
        false,
    );

    let creature_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 448, 1);
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);
        let mut npc = Creature::new(false);
        npc.unit_mut().world_mut().object_mut().create(creature_guid);
        npc.unit_mut().world_mut().object_mut().set_entry(448);
        npc.unit_mut().world_mut().set_map(0, 0).unwrap();
        npc.unit_mut()
            .world_mut()
            .relocate(Position::new(0.0, 0.0, 0.0, 0.0));
        npc.unit_mut().world_mut().object_mut().add_to_world();
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(npc).unwrap())
            .unwrap();
    }

    let texts = Arc::new(CreatureTextStoreLikeCpp::from_rows_like_cpp(
        [
            CreatureTextEntryLikeCpp {
                creature_id: 448,
                group_id: 0,
                id: 0,
                text: "Hogger arrives!".into(),
                chat_type: ChatMsg::MonsterYell,
                language: 0,
                probability: 100.0,
                emote: 0,
                duration: 0,
                sound: 0,
                sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
                broadcast_text_id: 0,
                text_range: CreatureTextRangeLikeCpp::Normal,
            },
            CreatureTextEntryLikeCpp {
                creature_id: 448,
                group_id: 1,
                id: 0,
                text: "Grrr! Fresh meat!".into(),
                chat_type: ChatMsg::MonsterYell,
                language: 0,
                probability: 100.0,
                emote: 15,
                duration: 0,
                sound: 0,
                sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
                broadcast_text_id: 0,
                text_range: CreatureTextRangeLikeCpp::Normal,
            },
            CreatureTextEntryLikeCpp {
                creature_id: 448,
                group_id: 2,
                id: 0,
                text: "Run away, little ones!".into(),
                chat_type: ChatMsg::MonsterSay,
                language: 0,
                probability: 100.0,
                emote: 0,
                duration: 0,
                sound: 0,
                sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
                broadcast_text_id: 0,
                text_range: CreatureTextRangeLikeCpp::Normal,
            },
            CreatureTextEntryLikeCpp {
                creature_id: 448,
                group_id: 3,
                id: 0,
                text: "No... Hogger falls...".into(),
                chat_type: ChatMsg::MonsterYell,
                language: 0,
                probability: 100.0,
                emote: 0,
                duration: 0,
                sound: 0,
                sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
                broadcast_text_id: 0,
                text_range: CreatureTextRangeLikeCpp::Normal,
            },
        ],
        [],
        None,
        None,
    ));

    let smart_talks = Arc::new(SmartTalkCatalogLikeCpp::from_bindings_like_cpp([
        SmartTalkBindingLikeCpp {
            entry_or_guid: 448,
            trigger: SmartTalkTriggerKindLikeCpp::Spawn,
            text_group: 0,
            event_chance: 100,
            use_talk_target: false,
            event_flags: 0,
        },
        SmartTalkBindingLikeCpp {
            entry_or_guid: 448,
            trigger: SmartTalkTriggerKindLikeCpp::Aggro,
            text_group: 1,
            event_chance: 100,
            use_talk_target: false,
            event_flags: 0,
        },
        SmartTalkBindingLikeCpp {
            entry_or_guid: 448,
            trigger: SmartTalkTriggerKindLikeCpp::Evade,
            text_group: 2,
            event_chance: 100,
            use_talk_target: false,
            event_flags: 0,
        },
        SmartTalkBindingLikeCpp {
            entry_or_guid: 448,
            trigger: SmartTalkTriggerKindLikeCpp::Death,
            text_group: 3,
            event_chance: 100,
            use_talk_target: false,
            event_flags: 0,
        },
    ]));

    let catalogs = CreatureTextCatalogsLikeCpp {
        texts,
        smart_talks,
        ..CreatureTextCatalogsLikeCpp::default()
    };
    let mut names = HashMap::new();
    names.insert(448, "Hogger".into());

    let fire = |trigger: SmartTalkTriggerKindLikeCpp| {
        dispatch_canonical_creature_lifecycle_talks_like_cpp(
            &[CreatureLifecycleTalkEventLikeCpp {
                map_id: 0,
                instance_id: 0,
                creature_guid,
                trigger,
                invoker_guid: Some(p1.guid),
            }],
            &catalogs,
            &manager,
            &registry,
            |_| None,
            Some(&names),
        )
    };

    // Spawn fires once to BOTH p1 and p2; second Spawn tick is deduplicated.
    assert_eq!(fire(SmartTalkTriggerKindLikeCpp::Spawn), 2);
    assert_eq!(
        decode_chat_pkt_summary(&drain_packets(&p1.send_rx)[0].1).5,
        "Hogger arrives!"
    );
    assert_eq!(
        decode_chat_pkt_summary(&drain_packets(&p2.send_rx)[0].1).5,
        "Hogger arrives!"
    );
    assert_eq!(fire(SmartTalkTriggerKindLikeCpp::Spawn), 0);

    // Aggro fires once (Emote + Chat = 2 packets * 2 players = 4); duplicate Aggro is skipped.
    assert_eq!(fire(SmartTalkTriggerKindLikeCpp::Aggro), 4);
    assert_eq!(drain_packets(&p1.send_rx).len(), 2);
    assert_eq!(drain_packets(&p2.send_rx).len(), 2);
    assert_eq!(fire(SmartTalkTriggerKindLikeCpp::Aggro), 0);

    // Evade fires ONCE; repeated evade/reset ticks do NOT speak twice!
    assert_eq!(fire(SmartTalkTriggerKindLikeCpp::Evade), 2);
    assert_eq!(
        decode_chat_pkt_summary(&drain_packets(&p1.send_rx)[0].1).5,
        "Run away, little ones!"
    );
    assert_eq!(drain_packets(&p2.send_rx).len(), 1);
    assert_eq!(fire(SmartTalkTriggerKindLikeCpp::Evade), 0);
    assert_eq!(fire(SmartTalkTriggerKindLikeCpp::Evade), 0);

    // Re-engaging after evade re-arms both Aggro and Evade!
    assert_eq!(fire(SmartTalkTriggerKindLikeCpp::Aggro), 4);
    drain_packets(&p1.send_rx);
    drain_packets(&p2.send_rx);

    // Death fires once; duplicate Death tick is skipped; subsequent Spawn re-arms.
    assert_eq!(fire(SmartTalkTriggerKindLikeCpp::Death), 2);
    assert_eq!(
        decode_chat_pkt_summary(&drain_packets(&p1.send_rx)[0].1).5,
        "No... Hogger falls..."
    );
    drain_packets(&p2.send_rx);
    assert_eq!(fire(SmartTalkTriggerKindLikeCpp::Death), 0);
    assert_eq!(fire(SmartTalkTriggerKindLikeCpp::Spawn), 2);
}

#[test]
fn timed_criteria_hook_delivers_start_update_and_expired_deleted_packets() {
    use wow_world::session::{
        SmartScriptTickSummaryLikeCpp, boss_encounter_post_lifecycle_hook_like_cpp,
    };
    use wow_world_core::session::{
        CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTypeLikeCpp,
    };
    use wow_world_creature::SmartScriptTriggeredGameEventLikeCpp;
    use wow_world_instances::{
        CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP, instance_script_clear_like_cpp,
    };

    let (map_id, instance_id) = (533_u16, 44_444_u32);
    instance_script_clear_like_cpp(map_id, instance_id);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p1 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 301),
        "Runner",
        "enUS",
        1,
        map_id,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );

    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 9_101,
        criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        asset: 1_118,
        start_event: CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP,
        start_asset: 30_001,
        start_timer_secs: 5,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: true,
    });
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));
    let hook = boss_encounter_post_lifecycle_hook_like_cpp();
    let snapshot = || registry.creature_text_recipients(|_| None);

    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id,
            event_id: 30_001,
            source_guid: Some(p1.guid),
            target_guid: None,
        });
    let mut dirty = Vec::new();
    let start_deliv = hook(&catalogs, &manager, &snapshot, None, 0, Some(&smart), &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&start_deliv, &registry), 1);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].0, ServerOpcodes::CriteriaUpdate as u16);

    let exp_deliv = hook(&catalogs, &manager, &snapshot, None, 5_000, None, &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&exp_deliv, &registry), 1);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].0, ServerOpcodes::CriteriaDeleted as u16);
    assert_eq!(pkts[0].1, 9_101_u32.to_le_bytes());

    instance_script_clear_like_cpp(map_id, instance_id);
}

#[test]
fn smart_phase_id_and_group_deliver_phase_shift_change_only_to_mutated_player() {
    use wow_ai::{
        SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
        SmartTargetType,
    };
    use wow_data::phase::PHASE_ENTRY_FLAG_PERSONAL;
    use wow_data::{PhaseEntry, PhaseGroupStore, PhaseStore, PhaseXPhaseGroupEntry};
    use wow_world_core::session::mailbox::CreatureAttackStartLikeCppCommand;
    use wow_world_creature::{
        AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
        CreatureExecutionOwnerLikeCpp, run_admitted_creature_smart_scripts_like_cpp,
    };

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p1 = register_player(
        &manager, &registry, ObjectGuid::create_player(1, 8901), "Phased", "enUS", 1, 0,
        Position::new(0.0, 0.0, 0.0, 0.0), 0, 0, false,
    );
    let p2 = register_player(
        &manager, &registry, ObjectGuid::create_player(1, 8902), "Bystander", "enUS", 1, 0,
        Position::new(2.0, 0.0, 0.0, 0.0), 0, 0, false,
    );
    let c1_guid = ObjectGuid::create_creature_like_cpp(0, 0, 98_901, 98_901);
    let c2_guid = ObjectGuid::create_creature_like_cpp(0, 0, 98_902, 98_902);
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);
        for (guid, entry, spawn_id) in [(c1_guid, 98_901, 98_901), (c2_guid, 98_902, 98_902)] {
            let mut c = Creature::new(false);
            c.unit_mut().world_mut().object_mut().create(guid);
            c.unit_mut().world_mut().object_mut().set_entry(entry);
            c.unit_mut().world_mut().set_map(0, 0).unwrap();
            c.unit_mut().world_mut().relocate(Position::new(1.0, 0.0, 0.0, 0.0));
            c.set_spawn_id(spawn_id);
            map.map_mut().add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap()).unwrap();
        }
    }
    let row = |entry: i64, id: u32, act: SmartActionType, p0: u32, tgt: SmartTargetType| SmartScriptHolder {
        entry_or_guid: entry, source_type: SmartScriptType::Creature, event_id: id, link: 0,
        difficulties: Vec::new(), event_type: SmartEventType::Aggro as u8, event_phase_mask: 0,
        event_chance: 100, event_flags: 0, event_params: [0; 5], event_param_string: String::new(),
        action_type: act as u8, action_params: [p0, 1, 0, 0, 0, 0, 0],
        target_type: tgt as u8, target_params: [0; 4],
        target_x: 0.0, target_y: 0.0, target_z: 0.0, target_o: 0.0,
    };
    let scripts = Arc::new(SmartScriptStore::from_rows(vec![
        row(98_901, 1, SmartActionType::SetIngamePhaseId, 180, SmartTargetType::ActionInvoker),
        row(98_901, 2, SmartActionType::SetIngamePhaseId, 180, SmartTargetType::ActionInvoker),
        row(98_901, 3, SmartActionType::SetIngamePhaseGroup, 55, SmartTargetType::Self_),
        row(98_902, 1, SmartActionType::SetIngamePhaseGroup, 55, SmartTargetType::ActionInvoker),
        row(98_902, 2, SmartActionType::SetIngamePhaseGroup, 55, SmartTargetType::ActionInvoker),
    ]));
    let phase_store = Arc::new(PhaseStore::from_entries([
        PhaseEntry { id: 180, flags: PHASE_ENTRY_FLAG_PERSONAL },
        PhaseEntry { id: 181, flags: 0 },
    ]));
    let group_store = Arc::new(PhaseGroupStore::from_entries(
        &phase_store,
        [PhaseXPhaseGroupEntry { id: 1, phase_id: 181, phase_group_id: 55 }],
    ));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(scripts)
        .with_phase_stores_like_cpp(phase_store, group_store);
    let aggro = |caster: ObjectGuid, victim: ObjectGuid| {
        let out = AdmittedCreatureCombatPhasesOutcomeLikeCpp {
            admission: CreatureExecutionAdmissionLikeCpp::Admitted,
            owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
            clock_advanced_ms: 0,
            admitted_diff_ms: 0,
            admitted_creatures: vec![(0, 0, caster)],
            player_melee: Default::default(),
            lifecycle: Default::default(),
            movement: Default::default(),
            aggro: Default::default(),
            aggro_committed_starts: vec![CreatureAttackStartLikeCppCommand {
                attacker_guid: caster, victim_guid: victim, previous_victim_guid: None,
                map_id: 0, instance_id: 0, packet_already_broadcast: false,
            }],
            aggro_committed_stops: Vec::new(),
            spell_phase_executed: false,
            spell: Default::default(),
            melee: Default::default(),
        };
        run_admitted_creature_smart_scripts_like_cpp(&out, &catalogs, &manager, &registry, |_| None, None)
    };

    // c1: SetIngamePhaseId(180) + duplicate + creature-targeted SetIngamePhaseGroup(55) -> 1 pkt to p1, 0 to p2.
    aggro(c1_guid, p1.guid);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].0, ServerOpcodes::PhaseShiftChange as u16);
    assert!(drain_packets(&p2.send_rx).is_empty());

    // c2: SetIngamePhaseGroup(55) + duplicate -> 1 pkt to p1, 0 to p2.
    aggro(c2_guid, p1.guid);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].0, ServerOpcodes::PhaseShiftChange as u16);
    assert!(drain_packets(&p2.send_rx).is_empty());
}

#[test]
fn defeat_dungeon_encounter_awards_criteria_and_achievement_packets() {
    use wow_world::session::{
        SmartScriptTickSummaryLikeCpp, boss_encounter_post_lifecycle_hook_like_cpp,
    };
    use wow_world_core::session::{
        CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp,
        CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp,
    };
    use wow_world_creature::SmartScriptInstanceDataEventLikeCpp;
    use wow_world_instances::{
        InstanceScriptStateLikeCpp, drain_pending_completed_dungeon_encounters_like_cpp,
        instance_script_clear_like_cpp, instance_script_get_guid_data_like_cpp,
        instance_script_register_like_cpp, push_pending_completed_dungeon_encounter_like_cpp,
    };

    let (map_id, inst_a, inst_b) = (533_u16, 55_555_u32, 55_556_u32);
    instance_script_clear_like_cpp(map_id, inst_a);
    let _ = drain_pending_completed_dungeon_encounters_like_cpp();
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p1 = register_player_in_instance(
        &manager, &registry, ObjectGuid::create_player(1, 9001), "Raider", "enUS", 1,
        map_id, inst_a, Position::new(0.0, 0.0, 0.0, 0.0), 0, 0, false,
    );
    let p_other = register_player_in_instance(
        &manager, &registry, ObjectGuid::create_player(1, 9002), "OtherInst", "enUS", 1,
        map_id, inst_b, Position::new(0.0, 0.0, 0.0, 0.0), 0, 0, false,
    );
    let mut script = InstanceScriptStateLikeCpp::new_like_cpp(map_id, inst_a, [b'N', b'X'], 1);
    script.bosses[0].dungeon_encounter_id = Some(1_118);
    instance_script_register_like_cpp(script);

    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    for (id, asset) in [(9_201, 1_118), (9_202, 1_119)] {
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id, criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter, asset,
            start_event: 0, start_asset: 0, start_timer_secs: 0,
            fail_event: 0, fail_asset: 0, reset_on_start: false,
        });
    }
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 9_203, criteria_type: CriteriaTypeLikeCpp::PlayerTriggerGameEvent, asset: 40_001,
        start_event: 0, start_asset: 0, start_timer_secs: 0,
        fail_event: 0, fail_asset: 0, reset_on_start: false,
    });
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 9_204, criteria_type: CriteriaTypeLikeCpp::PlayerTriggerGameEvent, asset: 0,
        start_event: 0, start_asset: 0, start_timer_secs: 0,
        fail_event: 0, fail_asset: 0, reset_on_start: false,
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 9_301, parent_id: 0, criteria_id: Some(9_201),
        operator: CriteriaTreeOperatorLikeCpp::Complete, amount: 1, flags: 0,
        achievement_id: Some(578),
    });
    let mut catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));
    catalogs.virtual_realm = 42;
    let hook = boss_encounter_post_lifecycle_hook_like_cpp();
    let snapshot = || registry.creature_text_recipients(|_| None);

    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart.instance_data_events.push(SmartScriptInstanceDataEventLikeCpp {
        map_id, instance_id: inst_a, field: 0, data: 3, is_boss_state: true, guid: None,
    });
    smart.instance_data_events.push(SmartScriptInstanceDataEventLikeCpp {
        map_id, instance_id: inst_a, field: 9, data: 0, is_boss_state: false, guid: Some(p1.guid),
    });
    let mut dirty = Vec::new();
    let deliv = hook(&catalogs, &manager, &snapshot, None, 0, Some(&smart), &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&deliv, &registry), 3);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(
        pkts.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![
            ServerOpcodes::CriteriaUpdate as u16,
            ServerOpcodes::AchievementEarned as u16,
            ServerOpcodes::BossKill as u16,
        ]
    );
    assert_eq!(pkts[2].1, 1_118_u32.to_le_bytes());
    assert!(drain_packets(&p_other.send_rx).is_empty());
    assert_eq!(instance_script_get_guid_data_like_cpp(map_id, inst_a, 9), Some(p1.guid));

    // Duplicate Done produces no additional packets.
    assert!(hook(&catalogs, &manager, &snapshot, None, 0, Some(&smart), &mut dirty).is_empty());

    // Pending completed encounter queue drains and awards criteria 9_202 + BossKill to inst_a only.
    push_pending_completed_dungeon_encounter_like_cpp(map_id, inst_a, 1_119);
    let deliv2 = hook(&catalogs, &manager, &snapshot, None, 0, None, &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&deliv2, &registry), 2);
    let pkts2 = drain_packets(&p1.send_rx);
    assert_eq!(
        pkts2.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![ServerOpcodes::CriteriaUpdate as u16, ServerOpcodes::BossKill as u16]
    );
    assert_eq!(pkts2[1].1, 1_119_u32.to_le_bytes());
    assert!(drain_packets(&p_other.send_rx).is_empty());

    // BossKill still fires when criteria_tree_catalog is None.
    push_pending_completed_dungeon_encounter_like_cpp(map_id, inst_a, 1_120);
    let no_cat = CreatureTextCatalogsLikeCpp::default();
    let deliv3 = hook(&no_cat, &manager, &snapshot, None, 0, None, &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&deliv3, &registry), 1);
    let pkts3 = drain_packets(&p1.send_rx);
    assert_eq!(pkts3[0], (ServerOpcodes::BossKill as u16, 1_120_u32.to_le_bytes().to_vec()));

    // PlayerTriggerGameEvent (73) matches exact non-zero event_id (not wildcard 9_204).
    let mut ev_smart = SmartScriptTickSummaryLikeCpp::default();
    ev_smart.triggered_game_events.push(wow_world_creature::SmartScriptTriggeredGameEventLikeCpp {
        map_id, instance_id: inst_a, event_id: 40_001, source_guid: Some(p1.guid), target_guid: None,
    });
    let deliv4 = hook(&catalogs, &manager, &snapshot, None, 0, Some(&ev_smart), &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&deliv4, &registry), 1);
    let pkts4 = drain_packets(&p1.send_rx);
    assert_eq!(pkts4[0].0, ServerOpcodes::CriteriaUpdate as u16);
    assert_eq!(&pkts4[0].1[..4], &9_203_u32.to_le_bytes());

    // Boss summon marks (map_id, inst_a) dirty for coalesced visibility refresh.
    let boss_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 16_028, 9300);
    {
        let mut g = manager.lock().unwrap();
        let mut b = Creature::new(false);
        b.unit_mut().world_mut().object_mut().create(boss_guid);
        b.unit_mut().world_mut().set_map(u32::from(map_id), inst_a).unwrap();
        b.unit_mut().set_max_health(100);
        b.unit_mut().set_health(100);
        g.find_map_mut(u32::from(map_id), inst_a).unwrap().map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(b).unwrap()).unwrap();
    }
    wow_world_instances::push_pending_boss_encounter_actions_like_cpp(
        map_id, inst_a, boss_guid,
        vec![wow_world_instances::BossEncounterActionLikeCpp::SummonCreature { entry: 93_999, count: 1 }],
    );
    let _ = hook(&catalogs, &manager, &snapshot, None, 0, None, &mut dirty);
    assert_eq!(dirty, vec![(map_id, inst_a)]);

    instance_script_clear_like_cpp(map_id, inst_a);
}

#[path = "creature_text_reactions/scene_actions.rs"]
mod scene_actions;
