// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.124 integration tests:
//! 1. Live `AuraEffect::HandleForceReaction` (`SPELL_AURA_FORCE_REACTION = 139`,
//!    `SpellAuraEffects.cpp:4998-5018`) updating canonical `ReputationMgr::_forcedReactions`
//!    and emitting `SMSG_SET_FORCED_REACTIONS` (`0x271d`, `CONNECTION_TYPE_INSTANCE`) on
//!    apply & remove without duplicating packets on refresh.
//! 2. Live `Unit::SpellCritChanceTaken` (`197` + caster-filtered `306`) &
//!    `Unit::SpellCriticalDamageBonus` (`501`, caster-filtered) in player -> creature spell
//!    damage (`creature_damage.rs`).

use std::sync::{Arc, Mutex};

use wow_constants::reputation::ReputationRankLikeCpp;
use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::aura_types::{
    SPELL_AURA_FORCE_REACTION, SPELL_AURA_MOD_ATTACKER_SPELL_AND_WEAPON_CRIT_CHANCE,
    SPELL_AURA_MOD_CRIT_CHANCE_FOR_CASTER, SPELL_AURA_MOD_CRITICAL_DAMAGE_TAKEN_FROM_CASTER,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, MapEntry, MapStore, SpellCastTimesStore,
    SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore, SpellCooldownsStore,
    SpellEffectDb2Entry, SpellEffectDb2Store, SpellEffectInfo, SpellInfo, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore, SpellStore,
};
use wow_entities::{AppliedAuraRef, Creature, MapObjectRecord, Player};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_session::SessionConnection;
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_application::player_aura_application_cx_like_cpp;
use wow_world_core::session::state::SessionFixtures;
use wow_world_core::session::{
    HubMut, SessionCatalogs, SessionCore, SessionHubHostLikeCpp, SessionState, SessionWorldConfig,
};
use wow_world_inventory::InventoryState;
use wow_world_loot::LootState;
use wow_world_quest::SessionQuestState;
use wow_world_spell::{SessionSpellState, SpellEffectHostLikeCpp};

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            let opcode = u16::from_le_bytes([raw[0], raw[1]]);
            out.push((opcode, raw[2..].to_vec()));
        }
    }
    out
}

fn build_force_reaction_spell_store() -> Arc<SpellStore> {
    let spell_id = 124_001_u32;
    let rank_bp = i32::from(ReputationRankLikeCpp::Exalted.as_u8());
    let mut spell_store =
        wow_world_test_support::spell_catalog::canonical_spell_store([(spell_id, 0)]);
    spell_store.insert(
        spell_id as i32,
        SpellInfo {
            spell_id: spell_id as i32,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: 6,
            effect_base_points: rank_bp,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(SPELL_AURA_FORCE_REACTION),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: 6,
                effect_aura: SPELL_AURA_FORCE_REACTION,
                effect_base_points: rank_bp,
                effect_misc_value_1: 72,
                ..Default::default()
            }],
        },
    );
    let categories = vec![SpellCategoriesEntry {
        id: 1,
        spell_id,
        difficulty_id: 0,
        category: 0,
        defense_type: 0,
        dispel_type: 0,
        mechanic: 0,
        prevention_type: 0,
        start_recovery_category: 0,
        charge_category: 0,
    }];
    let misc = vec![SpellMiscEntry {
        id: 1,
        spell_id,
        difficulty_id: 0,
        attributes: [0; 15],
        casting_time_index: 0,
        duration_index: 0,
        range_index: 1,
        school_mask: 1,
        ..Default::default()
    }];
    let db2_effects = vec![SpellEffectDb2Entry {
        id: 1,
        spell_id,
        difficulty_id: 0,
        effect_index: 0,
        effect: 6,
        effect_aura: SPELL_AURA_FORCE_REACTION as i16,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura_period: 0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 0.0,
        effect_chain_targets: 0,
        effect_item_type: 0,
        effect_mechanic: 0,
        effect_points_per_resource: 0.0,
        effect_pos_facing: 0.0,
        effect_real_points_per_level: 0.0,
        effect_trigger_spell: 0,
        bonus_coefficient_from_ap: 0.0,
        pvp_multiplier: 1.0,
        coefficient: 0.0,
        variance: 0.0,
        resource_coefficient: 0.0,
        group_size_base_points_coefficient: 0.0,
        effect_base_points: i32::from(ReputationRankLikeCpp::Exalted.as_u8()),
        effect_die_sides: 0,
        effect_misc_value: [72, 0], // Stormwind
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
    }];
    Arc::new(spell_store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(misc),
            SpellEffectDb2Store::from_entries(db2_effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ))
}

#[test]
fn handle_force_reaction_aura_updates_reputation_and_emits_set_forced_reactions() {
    let spell_store = build_force_reaction_spell_store();
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let guid = ObjectGuid::create_player(1, 124_101);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut player = Box::new(Player::new(Some(1), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), Position::new(1.0, 2.0, 3.0, 0.0))
            .unwrap();
        h
    };
    let (_input, packet_rx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let (command_tx, command_rx) = flume::bounded(8);
    let mut core = SessionCore::new_for_world_session_like_cpp(
        1,
        "ForceReact".into(),
        0,
        2,
        2,
        54261,
        "enUS".into(),
        command_tx,
        command_rx,
        SessionConnection::new(send_tx, packet_rx),
        Vec::new(),
    );
    core.player_guid = Some(guid);
    core.player_handle_like_cpp = Some(handle);
    core.current_map_id = 0;
    core.state = SessionState::LoggedIn;
    core.canonical_map_manager = Some(Arc::clone(&manager));

    let mut catalogs = SessionCatalogs::default();
    catalogs.spell_catalogs.spell_store = Some(spell_store);
    catalogs.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
    let config = SessionWorldConfig::default();
    let mut fixtures = SessionFixtures::default();
    let mut spell_state = SessionSpellState::new_like_cpp();
    let mut inventory = InventoryState::new_like_cpp();
    let loot = LootState::new_like_cpp();
    let quest_state = SessionQuestState::new();

    let forced_rank = |mgr: &Arc<Mutex<MapManager>>, faction: u32| {
        mgr.lock()
            .unwrap()
            .with_player_like_cpp(handle, |p| {
                p.reputation_like_cpp().forced_reaction_like_cpp(faction)
            })
            .flatten()
    };

    macro_rules! with_cx {
        ($cx:ident => $body:expr) => {{
            let hub = HubMut {
                core: &mut core,
                catalogs: &catalogs,
                config: &config,
                fixtures: &mut fixtures,
            };
            let mut $cx = player_aura_application_cx_like_cpp(
                hub,
                &mut spell_state,
                &mut inventory,
                &loot,
                &quest_state,
                false,
            );
            $body
        }};
    }

    // 1. Apply updates canonical ReputationMgr::_forcedReactions and sends SMSG_SET_FORCED_REACTIONS.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(124_001, guid, 30_000, 1, 1).unwrap());
    assert_eq!(
        forced_rank(&manager, 72),
        Some(ReputationRankLikeCpp::Exalted)
    );
    let pkts = drain_packets(&send_rx);
    let forced_pkt = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::SetForcedReactions as u16)
        .expect("SMSG_SET_FORCED_REACTIONS emitted on apply");
    let mut r = WorldPacket::from_bytes(&forced_pkt.1);
    assert_eq!(r.read_uint32().unwrap(), 1);
    assert_eq!(r.read_int32().unwrap(), 72);
    assert_eq!(
        r.read_int32().unwrap(),
        i32::from(ReputationRankLikeCpp::Exalted.as_u8())
    );

    // 2. Refresh from same caster does NOT send a duplicate SMSG_SET_FORCED_REACTIONS.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(124_001, guid, 30_000, 1, 1).unwrap());
    let pkts = drain_packets(&send_rx);
    assert!(
        !pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SetForcedReactions as u16)
    );
    assert_eq!(
        forced_rank(&manager, 72),
        Some(ReputationRankLikeCpp::Exalted)
    );

    // 3. Remove clears canonical forced reaction and emits empty SMSG_SET_FORCED_REACTIONS.
    let slot = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .find(|a| a.spell_id == 124_001)
                .map(|a| a.slot)
        })
        .flatten()
        .unwrap();
    with_cx!(cx => cx.remove_aura_like_cpp(slot).unwrap());
    assert_eq!(forced_rank(&manager, 72), None);
    let pkts = drain_packets(&send_rx);
    let forced_pkt = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::SetForcedReactions as u16)
        .expect("SMSG_SET_FORCED_REACTIONS emitted on remove");
    let mut r = WorldPacket::from_bytes(&forced_pkt.1);
    assert_eq!(r.read_uint32().unwrap(), 0);
}

#[tokio::test]
async fn victim_spell_crit_chance_and_crit_damage_taken_from_caster_apply_in_creature_damage() {
    let (_in_tx, packet_rx) = flume::bounded(8);
    let (send_tx, _send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        124,
        "SpellCritTester".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        packet_rx,
        send_tx,
        build_dispatch_table(),
    );

    let player_guid = ObjectGuid::create_player(1, 124_201);
    let other_caster = ObjectGuid::create_player(1, 124_299);
    let target_crit =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 124_202);
    let target_other_only =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 124_203);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);
        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_max_health(5_000);
        player.unit_mut().set_health(5_000);
        player.unit_mut().set_level(80);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(8);
        // Base spell_crit_pct defaults to 0.0 on PlayerEffectiveCombatStats.
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        let spawn_dummy = |guid: ObjectGuid| {
            let mut c = Creature::new(false);
            c.unit_mut().world_mut().object_mut().create(guid);
            c.unit_mut().world_mut().set_map(0, 0).unwrap();
            c.unit_mut()
                .world_mut()
                .relocate(Position::new(12.0, 10.0, 0.0, 0.0));
            c.unit_mut().world_mut().object_mut().add_to_world();
            c.unit_mut().set_death_state(DeathState::Alive);
            c.unit_mut().set_level(80);
            c.unit_mut().set_max_health(10_000);
            c.unit_mut().set_health(10_000);
            c.set_ai_identity_runtime(2001, 14, 0, 0);
            c
        };

        // Target A: +100% attacker spell/weapon crit (197) + +25% crit dmg taken from player_guid (501)
        // + +100% crit dmg taken from other_caster (501, must be ignored!).
        let mut c_a = spawn_dummy(target_crit);
        c_a.unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(90_001, other_caster, 0, 1),
                SPELL_AURA_MOD_ATTACKER_SPELL_AND_WEAPON_CRIT_CHANCE,
                100,
                0,
            );
        c_a.unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(90_002, player_guid, 1, 1),
                SPELL_AURA_MOD_CRITICAL_DAMAGE_TAKEN_FROM_CASTER,
                25,
                0,
            );
        c_a.unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(90_003, other_caster, 2, 1),
                SPELL_AURA_MOD_CRITICAL_DAMAGE_TAKEN_FROM_CASTER,
                100,
                0,
            );
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c_a).unwrap())
            .unwrap();

        // Target B: +100% crit chance (306) ONLY for other_caster -> player_guid must NOT crit!
        let mut c_b = spawn_dummy(target_other_only);
        c_b.unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(90_004, other_caster, 0, 1),
                SPELL_AURA_MOD_CRIT_CHANCE_FOR_CASTER,
                100,
                0,
            );
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c_b).unwrap())
            .unwrap();

        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
    }
    session.set_state(SessionState::LoggedIn);
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));
    let mut spell_store = SpellStore::new();
    let mut no_miss_attrs = [0u32; 15];
    no_miss_attrs[7] = wow_data::spell::attributes::SPELL_ATTR7_NO_ATTACK_MISS;
    spell_store.insert_spell_misc_attributes_like_cpp(124_500, no_miss_attrs);
    session.set_spell_store(Arc::new(spell_store));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    // Physical school (no spell_misc_store -> defaults to school_mask = 1, zero magic resist):
    // Target A: guaranteed WotLK 1.5x crit (100 * 1.5 * 1.25 = 187) -> HP 10_000 -> 9_813.
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(124_500),
        player_guid,
        target_crit,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    // Target B: 0% crit for player_guid (other_caster's 306 ignored) -> HP 10_000 -> 9_900.
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(124_500),
        player_guid,
        target_other_only,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();

    let (hp_a, hp_b) = {
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        (
            map.get_typed_creature(target_crit).unwrap().current_hp(),
            map.get_typed_creature(target_other_only)
                .unwrap()
                .current_hp(),
        )
    };
    assert_eq!(
        hp_a, 9_813,
        "expected 100 * 1.5 * 1.25 = 187 WotLK crit damage on Target A"
    );
    assert_eq!(
        hp_b, 9_900,
        "expected exact 100 non-crit damage on Target B"
    );
}
