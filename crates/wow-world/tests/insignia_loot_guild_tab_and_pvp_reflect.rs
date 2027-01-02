// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.147 end-to-end integration tests (`L3`/`L4`/`L12`/`L27` / `#48`):
//! 1. `LOOT_INSIGNIA` (`Player::RemovedInsignia`, `Player.cpp:8666-8708`, `Loot.h:125-126`).
//! 2. COMMIT-fenced `SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB (173)` -> `Guild::HandleBuyBankTab`
//!    (`SpellEffects.cpp:5265-5274`, `Guild.cpp:1612-1648`).
//! 3. Player-target `SpellReflect (28/74)` charge consumption + `SMSG_AURA_UPDATE` +
//!    `SMSG_SPELL_MISS_LOG`, `DeflectSpells (287)`, `AoE Avoidance (229)`, creature
//!    `Detaunt (221)`, Critical Block (`253`), and Rage from Damage Dealt (`213`).

#[path = "insignia_loot_guild_tab_and_pvp_reflect/mocks.rs"]
mod mocks;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use mocks::{
    MockGuildPort, build_spell_store, db2_eff, dispatch_handler_entry, drain_opcodes, exec_spell,
    make_session, map_entry, read_player_money, register_player_on_directory, sparse_template,
    spell_miss_reasons,
};
use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::map::{MAP_BATTLEGROUND, MAP_COMMON};
use wow_data::spell::attributes::{
    SPELL_ATTR7_NO_ATTACK_MISS, SPELL_ATTR7_REFLECTION_ONLY_DEFENDS,
};
use wow_data::spell::aura_types::{
    SPELL_AURA_DEFLECT_SPELLS, SPELL_AURA_MOD_AOE_DAMAGE_AVOIDANCE,
    SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN, SPELL_AURA_MOD_DETAUNT, SPELL_AURA_REFLECT_SPELLS,
};
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_SCHOOL_DAMAGE, SPELL_EFFECT_SKIN_PLAYER_CORPSE,
    SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB,
};
use wow_data::{ItemRecord, ItemStatsStore, ItemStore, MapStore};
use wow_entities::{
    AuraApplicationLikeCpp, AuraPersistenceMetadata, CORPSE_DYNFLAG_LOOTABLE, Corpse, CorpseType,
    Creature, MapObjectRecord, Player, RepresentedAuraEffectAmountLikeCpp, ThreatTauntState,
};
use wow_loot::{LootStore, LootStoreItem, LootStoreKind, LootStores, LootTemplateRow};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_packet::packets::loot::{LOOT_TYPE_INSIGNIA_LIKE_CPP, LOOT_TYPE_SKINNING_LIKE_CPP};
use wow_packet::packets::spell::SpellTargetData;
use wow_persistence::GuildPersistenceOutcomeLikeCpp;
use wow_social::guild::{GuildMemberSeed, GuildRegistry};
use wow_world::session::SessionHandlerCatalogsLikeCpp;
use wow_world_application::drain_outer_post_cast_signals_like_cpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_loot_ops::LootSessionHostLikeCpp;
use wow_world_spell::melee_rules::{
    CREATURE_BLOCK_PERCENT_LIKE_CPP, RepresentedMeleeOutcomeLikeCpp,
    melee_outcome_damage_with_block_crit_like_cpp, reward_rage_from_damage_dealt_like_cpp,
};
use wow_world_spell::spell_crit_and_resist::{
    SPELL_MISS_DEFLECT_LIKE_CPP, SPELL_MISS_REFLECT_LIKE_CPP,
};

#[tokio::test]
async fn p2_147_skin_player_corpse_delivers_loot_insignia_gold_av_items_money_and_release() {
    const SPELL_REMOVE_INSIGNIA: i32 = 21_651;
    const ITEM_AV_TROPHY: u32 = 17_422;

    let (spell_store, misc_store) = build_spell_store(vec![(
        SPELL_REMOVE_INSIGNIA,
        1,
        [0; 15],
        db2_eff(
            1,
            SPELL_REMOVE_INSIGNIA,
            SPELL_EFFECT_SKIN_PLAYER_CORPSE,
            0,
            0,
            0,
            1,
        ),
    )]);
    let map_store = Arc::new(MapStore::from_entries(vec![
        map_entry(30, MAP_BATTLEGROUND),
        map_entry(489, MAP_BATTLEGROUND),
    ]));
    let mut creature_loot = LootStore::for_kind_like_cpp(LootStoreKind::Creature);
    creature_loot
        .load_rows_like_cpp(
            [LootTemplateRow {
                entry: 1,
                item: LootStoreItem {
                    item_id: ITEM_AV_TROPHY,
                    reference: 0,
                    chance: 100.0,
                    needs_quest: false,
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
    loot_stores.insert(LootStoreKind::Creature, creature_loot);
    let loot_stores = Arc::new(loot_stores);
    let item_store = Arc::new(ItemStore::from_records([ItemRecord {
        id: ITEM_AV_TROPHY,
        class_id: 15,
        subclass_id: 0,
        material: 0,
        inventory_type: 0,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }]));
    let item_stats = Arc::new(ItemStatsStore::from_sparse_templates([(
        ITEM_AV_TROPHY,
        sparse_template(20),
    )]));

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let looter_guid = ObjectGuid::create_player(1, 147_01);
    let victim_guid = ObjectGuid::create_player(1, 147_02);
    let corpse_guid = ObjectGuid::create_world_object(HighGuid::Corpse, 0, 1, 30, 0, 0, 147_91);
    let (mut session, _stx, send_rx, _rtx, _realm_rx, _) = make_session(
        147_01,
        looter_guid,
        30,
        1,
        1,
        80,
        500,
        Position::new(100.0, 100.0, 10.0, 0.0),
        Arc::clone(&manager),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
        Arc::clone(&map_store),
        Some(Arc::clone(&loot_stores)),
        Some(Arc::clone(&item_stats)),
    );
    session.set_item_store(Arc::clone(&item_store));
    {
        let mut mgr = manager.lock().unwrap();
        let mut victim = Box::new(Player::new(Some(147_02), false));
        victim
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(victim_guid);
        victim.unit_mut().set_level(70);
        victim.unit_mut().set_health(0);
        victim.unit_mut().set_death_state(DeathState::Dead);
        let vh = mgr.install_detached_player_like_cpp(victim).unwrap();
        mgr.attach_player_like_cpp(
            vh,
            MapKey::new(30, 1),
            Position::new(101.0, 100.0, 10.0, 0.0),
        )
        .unwrap();

        let mut corpse = Corpse::new_at(CorpseType::ResurrectablePvp, 100);
        corpse.world_mut().object_mut().create(corpse_guid);
        corpse.world_mut().set_map(30, 1).unwrap();
        corpse
            .world_mut()
            .relocate(Position::new(101.0, 100.0, 10.0, 0.0));
        corpse.set_owner_guid(victim_guid);
        mgr.find_map_mut(30, 1)
            .unwrap()
            .map_mut()
            .add_corpse_to_map_like_cpp(corpse)
            .unwrap();
    }

    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let target_data = SpellTargetData {
        unit: victim_guid,
        ..Default::default()
    };
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_REMOVE_INSIGNIA,
        victim_guid,
        target_data,
    )
    .await;
    drain_outer_post_cast_signals_like_cpp(&mut session).await;

    let pkts = drain_opcodes(&send_rx);
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::LootResponse as u16),
        "SkinPlayerCorpse in AV must deliver SMSG_LOOT_RESPONSE"
    );
    let active_bones = LootSessionHostLikeCpp::loot(&session).active_loot_guid_like_cpp();
    assert!(active_bones.is_corpse());
    let cached = LootSessionHostLikeCpp::loot(&session)
        .cached_loot_for_owner_like_cpp(active_bones)
        .expect("insignia loot cached");
    assert_eq!(cached.loot_type, LOOT_TYPE_INSIGNIA_LIKE_CPP);
    assert_eq!(
        wow_world_loot::loot_type_for_client_like_cpp(cached.loot_type),
        LOOT_TYPE_SKINNING_LIKE_CPP
    );
    assert!(
        (411..=1235).contains(&cached.coins),
        "unexpected lvl-70 insignia gold: {}",
        cached.coins
    );
    assert!(
        cached.items.iter().any(|it| it.item_id == ITEM_AV_TROPHY),
        "Alterac Valley insignia loot must roll PLAYER_CORPSE_LOOT_ENTRY = 1"
    );
    let expected_coins = cached.coins;

    // Loot insignia gold via CMSG_LOOT_MONEY (production-safe durable Corpse branch).
    let mut money_pkt = WorldPacket::new_empty();
    money_pkt.write_bit(false);
    money_pkt.flush_bits();
    let loot_money_entry = dispatch_handler_entry(ClientOpcodes::LootMoney);
    (loot_money_entry.handler)(&mut session, &catalogs, money_pkt).await;

    let after_money_pkts = drain_opcodes(&send_rx);
    assert!(
        after_money_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::LootMoneyNotify as u16),
        "CMSG_LOOT_MONEY on LOOT_INSIGNIA must emit SMSG_LOOT_MONEY_NOTIFY"
    );
    assert_eq!(
        read_player_money(&manager, 30, 1, looter_guid),
        500 + u64::from(expected_coins)
    );

    // Mark remaining item taken & send CMSG_LOOT_RELEASE -> clears CORPSE_DYNFLAG_LOOTABLE.
    if let Some(loot) = LootSessionHostLikeCpp::loot_mut(&mut session)
        .cached_loot_for_owner_mut_like_cpp(active_bones)
    {
        loot.items.clear();
        loot.unlooted_count = 0;
    }
    let mut rel_pkt = WorldPacket::new_empty();
    rel_pkt.write_packed_guid(&active_bones);
    let release_entry = dispatch_handler_entry(ClientOpcodes::LootRelease);
    (release_entry.handler)(&mut session, &catalogs, rel_pkt).await;

    let bones_dyn = manager
        .lock()
        .unwrap()
        .find_map(30, 1)
        .unwrap()
        .map()
        .get_typed_corpse(active_bones)
        .unwrap()
        .data()
        .dynamic_flags;
    assert_eq!(bones_dyn & CORPSE_DYNFLAG_LOOTABLE, 0);

    // Non-AV / non-WG BG (WSG 489): gold is rolled, PLAYER_CORPSE_LOOT_ENTRY = 1 is NOT rolled!
    let wsg_looter = ObjectGuid::create_player(1, 147_03);
    let wsg_victim = ObjectGuid::create_player(1, 147_04);
    let wsg_corpse = ObjectGuid::create_world_object(HighGuid::Corpse, 0, 1, 489, 0, 0, 147_92);
    let (mut wsg_sess, _, _wsg_rx, _, _, _) = make_session(
        147_03,
        wsg_looter,
        489,
        2,
        1,
        80,
        0,
        Position::new(50.0, 50.0, 0.0, 0.0),
        Arc::clone(&manager),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
        Arc::clone(&map_store),
        Some(Arc::clone(&loot_stores)),
        Some(Arc::clone(&item_stats)),
    );
    wsg_sess.set_item_store(Arc::clone(&item_store));
    {
        let mut mgr = manager.lock().unwrap();
        let mut victim = Box::new(Player::new(Some(147_04), false));
        victim
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(wsg_victim);
        victim.unit_mut().set_level(80);
        victim.unit_mut().set_health(0);
        victim.unit_mut().set_death_state(DeathState::Dead);
        let vh = mgr.install_detached_player_like_cpp(victim).unwrap();
        mgr.attach_player_like_cpp(vh, MapKey::new(489, 2), Position::new(50.0, 50.0, 0.0, 0.0))
            .unwrap();

        let mut corpse = Corpse::new_at(CorpseType::ResurrectablePvp, 100);
        corpse.world_mut().object_mut().create(wsg_corpse);
        corpse.world_mut().set_map(489, 2).unwrap();
        corpse
            .world_mut()
            .relocate(Position::new(50.0, 50.0, 0.0, 0.0));
        corpse.set_owner_guid(wsg_victim);
        mgr.find_map_mut(489, 2)
            .unwrap()
            .map_mut()
            .add_corpse_to_map_like_cpp(corpse)
            .unwrap();
    }
    let wsg_target = SpellTargetData {
        unit: wsg_victim,
        ..Default::default()
    };
    exec_spell(
        &mut wsg_sess,
        &catalogs,
        SPELL_REMOVE_INSIGNIA,
        wsg_victim,
        wsg_target,
    )
    .await;
    drain_outer_post_cast_signals_like_cpp(&mut wsg_sess).await;
    let wsg_bones = LootSessionHostLikeCpp::loot(&wsg_sess).active_loot_guid_like_cpp();
    let wsg_cached = LootSessionHostLikeCpp::loot(&wsg_sess)
        .cached_loot_for_owner_like_cpp(wsg_bones)
        .expect("WSG insignia cached");
    assert!(wsg_cached.coins > 0);
    assert!(
        wsg_cached.items.is_empty(),
        "WSG must NOT roll AV/WG PLAYER_CORPSE_LOOT_ENTRY = 1"
    );
}

#[tokio::test]
async fn p2_147_unlock_guild_vault_tab_commit_fence_rollback_unknown_and_broadcast() {
    const SPELL_UNLOCK_TAB_1: i32 = 83_961;
    const SPELL_UNLOCK_TAB_7: i32 = 83_967;

    let (spell_store, misc_store) = build_spell_store(vec![
        (
            SPELL_UNLOCK_TAB_1,
            1,
            [0; 15],
            db2_eff(
                10,
                SPELL_UNLOCK_TAB_1,
                SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB,
                0,
                1,
                0,
                1,
            ),
        ),
        (
            SPELL_UNLOCK_TAB_7,
            1,
            [0; 15],
            db2_eff(
                11,
                SPELL_UNLOCK_TAB_7,
                SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB,
                0,
                7,
                0,
                1,
            ),
        ),
    ]);
    let map_store = Arc::new(MapStore::from_entries(vec![map_entry(0, MAP_COMMON)]));

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let player_registry = Arc::new(PlayerRegistry::new());
    let guild_registry = Arc::new(GuildRegistry::new());
    let port_outcome = Arc::new(Mutex::new(
        GuildPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
            reason: "simulated rollback".into(),
        },
    ));
    let tab_commits = Arc::new(Mutex::new(Vec::new()));
    let guild_port = Arc::new(MockGuildPort {
        outcome: Arc::clone(&port_outcome),
        tab_commits: Arc::clone(&tab_commits),
    });

    let gm_guid = ObjectGuid::create_player(1, 147_11);
    let member_guid = ObjectGuid::create_player(1, 147_12);
    let (mut gm_sess, gm_stx, _gm_send, gm_rtx, gm_realm, gm_handle) = make_session(
        147_11,
        gm_guid,
        0,
        0,
        1,
        80,
        5_000_000,
        Position::ZERO,
        Arc::clone(&manager),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
        Arc::clone(&map_store),
        None,
        None,
    );
    let (mut mem_sess, mem_stx, _mem_send, mem_rtx, mem_realm, mem_handle) = make_session(
        147_12,
        member_guid,
        0,
        0,
        1,
        80,
        5_000_000,
        Position::ZERO,
        Arc::clone(&manager),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
        Arc::clone(&map_store),
        None,
        None,
    );
    register_player_on_directory(
        &player_registry,
        gm_guid,
        "GuildMaster",
        0,
        0,
        1,
        gm_handle,
        gm_stx,
        gm_rtx,
    );
    register_player_on_directory(
        &player_registry,
        member_guid,
        "GuildMember",
        0,
        0,
        1,
        mem_handle,
        mem_stx,
        mem_rtx,
    );

    let guild_id = guild_registry
        .create_guild(
            "VaultTesters",
            GuildMemberSeed {
                guid: gm_guid,
                account_id: 147_11,
                name: "GuildMaster".to_string(),
                level: 80,
                class_id: 1,
                race_id: 1,
                gender: 0,
                area_id: 0,
                online: true,
                now_unix: 1_700_000_000,
            },
            1_700_000_000,
        )
        .unwrap()
        .id;
    let _ = guild_registry.invite_member(gm_guid, member_guid, "GuildMember", true, 1_700_000_005);
    let _ = guild_registry.accept_invite(GuildMemberSeed {
        guid: member_guid,
        account_id: 147_12,
        name: "GuildMember".to_string(),
        level: 80,
        class_id: 1,
        race_id: 1,
        gender: 0,
        area_id: 0,
        online: true,
        now_unix: 1_700_000_010,
    });

    for sess in [&mut gm_sess, &mut mem_sess] {
        sess.set_player_registry(Arc::clone(&player_registry));
        let core = SessionHubHostLikeCpp::core_mut(sess);
        core.directory.guild_registry = Some(Arc::clone(&guild_registry));
        core.directory.guild_persistence = Some(guild_port.clone());
    }

    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // 1. Non-leader denied without DB call.
    exec_spell(
        &mut mem_sess,
        &catalogs,
        SPELL_UNLOCK_TAB_1,
        member_guid,
        SpellTargetData::default(),
    )
    .await;
    drain_outer_post_cast_signals_like_cpp(&mut mem_sess).await;
    assert!(tab_commits.lock().unwrap().is_empty());
    assert_eq!(
        guild_registry
            .get_by_player(&gm_guid)
            .unwrap()
            .bank_tabs_count,
        0
    );

    // 2. DefinitelyRolledBack: DB called, NO tab added, NO copper deducted, NO broadcast!
    exec_spell(
        &mut gm_sess,
        &catalogs,
        SPELL_UNLOCK_TAB_1,
        gm_guid,
        SpellTargetData::default(),
    )
    .await;
    drain_outer_post_cast_signals_like_cpp(&mut gm_sess).await;
    assert_eq!(tab_commits.lock().unwrap().len(), 1);
    assert_eq!(
        guild_registry
            .get_by_player(&gm_guid)
            .unwrap()
            .bank_tabs_count,
        0
    );
    assert_eq!(read_player_money(&manager, 0, 0, gm_guid), 5_000_000);
    assert!(drain_opcodes(&gm_realm).is_empty());
    assert!(drain_opcodes(&mem_realm).is_empty());

    // 3. CommitOutcomeUnknown: DB called, NO tab added, NO copper deducted, NO broadcast!
    *port_outcome.lock().unwrap() = GuildPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
        reason: "connection dropped during commit".into(),
    };
    exec_spell(
        &mut gm_sess,
        &catalogs,
        SPELL_UNLOCK_TAB_1,
        gm_guid,
        SpellTargetData::default(),
    )
    .await;
    drain_outer_post_cast_signals_like_cpp(&mut gm_sess).await;
    assert_eq!(tab_commits.lock().unwrap().len(), 2);
    assert_eq!(
        guild_registry
            .get_by_player(&gm_guid)
            .unwrap()
            .bank_tabs_count,
        0
    );
    assert_eq!(read_player_money(&manager, 0, 0, gm_guid), 5_000_000);
    assert!(drain_opcodes(&gm_realm).is_empty());

    // 4. Committed on tab 0 (100g = 1_000_000c): DB commit + gold deduction + TabAdded + Permissions!
    *port_outcome.lock().unwrap() = GuildPersistenceOutcomeLikeCpp::Committed;
    exec_spell(
        &mut gm_sess,
        &catalogs,
        SPELL_UNLOCK_TAB_1,
        gm_guid,
        SpellTargetData::default(),
    )
    .await;
    drain_outer_post_cast_signals_like_cpp(&mut gm_sess).await;

    let commits = tab_commits.lock().unwrap().clone();
    assert_eq!(commits.len(), 3);
    assert_eq!(commits[2].0, guild_id);
    assert_eq!(commits[2].1, 0);
    assert_eq!(commits[2].2.unwrap().event_type, 9);
    assert_eq!(
        guild_registry
            .get_by_player(&gm_guid)
            .unwrap()
            .bank_tabs_count,
        1
    );
    assert_eq!(read_player_money(&manager, 0, 0, gm_guid), 4_000_000);
    let gm_pkts = drain_opcodes(&gm_realm);
    let mem_pkts = drain_opcodes(&mem_realm);
    assert!(
        gm_pkts
            .iter()
            .any(|(op, body)| *op == ServerOpcodes::GuildEventTabAdded as u16 && body.is_empty()),
        "GM must receive empty SMSG_GUILD_EVENT_TAB_ADDED on REALM"
    );
    assert!(
        gm_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildPermissionsQueryResults as u16),
        "GM must receive SMSG_GUILD_PERMISSIONS_QUERY_RESULTS after unlocking tab"
    );
    assert!(
        mem_pkts
            .iter()
            .any(|(op, body)| *op == ServerOpcodes::GuildEventTabAdded as u16 && body.is_empty()),
        "online guild member must receive SMSG_GUILD_EVENT_TAB_ADDED broadcast on REALM"
    );

    // 5. Committed on free 7th tab (tab_index = 6) with 0 copper!
    for tab in 1..6u8 {
        guild_registry
            .buy_bank_tab_like_cpp(gm_guid, tab, 1_700_000_020)
            .unwrap();
    }
    manager
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(gm_guid)
        .unwrap()
        .set_money(0);
    exec_spell(
        &mut gm_sess,
        &catalogs,
        SPELL_UNLOCK_TAB_7,
        gm_guid,
        SpellTargetData::default(),
    )
    .await;
    drain_outer_post_cast_signals_like_cpp(&mut gm_sess).await;
    assert_eq!(
        guild_registry
            .get_by_player(&gm_guid)
            .unwrap()
            .bank_tabs_count,
        7
    );
    assert_eq!(read_player_money(&manager, 0, 0, gm_guid), 0);
    assert!(
        drain_opcodes(&mem_realm)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventTabAdded as u16)
    );
}

#[tokio::test]
async fn p2_147_pvp_spell_reflect_charge_drop_deflect_and_secondary_combat_auras() {
    const SPELL_FIREBALL: i32 = 147_101;
    const SPELL_ONLY_DEFENDS: i32 = 147_102;
    const SPELL_AOE_FLAMESTRIKE: i32 = 147_103;
    const AURA_SPELL_REFLECT: i32 = 147_201;
    const AURA_DEFLECT_100: i32 = 147_202;
    const AURA_DMG_TAKEN_MINUS_25: i32 = 147_203;
    const AURA_AOE_AVOID_MINUS_50: i32 = 147_204;
    const AURA_DETAUNT: i32 = 147_205;

    let mut only_defends_attrs = [0i32; 15];
    only_defends_attrs[7] = SPELL_ATTR7_REFLECTION_ONLY_DEFENDS as i32;
    let mut no_miss_attrs = [0i32; 15];
    no_miss_attrs[7] = SPELL_ATTR7_NO_ATTACK_MISS as i32;

    let (spell_store, misc_store) = build_spell_store(vec![
        (
            SPELL_FIREBALL,
            4,
            no_miss_attrs,
            db2_eff(20, SPELL_FIREBALL, SPELL_EFFECT_SCHOOL_DAMAGE, 0, 200, 0, 6),
        ),
        (
            SPELL_ONLY_DEFENDS,
            4,
            only_defends_attrs,
            db2_eff(
                21,
                SPELL_ONLY_DEFENDS,
                SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                200,
                0,
                6,
            ),
        ),
        (
            SPELL_AOE_FLAMESTRIKE,
            4,
            no_miss_attrs,
            db2_eff(
                22,
                SPELL_AOE_FLAMESTRIKE,
                SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                200,
                0,
                15,
            ),
        ),
        (
            AURA_SPELL_REFLECT,
            1,
            [0; 15],
            db2_eff(
                23,
                AURA_SPELL_REFLECT,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_REFLECT_SPELLS,
                100,
                0,
                1,
            ),
        ),
        (
            AURA_DEFLECT_100,
            1,
            [0; 15],
            db2_eff(
                24,
                AURA_DEFLECT_100,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_DEFLECT_SPELLS,
                100,
                0,
                1,
            ),
        ),
        (
            AURA_DMG_TAKEN_MINUS_25,
            1,
            [0; 15],
            db2_eff(
                25,
                AURA_DMG_TAKEN_MINUS_25,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
                -25,
                127,
                1,
            ),
        ),
        (
            AURA_AOE_AVOID_MINUS_50,
            1,
            [0; 15],
            db2_eff(
                26,
                AURA_AOE_AVOID_MINUS_50,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_AOE_DAMAGE_AVOIDANCE,
                -50,
                127,
                1,
            ),
        ),
        (
            AURA_DETAUNT,
            1,
            [0; 15],
            db2_eff(
                27,
                AURA_DETAUNT,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_DETAUNT,
                0,
                0,
                1,
            ),
        ),
    ]);
    let map_store = Arc::new(MapStore::from_entries(vec![map_entry(0, MAP_COMMON)]));

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let player_registry = Arc::new(PlayerRegistry::new());
    let caster_guid = ObjectGuid::create_player(1, 147_31);
    let victim_guid = ObjectGuid::create_player(1, 147_32);
    let (mut caster_sess, c_stx, caster_rx, c_rtx, _c_realm, c_handle) = make_session(
        147_31,
        caster_guid,
        0,
        0,
        1,
        80,
        0,
        Position::new(10.0, 0.0, 0.0, 0.0),
        Arc::clone(&manager),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
        Arc::clone(&map_store),
        None,
        None,
    );
    let (_victim_sess, v_stx, victim_rx, v_rtx, _v_realm, v_handle) = make_session(
        147_32,
        victim_guid,
        0,
        0,
        2,
        80,
        0,
        Position::new(15.0, 0.0, 0.0, std::f32::consts::PI),
        Arc::clone(&manager),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
        Arc::clone(&map_store),
        None,
        None,
    );
    register_player_on_directory(
        &player_registry,
        caster_guid,
        "Mage",
        0,
        0,
        1,
        c_handle,
        c_stx,
        c_rtx,
    );
    register_player_on_directory(
        &player_registry,
        victim_guid,
        "Warrior",
        0,
        0,
        2,
        v_handle,
        v_stx,
        v_rtx,
    );
    caster_sess.set_player_registry(Arc::clone(&player_registry));

    let make_aura = |slot: u8, spell_id: i32, caster: ObjectGuid, amount: i32, misc: i32| {
        AuraApplicationLikeCpp {
            spell_id,
            difficulty_id: 0,
            caster_guid: caster,
            slot,
            duration_total: 10_000,
            duration_remaining: 10_000,
            stack_count: 1,
            aura_flags: 0,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: amount,
            represented_effect_amounts: vec![RepresentedAuraEffectAmountLikeCpp {
                effect_index: 0,
                amount,
            }],
            represented_misc_value: Some(misc),
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        }
    };

    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let victim = map.get_typed_player_mut(victim_guid).unwrap();
        victim
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(make_aura(
                3,
                AURA_SPELL_REFLECT,
                victim_guid,
                100,
                0,
            ));
        assert!(
            victim
                .unit_mut()
                .subsystems_mut()
                .auras
                .set_aura_persistence_metadata(
                    3,
                    AuraPersistenceMetadata {
                        item_guid: ObjectGuid::EMPTY,
                        cast_item_id: 0,
                        cast_item_level: 0,
                        recalculate_mask: 0,
                        charges: 1,
                        base_amounts: Vec::new(),
                    },
                )
        );
        let caster = map.get_typed_player_mut(caster_guid).unwrap();
        caster
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(make_aura(
                1,
                AURA_SPELL_REFLECT,
                caster_guid,
                100,
                0,
            ));
    }

    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let item_gen = catalogs.id_generators.item.as_ref();

    // 1. SPELL_ATTR7_REFLECTION_ONLY_DEFENDS -> Deflect, 0 damage, charge preserved.
    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut caster_sess,
        item_gen,
        Some(SPELL_ONLY_DEFENDS),
        caster_guid,
        victim_guid,
        200,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(
        spell_miss_reasons(&drain_opcodes(&caster_rx), SPELL_ONLY_DEFENDS),
        vec![SPELL_MISS_DEFLECT_LIKE_CPP]
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(caster_guid)
            .unwrap()
            .unit()
            .data()
            .health,
        10_000
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(victim_guid)
            .unwrap()
            .unit()
            .data()
            .health,
        10_000
    );

    // 2. Fireball reflected -> victim untouched, caster -200 HP (no double reflect!),
    //    victim reflect slot 3 dropped + SMSG_AURA_UPDATE sent to BOTH caster & victim!
    let _ = drain_opcodes(&victim_rx);
    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut caster_sess,
        item_gen,
        Some(SPELL_FIREBALL),
        caster_guid,
        victim_guid,
        200,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    let c_pkts = drain_opcodes(&caster_rx);
    let v_pkts = drain_opcodes(&victim_rx);
    assert_eq!(
        spell_miss_reasons(&c_pkts, SPELL_FIREBALL),
        vec![SPELL_MISS_REFLECT_LIKE_CPP]
    );
    assert!(
        c_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::AuraUpdate as u16)
    );
    assert!(
        v_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::AuraUpdate as u16)
    );
    assert!(
        c_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellNonMeleeDamageLog as u16)
    );
    {
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        assert_eq!(
            map.get_typed_player(victim_guid)
                .unwrap()
                .unit()
                .data()
                .health,
            10_000
        );
        assert_eq!(
            map.get_typed_player(caster_guid)
                .unwrap()
                .unit()
                .data()
                .health,
            9_800
        );
        assert!(
            !map.get_typed_player(victim_guid)
                .unwrap()
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .contains_key(&3)
        );
    }

    // 3. Second Fireball hits! -25% damage taken (87) -> 150 dmg (10_000 -> 9_850).
    {
        let mut mgr = manager.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(victim_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(make_aura(
                4,
                AURA_DMG_TAKEN_MINUS_25,
                victim_guid,
                -25,
                127,
            ));
    }
    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut caster_sess,
        item_gen,
        Some(SPELL_FIREBALL),
        caster_guid,
        victim_guid,
        200,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(victim_guid)
            .unwrap()
            .unit()
            .data()
            .health,
        9_850
    );

    // 4. AoE Flamestrike + SPELL_AURA_MOD_AOE_DAMAGE_AVOIDANCE (229, -50%) -> 200 * 0.75 * 0.50 = 75 dmg (9_850 -> 9_775).
    {
        let mut mgr = manager.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(victim_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(make_aura(
                5,
                AURA_AOE_AVOID_MINUS_50,
                victim_guid,
                -50,
                127,
            ));
    }
    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut caster_sess,
        item_gen,
        Some(SPELL_AOE_FLAMESTRIKE),
        caster_guid,
        victim_guid,
        200,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(victim_guid)
            .unwrap()
            .unit()
            .data()
            .health,
        9_775
    );

    // 5. DeflectSpells (287) on facing player -> Deflect, 0 damage!
    {
        let mut mgr = manager.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(victim_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(make_aura(
                6,
                AURA_DEFLECT_100,
                victim_guid,
                100,
                0,
            ));
    }
    let _ = drain_opcodes(&caster_rx);
    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut caster_sess,
        item_gen,
        Some(SPELL_FIREBALL),
        caster_guid,
        victim_guid,
        200,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(
        spell_miss_reasons(&drain_opcodes(&caster_rx), SPELL_FIREBALL),
        vec![SPELL_MISS_DEFLECT_LIKE_CPP]
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(victim_guid)
            .unwrap()
            .unit()
            .data()
            .health,
        9_775
    );

    // 6. Creature SPELL_AURA_MOD_DETAUNT (221) -> ThreatTauntState::Detaunt!
    let boss_guid = ObjectGuid::create_creature_like_cpp(1, 0, 147_50, 147_50);
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mut boss = Creature::new(false);
        boss.unit_mut().world_mut().object_mut().create(boss_guid);
        boss.unit_mut().world_mut().object_mut().set_entry(147_50);
        boss.unit_mut().world_mut().set_map(0, 0).unwrap();
        boss.unit_mut().set_max_health(50_000);
        boss.unit_mut().set_health(50_000);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(boss).unwrap())
            .unwrap();
        map.get_typed_player_mut(caster_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(make_aura(7, AURA_DETAUNT, boss_guid, 0, 0));
    }
    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut caster_sess,
        item_gen,
        Some(SPELL_FIREBALL),
        caster_guid,
        boss_guid,
        200,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    let taunt_state = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(boss_guid)
        .unwrap()
        .unit()
        .subsystems()
        .combat
        .threat_ref(caster_guid)
        .unwrap()
        .taunt_state;
    assert_eq!(taunt_state, ThreatTauntState::Detaunt);

    // 7. Critical Block (253) & Rage from Damage Dealt (213) exact arithmetic parity.
    assert_eq!(
        melee_outcome_damage_with_block_crit_like_cpp(
            RepresentedMeleeOutcomeLikeCpp::Block,
            100,
            80,
            80,
            1.0,
            CREATURE_BLOCK_PERCENT_LIKE_CPP,
            false
        ),
        (70, 30, 100)
    );
    assert_eq!(
        melee_outcome_damage_with_block_crit_like_cpp(
            RepresentedMeleeOutcomeLikeCpp::Block,
            100,
            80,
            80,
            1.0,
            CREATURE_BLOCK_PERCENT_LIKE_CPP,
            true
        ),
        (40, 60, 100)
    );
    assert_eq!(reward_rage_from_damage_dealt_like_cpp(20, 0, 1.0), 200);
    assert_eq!(reward_rage_from_damage_dealt_like_cpp(20, 25, 1.0), 250);
}
