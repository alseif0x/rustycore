// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.169 integration tests:
//! 1. Live `Unit::extra_attacks_targets` consumption in `player_tick.rs` (`Unit.cpp:437-449`,
//!    `Unit.cpp:2158-2255`), executing main-hand white swings without disturbing auto-attack
//!    swing timers or requiring `UNIT_STATE_MELEE_ATTACKING`, while honoring `UnitFlags::PACIFIED`.
//! 2. `SPELL_EFFECT_MODIFY_CHARGES` (`SpellEffects.cpp:5896-5903`, `SpellHistory.cpp:852-861,
//!    986-998`) single-authority charge restoration (no double-pop) + `SMSG_SET_SPELL_CHARGES`
//!    (`0x2C26`) wire packet emission.
//! 3. `SPELL_EFFECT_KILL_CREDIT2` (`SpellEffects.cpp:4777-4787`, `Player.cpp:24842-24883`)
//!    group fanout to online same-map group members within `74.0` yards (or anywhere inside a
//!    dungeon), skipping released ghosts and non-group bystanders, while `SPELL_EFFECT_KILL_CREDIT`
//!    remains personal-only.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, PowerType, ServerOpcodes, UnitFlags, WeaponAttackType};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::map::{MAP_COMMON, MAP_INSTANCE, MapEntry, MapStore};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestObjective, QuestStore, QuestTemplate,
};
use wow_data::{SpellEffectInfo, SpellInfo, SpellStore};
use wow_entities::{
    Creature, MapObjectRecord, Player, PlayerGroupState, PlayerQuestStatusRecord, SpellCastMetadata,
};
use wow_map::{MapKey, MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_social::group::{GroupInfo, GroupRegistry, PendingInvites};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{
    CreatureAggroConfigLikeCpp, PlayerMeleeAttackerSnapshotLikeCpp, PlayerMeleePhaseStateLikeCpp,
    PlayerMeleeTickOutcomeLikeCpp, WorldSession,
};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistration,
    PlayerRegistry, PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{
    PLAYER_FLAGS_GHOST_LIKE_CPP, SessionHubHostLikeCpp, SessionState, game_time_ms_like_cpp,
};
use wow_world_creature::run_player_melee_phase_on_manager_like_cpp;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp;

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            let op = u16::from_le_bytes([raw[0], raw[1]]);
            out.push((op, raw));
        }
    }
    out
}

fn make_spell_info(spell_id: i32, effects: Vec<SpellEffectInfo>) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: 0,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects,
    }
}

fn mk_monster_quest(quest_id: u32, creature_entry: i32, amount: i32) -> QuestTemplate {
    QuestTemplate {
        id: quest_id,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 80,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id: 1,
        quest_info_id: 0,
        suggested_group_num: 0,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 0,
        reward_display_spell: [0; QUEST_REWARD_DISPLAY_SPELL_COUNT],
        reward_spell: 0,
        reward_honor: 0,
        reward_title_id: 0,
        reward_skill_line_id: 0,
        reward_skill_points: 0,
        reward_mail_template_id: 0,
        reward_mail_delay_secs: 0,
        reward_mail_sender_entry: 0,
        reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_flags: 0,
        source_item_id: 0,
        source_item_count: 0,
        source_spell_id: 0,
        limit_time_secs: 0,
        expansion: 2,
        flags: 0,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags: 0,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: format!("Quest {quest_id}"),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives: vec![QuestObjective {
            id: quest_id * 10 + 1,
            quest_id,
            obj_type: 0,
            order: 0,
            storage_index: 0,
            object_id: creature_entry,
            amount,
            flags: 0,
            flags2: 0,
            progress_bar_weight: 0.0,
            description: String::new(),
            completion_effect: None,
        }],
        allowable_races: 0,
        allowable_classes: 0,
        max_level: 80,
        prev_quest_id: 0,
        next_quest_id: 0,
        exclusive_group: 0,
        breadcrumb_for_quest_id: 0,
        dependent_previous_quests: Vec::new(),
        dependent_breadcrumb_quests: Vec::new(),
        required_min_rep_faction: 0,
        required_min_rep_value: 0,
        required_max_rep_faction: 0,
        required_max_rep_value: 0,
        required_skill_id: 0,
        required_skill_points: 0,
        reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
        reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
    }
}

fn spawn_session_with_player_on_map(
    canonical: &Arc<Mutex<MapManager>>,
    registry: &Arc<PlayerRegistry>,
    player_low: i64,
    map_id: u32,
    instance_id: u32,
    pos: Position,
) -> (
    WorldSession,
    ObjectGuid,
    PlayerHandle,
    PlayerRegistration,
    flume::Receiver<Vec<u8>>,
) {
    let guid = ObjectGuid::create_player(1, player_low);
    let mut player = Player::new(Some(player_low as u64), false);
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().set_faction(1);
    player.unit_mut().set_level(80);
    player.unit_mut().set_max_health(5_000);
    player.unit_mut().set_health(5_000);
    player.unit_mut().set_death_state(DeathState::Alive);
    player
        .unit_mut()
        .subsystems_mut()
        .auras
        .set_persisted_player_aura_authority_complete_like_cpp(true);
    player.unit_mut().world_mut().object_mut().add_to_world();

    let handle = {
        let mut mgr = canonical.lock().unwrap();
        let h = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(map_id, instance_id), pos)
            .unwrap();
        h
    };

    let (stx, srx) = flume::unbounded();
    let (rtx, _rrx) = flume::unbounded();
    let (_ptx, prx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();
    let registration = registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                &format!("P2169_{player_low}"),
                player_low as u32,
                0,
                0,
                1,
                2,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id: map_id as u16,
                instance_id,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: stx.clone(),
            realm_send_tx: rtx.clone(),
            command_tx: cmd_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: SharedClientVisibleGuidsLikeCpp::default(),
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );

    let mut session = WorldSession::new(
        player_low as u32,
        format!("P2169_{player_low}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.realm_id = 1;
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id as u16;
        core.install_realm_send_channel_for_test(rtx);
    }
    session.set_state(SessionState::LoggedIn);
    (session, guid, handle, registration, srx)
}

fn spawn_creature(
    canonical: &Arc<Mutex<MapManager>>,
    entry: u32,
    low: i64,
    pos: Position,
) -> ObjectGuid {
    let guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, entry, low);
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(entry);
    creature.unit_mut().world_mut().set_map(0, 0).unwrap();
    creature.unit_mut().world_mut().relocate(pos);
    creature.unit_mut().set_level(80);
    creature.set_faction(14);
    creature.unit_mut().set_max_health(50_000);
    creature.unit_mut().set_health(50_000);
    creature.unit_mut().set_death_state(DeathState::Alive);
    creature
        .unit_mut()
        .subsystems_mut()
        .combat
        .owner_can_have_threat_list = true;
    creature.unit_mut().world_mut().object_mut().add_to_world();
    let _ = canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap());
    guid
}

#[tokio::test]
async fn p2_169_extra_attacks_consumed_on_player_melee_tick() {
    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let (mut session, player_guid, _handle, registration, _srx) = spawn_session_with_player_on_map(
        &canonical,
        &registry,
        69_101,
        0,
        0,
        Position::new(10.0, 10.0, 0.0, 0.0),
    );
    let mob_guid = spawn_creature(
        &canonical,
        1_969,
        69_102,
        Position::new(12.0, 10.0, 0.0, 0.0),
    );

    // Configure warrior-like Rage attacker with 100% melee hit and non-zero BaseAttack timer
    // and WITHOUT auto-attack enabled (extra attacks must still execute on Unit::Update).
    {
        let mut mgr = canonical.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.unit_mut().set_class(1);
        p.unit_mut().set_display_power(PowerType::Rage);
        p.unit_mut().set_power_index(PowerType::Rage, Some(0));
        p.unit_mut().set_max_power(PowerType::Rage, 1_000);
        p.unit_mut().set_power(PowerType::Rage, 0);
        p.unit_mut()
            .set_weapon_damage(WeaponAttackType::BaseAttack, 200.0, 200.0);
        p.unit_mut()
            .set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 2_000);
        p.unit_mut()
            .set_attack_timer(WeaponAttackType::BaseAttack, 1_500);
        p.unit_mut().set_target(mob_guid);
        let mut stats = *p.effective_combat_stats_like_cpp();
        stats.melee_hit_chance_pct = 100.0;
        stats.weapon_damage[WeaponAttackType::BaseAttack as usize] = [200.0, 200.0];
        p.replace_effective_combat_stats_like_cpp(stats);
    }

    const EXTRA_ATTACK_SPELL: i32 = 69_150;
    let mut spell_store = SpellStore::new();
    spell_store.insert(
        EXTRA_ATTACK_SPELL,
        make_spell_info(
            EXTRA_ATTACK_SPELL,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_ADD_EXTRA_ATTACKS,
                effect_base_points: 2,
                ..Default::default()
            }],
        ),
    );
    let spell_store = Arc::new(spell_store);
    session.set_spell_store(Arc::clone(&spell_store));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id =
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, EXTRA_ATTACK_SPELL as u32, 1);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        EXTRA_ATTACK_SPELL,
        player_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: player_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("SPELL_EFFECT_ADD_EXTRA_ATTACKS should execute");

    {
        let mgr = canonical.lock().unwrap();
        let p = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        assert_eq!(
            p.unit()
                .subsystems()
                .combat
                .extra_attacks_for_like_cpp(mob_guid),
            2
        );
    }

    // Drive player melee phase once: must drain extra attacks, land 2 swings, reward Rage,
    // and leave the normal BaseAttack timer (1500ms) untouched.
    let attackers = vec![PlayerMeleeAttackerSnapshotLikeCpp {
        registration,
        player_guid,
        map_id: 0,
        instance_id: 0,
        in_combat_mirror: false,
        tap_group_guids: Vec::new(),
    }];
    let config = CreatureAggroConfigLikeCpp {
        spell_store: Some(Arc::clone(&spell_store)),
        rate_power_rage_income: 1.0,
        ..Default::default()
    };
    let mut phase_state = PlayerMeleePhaseStateLikeCpp::default();
    let mut outcome = PlayerMeleeTickOutcomeLikeCpp::default();
    {
        let mut mgr = canonical.lock().unwrap();
        run_player_melee_phase_on_manager_like_cpp(
            &mut mgr,
            &attackers,
            50,
            &mut phase_state,
            &config,
            &mut outcome,
        );
    }

    assert_eq!(outcome.creature_hits, 1);
    let swing_cmd = outcome
        .commands
        .iter()
        .find(|cmd| cmd.victim_guid == Some(mob_guid))
        .expect("extra attack command should target mob_guid");
    assert_eq!(
        swing_cmd.swings.len(),
        2,
        "2 queued extra attacks must execute 2 main-hand swings"
    );
    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        let p = map.get_typed_player(player_guid).unwrap();
        assert!(
            p.unit()
                .subsystems()
                .combat
                .extra_attacks_targets
                .is_empty(),
            "extra_attacks_targets must be drained after execution"
        );
        assert_eq!(
            p.unit().attack_timer(WeaponAttackType::BaseAttack),
            1_500,
            "extra attacks must not consume or advance the normal swing timer"
        );
        assert!(
            p.unit().get_power(PowerType::Rage) > 0,
            "extra attack swings must reward Rage on Rage attackers"
        );
        let hp_after = map
            .with_creature_like_cpp(mob_guid, |c| c.current_hp())
            .unwrap();
        assert!(
            hp_after < 50_000,
            "extra attack swings must damage target creature (hp={hp_after})"
        );
    }

    // Negative check: PACIFIED attacker drains extra attacks without landing damage.
    let hp_before_pacified = {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let p = map.get_typed_player_mut(player_guid).unwrap();
        p.unit_mut().set_unit_flags_like_cpp(UnitFlags::PACIFIED);
        let _ = p.unit_mut().add_extra_attacks_like_cpp(2);
        map.with_creature_like_cpp(mob_guid, |c| c.current_hp())
            .unwrap()
    };
    let mut pacified_outcome = PlayerMeleeTickOutcomeLikeCpp::default();
    {
        let mut mgr = canonical.lock().unwrap();
        run_player_melee_phase_on_manager_like_cpp(
            &mut mgr,
            &attackers,
            50,
            &mut phase_state,
            &config,
            &mut pacified_outcome,
        );
    }
    assert_eq!(pacified_outcome.creature_hits, 0);
    let hp_after_pacified = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(mob_guid, |c| c.current_hp())
        .unwrap();
    assert_eq!(
        hp_after_pacified, hp_before_pacified,
        "PACIFIED attacker must not land extra attack swings"
    );
}

#[tokio::test]
async fn p2_169_modify_spell_charges_emits_set_spell_charges_wire_packet() {
    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let (mut session, player_guid, _handle, _reg, srx) = spawn_session_with_player_on_map(
        &canonical,
        &registry,
        69_201,
        0,
        0,
        Position::new(10.0, 10.0, 0.0, 0.0),
    );

    const CHARGE_CATEGORY: u32 = 44;
    const RESTORE_ONE_SPELL: i32 = 69_250;
    const RESTORE_TWO_SPELL: i32 = 69_251;

    // Seed 2 consumed charges WITH charges_loaded = true (proving no double-pop bug!).
    let now_ms = u64::from(game_time_ms_like_cpp());
    {
        let mut mgr = canonical.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        let history = &mut p.unit_mut().subsystems_mut().spells.history;
        history.charges_loaded = true;
        assert!(history.consume_charge(CHARGE_CATEGORY, now_ms, 10_000, 2));
        assert!(history.consume_charge(CHARGE_CATEGORY, now_ms, 10_000, 2));
    }

    let mut spell_store = SpellStore::new();
    spell_store.insert(
        RESTORE_ONE_SPELL,
        make_spell_info(
            RESTORE_ONE_SPELL,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_MODIFY_CHARGES,
                effect_base_points: 1,
                effect_misc_value_1: CHARGE_CATEGORY as i32,
                ..Default::default()
            }],
        ),
    );
    spell_store.insert(
        RESTORE_TWO_SPELL,
        make_spell_info(
            RESTORE_TWO_SPELL,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_MODIFY_CHARGES,
                effect_base_points: 2,
                effect_misc_value_1: CHARGE_CATEGORY as i32,
                ..Default::default()
            }],
        ),
    );
    session.set_spell_store(Arc::new(spell_store));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id =
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, RESTORE_ONE_SPELL as u32, 1);

    // 1. Restore 1 of 2 consumed charges -> 1 remains, 1 SMSG_SET_SPELL_CHARGES emitted.
    let _ = drain_opcodes(&srx);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        RESTORE_ONE_SPELL,
        player_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: player_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("first ModifyCharges cast should execute");

    let charge_pkts: Vec<Vec<u8>> = drain_opcodes(&srx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::SetSpellCharges as u16)
        .map(|(_, raw)| raw)
        .collect();
    assert_eq!(
        charge_pkts.len(),
        1,
        "restoring 1 charge must emit exactly one SMSG_SET_SPELL_CHARGES (no double-pop)"
    );
    let mut reader = WorldPacket::from_bytes(&charge_pkts[0][2..]);
    assert_eq!(reader.read_int32().unwrap(), CHARGE_CATEGORY as i32);
    let next_recovery_ms = reader.read_uint32().unwrap();
    assert!(
        next_recovery_ms > 0 && next_recovery_ms <= 10_000,
        "expected remaining recovery time in (0, 10000], got {next_recovery_ms}"
    );
    assert_eq!(reader.read_uint8().unwrap(), 1);
    assert!((reader.read_float().unwrap() - 1.0).abs() < f32::EPSILON);
    assert!(!reader.read_bit().unwrap());

    // 2. Restore with damage=2 when only 1 consumed charge remains -> emits 1 packet with 0/0.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        RESTORE_TWO_SPELL,
        player_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: player_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("second ModifyCharges cast should execute");
    let second_pkts: Vec<Vec<u8>> = drain_opcodes(&srx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::SetSpellCharges as u16)
        .map(|(_, raw)| raw)
        .collect();
    assert_eq!(second_pkts.len(), 1);
    let mut reader2 = WorldPacket::from_bytes(&second_pkts[0][2..]);
    assert_eq!(reader2.read_int32().unwrap(), CHARGE_CATEGORY as i32);
    assert_eq!(reader2.read_uint32().unwrap(), 0);
    assert_eq!(reader2.read_uint8().unwrap(), 0);

    // 3. Casting again with 0 consumed charges emits 0 SMSG_SET_SPELL_CHARGES packets.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &catalogs,
        RESTORE_ONE_SPELL,
        player_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: player_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("no-op ModifyCharges cast should execute");
    let third_count = drain_opcodes(&srx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::SetSpellCharges as u16)
        .count();
    assert_eq!(third_count, 0);
}

#[tokio::test]
async fn p2_169_kill_credit2_fans_out_to_in_range_and_dungeon_group_members() {
    const QUEST_ID: u32 = 69_300;
    const CREATURE_ENTRY: u32 = 69_310;
    const PERSONAL_CREDIT_SPELL: i32 = 69_350;
    const GROUP_CREDIT_SPELL: i32 = 69_351;

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    {
        let mut mgr = canonical.lock().unwrap();
        mgr.create_world_map(0, 0);
        mgr.create_world_map(576, 1);
    }
    let registry = Arc::new(PlayerRegistry::new());
    let groups = Arc::new(GroupRegistry::new());
    let invites = Arc::new(PendingInvites::new());

    let map_store = Arc::new(MapStore::from_entries([
        MapEntry {
            id: 0,
            instance_type: MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 576,
            instance_type: MAP_INSTANCE,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]));
    let quest_store = Arc::new(QuestStore::from_template_rows_like_cpp(vec![
        mk_monster_quest(QUEST_ID, CREATURE_ENTRY as i32, 1),
    ]));

    let mut spell_store = SpellStore::new();
    spell_store.insert(
        PERSONAL_CREDIT_SPELL,
        make_spell_info(
            PERSONAL_CREDIT_SPELL,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_KILL_CREDIT,
                effect_misc_value_1: CREATURE_ENTRY as i32,
                ..Default::default()
            }],
        ),
    );
    spell_store.insert(
        GROUP_CREDIT_SPELL,
        make_spell_info(
            GROUP_CREDIT_SPELL,
            vec![SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_KILL_CREDIT2,
                effect_misc_value_1: CREATURE_ENTRY as i32,
                ..Default::default()
            }],
        ),
    );
    let spell_store = Arc::new(spell_store);

    // World map (0, 0): caster + near_mate (30y) + far_mate (110y) + ghost_mate (2y) + bystander (1y).
    let (mut caster_sess, caster_guid, caster_h, _, _srx_c) = spawn_session_with_player_on_map(
        &canonical,
        &registry,
        69_301,
        0,
        0,
        Position::new(10.0, 10.0, 0.0, 0.0),
    );
    let (_near_sess, near_guid, near_h, _, srx_near) = spawn_session_with_player_on_map(
        &canonical,
        &registry,
        69_302,
        0,
        0,
        Position::new(40.0, 10.0, 0.0, 0.0),
    );
    let (_far_sess, far_guid, far_h, _, srx_far) = spawn_session_with_player_on_map(
        &canonical,
        &registry,
        69_303,
        0,
        0,
        Position::new(120.0, 10.0, 0.0, 0.0),
    );
    let (_ghost_sess, ghost_guid, ghost_h, _, srx_ghost) = spawn_session_with_player_on_map(
        &canonical,
        &registry,
        69_304,
        0,
        0,
        Position::new(12.0, 10.0, 0.0, 0.0),
    );
    let (_bystander_sess, _bystander_guid, bystander_h, _, srx_bystander) =
        spawn_session_with_player_on_map(
            &canonical,
            &registry,
            69_305,
            0,
            0,
            Position::new(11.0, 10.0, 0.0, 0.0),
        );

    let mut group_info = GroupInfo::new(caster_guid);
    let group_id = group_info.group_guid;
    let _ = group_info.add_member(near_guid);
    let _ = group_info.add_member(far_guid);
    let _ = group_info.add_member(ghost_guid);
    let group_obj_guid = ObjectGuid::new(
        ((HighGuid::Party as i64) << 58) | (1_i64 << 42),
        group_id as i64,
    );
    groups.register_group_like_cpp(group_id, group_info);

    let seed_incomplete_quest = |p: &mut Player| {
        p.gameplay_state_mut().quests.insert_status_like_cpp(
            QUEST_ID,
            PlayerQuestStatusRecord {
                quest_id: QUEST_ID,
                status: 3, // QUEST_STATUS_INCOMPLETE
                explored: false,
                accept_time_secs: 1,
                end_time_secs: 0,
                objective_counts: vec![0],
                slot: 0,
            },
        );
        p.gameplay_state_mut()
            .quests
            .set_objective_counts_for_quest_like_cpp(QUEST_ID, vec![0]);
    };

    {
        let mut mgr = canonical.lock().unwrap();
        for h in [caster_h, near_h, far_h, ghost_h] {
            let _ = mgr.with_player_mut_like_cpp(h, |p| {
                p.gameplay_state_mut().group = Some(PlayerGroupState {
                    group_guid: group_obj_guid,
                    leader_guid: caster_guid,
                    role_mask: 0,
                    subgroup: 0,
                });
                seed_incomplete_quest(p);
            });
        }
        let _ = mgr.with_player_mut_like_cpp(ghost_h, |p| {
            p.unit_mut().set_death_state(DeathState::Dead);
            p.set_player_flag(PLAYER_FLAGS_GHOST_LIKE_CPP);
        });
        let _ = mgr.with_player_mut_like_cpp(bystander_h, seed_incomplete_quest);
    }

    caster_sess.set_group_registry(Arc::clone(&groups), Arc::clone(&invites));
    caster_sess.set_map_store(Arc::clone(&map_store));
    caster_sess.set_quest_store(Arc::clone(&quest_store));
    caster_sess.set_spell_store(Arc::clone(&spell_store));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::create_world_object(
        HighGuid::Cast,
        0,
        1,
        0,
        0,
        PERSONAL_CREDIT_SPELL as u32,
        1,
    );

    // 1. Personal SPELL_EFFECT_KILL_CREDIT (90) must NOT credit near_mate.
    let _ = drain_opcodes(&srx_near);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut caster_sess,
        &item_gen,
        &catalogs,
        PERSONAL_CREDIT_SPELL,
        caster_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: caster_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("personal kill credit should succeed");
    assert!(
        drain_opcodes(&srx_near).is_empty(),
        "SPELL_EFFECT_KILL_CREDIT (90) must remain personal-only"
    );

    // 2. Group SPELL_EFFECT_KILL_CREDIT2 (134) must credit near_mate only (not far/ghost/bystander).
    let _ = drain_opcodes(&srx_near);
    let _ = drain_opcodes(&srx_far);
    let _ = drain_opcodes(&srx_ghost);
    let _ = drain_opcodes(&srx_bystander);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut caster_sess,
        &item_gen,
        &catalogs,
        GROUP_CREDIT_SPELL,
        caster_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: caster_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("group kill credit2 should succeed");

    let near_ops: Vec<u16> = drain_opcodes(&srx_near)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    assert!(
        near_ops.contains(&(ServerOpcodes::QuestUpdateAddCredit as u16)),
        "near alive party member must receive SMSG_QUEST_UPDATE_ADD_CREDIT (ops={near_ops:?})"
    );
    assert!(
        near_ops.contains(&(ServerOpcodes::QuestUpdateComplete as u16)),
        "near alive party member must receive SMSG_QUEST_UPDATE_COMPLETE when 1/1 completed"
    );
    assert!(
        drain_opcodes(&srx_far).is_empty(),
        "far party member (>74y on world map) must NOT receive kill credit"
    );
    assert!(
        drain_opcodes(&srx_ghost).is_empty(),
        "released ghost party member must NOT receive kill credit"
    );
    assert!(
        drain_opcodes(&srx_bystander).is_empty(),
        "non-group bystander must NOT receive kill credit"
    );

    {
        let mgr = canonical.lock().unwrap();
        let near_status = mgr
            .with_player_like_cpp(near_h, |p| {
                p.gameplay_state().quests.status_like_cpp(QUEST_ID).cloned()
            })
            .flatten()
            .unwrap();
        assert_eq!(
            near_status.status, 1,
            "near mate quest status must transition to COMPLETE (1)"
        );
        assert_eq!(near_status.objective_counts, vec![1]);
        let far_status = mgr
            .with_player_like_cpp(far_h, |p| {
                p.gameplay_state().quests.status_like_cpp(QUEST_ID).cloned()
            })
            .flatten()
            .unwrap();
        assert_eq!(
            far_status.status, 3,
            "far mate quest must remain INCOMPLETE on world map"
        );
    }

    // 3. Inside a dungeon (map 576, instance 1), a group member 150y away DOES receive credit!
    let (mut dung_caster_sess, dung_caster_guid, dung_caster_h, _, _) =
        spawn_session_with_player_on_map(
            &canonical,
            &registry,
            69_311,
            576,
            1,
            Position::new(10.0, 10.0, 0.0, 0.0),
        );
    let (_dung_far_sess, dung_far_guid, dung_far_h, _, srx_dung_far) =
        spawn_session_with_player_on_map(
            &canonical,
            &registry,
            69_312,
            576,
            1,
            Position::new(160.0, 10.0, 0.0, 0.0),
        );
    let mut dung_group = GroupInfo::new(dung_caster_guid);
    let dung_group_id = dung_group.group_guid;
    let _ = dung_group.add_member(dung_far_guid);
    let dung_group_obj_guid = ObjectGuid::new(
        ((HighGuid::Party as i64) << 58) | (1_i64 << 42),
        dung_group_id as i64,
    );
    groups.register_group_like_cpp(dung_group_id, dung_group);
    {
        let mut mgr = canonical.lock().unwrap();
        for h in [dung_caster_h, dung_far_h] {
            let _ = mgr.with_player_mut_like_cpp(h, |p| {
                p.gameplay_state_mut().group = Some(PlayerGroupState {
                    group_guid: dung_group_obj_guid,
                    leader_guid: dung_caster_guid,
                    role_mask: 0,
                    subgroup: 0,
                });
                seed_incomplete_quest(p);
            });
        }
    }
    dung_caster_sess.set_group_registry(Arc::clone(&groups), Arc::clone(&invites));
    dung_caster_sess.set_map_store(Arc::clone(&map_store));
    dung_caster_sess.set_quest_store(Arc::clone(&quest_store));
    dung_caster_sess.set_spell_store(Arc::clone(&spell_store));

    let _ = drain_opcodes(&srx_dung_far);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut dung_caster_sess,
        &item_gen,
        &catalogs,
        GROUP_CREDIT_SPELL,
        dung_caster_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: dung_caster_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("dungeon group kill credit2 should succeed");

    let dung_far_ops: Vec<u16> = drain_opcodes(&srx_dung_far)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    assert!(
        dung_far_ops.contains(&(ServerOpcodes::QuestUpdateAddCredit as u16)),
        "dungeon group member 150y away must receive SMSG_QUEST_UPDATE_ADD_CREDIT (ops={dung_far_ops:?})"
    );
}
