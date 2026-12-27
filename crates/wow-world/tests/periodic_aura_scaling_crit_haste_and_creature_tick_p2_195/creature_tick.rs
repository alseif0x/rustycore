use super::*;

#[tokio::test]
async fn periodic_trigger_cast_id_obs_mod_power_funnel_mana_leech_power_burn_and_dot_kill_like_cpp()
{
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let player_guid = ObjectGuid::create_player(0, 95_002);
    let mob_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, MOB_ENTRY_DOT, 10);
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 416, 1);
    let handle = spawn_player(
        &canonical,
        player_guid,
        Position::new(0.0, 0.0, 0.0, 0.0),
        70,
    );
    spawn_creature(
        &canonical,
        mob_guid,
        MOB_ENTRY_DOT,
        Position::new(5.0, 0.0, 0.0, 0.0),
        10_000,
        10_000,
        0,
    );

    {
        let mut pet = Pet::new(player_guid, PetType::Summon);
        let u = pet.creature_mut().unit_mut();
        u.world_mut().object_mut().create(pet_guid);
        u.world_mut().object_mut().set_entry(416);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(Position::new(1.0, 0.0, 0.0, 0.0));
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_power_index(PowerType::Mana, Some(0));
        u.set_max_power(PowerType::Mana, 1_000);
        u.set_power(PowerType::Mana, 200);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.insert_map_object_record(MapObjectRecord::new_pet(pet).unwrap())
            .unwrap();
        map.get_typed_player_mut(player_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .control
            .set_pet_guid(pet_guid);
    }

    let (mut session, send_rx) =
        attach_session(&canonical, &registry, player_guid, handle, &stores);
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 100);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    // 1. `PERIODIC_TRIGGER_SPELL` & `PERIODIC_TRIGGER_SPELL_WITH_VALUE` emit non-empty `HighGuid::Cast`!
    let _ = SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|p| p.unit_mut().set_health(5_000));
    insert_unit_aura(
        &canonical,
        player_guid,
        0,
        SPELL_TRIGGER_AURA,
        player_guid,
        true,
        5_000,
        1,
        Some(aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL),
        0,
        0,
    );
    insert_unit_aura(
        &canonical,
        player_guid,
        1,
        SPELL_TRIGGER_WITH_VAL_AURA,
        player_guid,
        true,
        5_000,
        1,
        Some(aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL_WITH_VALUE),
        77,
        0,
    );
    let _ = drain_frames(&send_rx);
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let go_frames: Vec<(i32, ObjectGuid)> = drain_frames(&send_rx)
        .into_iter()
        .filter(|f| opcode_of(f) == ServerOpcodes::SpellGo as u16)
        .map(|f| read_spell_go_cast_id(&f))
        .collect();
    assert!(
        go_frames.len() >= 2,
        "both periodic trigger auras must emit SMSG_SPELL_GO"
    );
    for (sid, cid) in &go_frames {
        assert_eq!(*sid, SPELL_TRIGGERED_HEAL);
        assert!(!cid.is_empty(), "cast_id must NEVER be ObjectGuid::EMPTY");
        assert_eq!(cid.high_type(), HighGuid::Cast);
    }
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .unit()
            .data()
            .health,
        5_000 + 30 + 77
    );
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(0);
        p.unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(1);
    });

    // 2. `OBS_MOD_POWER` (`% max_power` + `POWER_ALL = 127` + permanent full-power skip).
    insert_unit_aura(
        &canonical,
        player_guid,
        2,
        SPELL_OBS_MOD_POWER_MANA,
        player_guid,
        true,
        -1,
        1,
        Some(aura_types::SPELL_AURA_OBS_MOD_POWER),
        5,
        PowerType::Mana as i32,
    );
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .unit()
            .get_power(PowerType::Mana),
        1_100
    );
    let _ = SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|p| p.unit_mut().set_power(PowerType::Mana, 2_000));
    let _ = drain_frames(&send_rx);
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    assert!(
        drain_frames(&send_rx)
            .iter()
            .all(|f| opcode_of(f) != ServerOpcodes::SpellPeriodicAuraLog as u16)
    );
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(2);
        p.unit_mut().set_display_power(PowerType::Rage);
    });
    insert_unit_aura(
        &canonical,
        player_guid,
        3,
        SPELL_OBS_MOD_POWER_ALL,
        player_guid,
        true,
        5_000,
        1,
        Some(aura_types::SPELL_AURA_OBS_MOD_POWER),
        10,
        POWER_ALL_LIKE_CPP,
    );
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .unit()
            .get_power(PowerType::Rage),
        200
    );
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(3);
        p.unit_mut().set_display_power(PowerType::Mana);
        p.unit_mut().set_power(PowerType::Mana, 1_000);
    });

    // 3. `PERIODIC_HEALTH_FUNNEL` (never kills caster: 40 HP -> 1 HP, heals mob by 39 * 2.0 = 78).
    let _ = SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|p| p.unit_mut().set_health(40));
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_creature_mut(mob_guid)
        .unwrap()
        .unit_mut()
        .set_health(5_000);
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_HEALTH_FUNNEL,
        mob_guid,
        triggered_meta(),
    )
    .await
    .unwrap();
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let (p_hp_f, m_hp_f) = {
        let g = canonical.lock().unwrap();
        let m = g.find_map(0, 0).unwrap().map();
        (
            m.get_typed_player(player_guid)
                .unwrap()
                .unit()
                .data()
                .health,
            m.get_typed_creature(mob_guid).unwrap().unit().data().health,
        )
    };
    assert_eq!(p_hp_f, 1, "Health Funnel must never kill caster");
    assert_eq!(m_hp_f, 5_078, "Health Funnel heals target by 39 * 2.0 = 78");

    // 4. `PERIODIC_MANA_LEECH` + Warlock Mana Feed (`32554`) to guardian pet.
    let _ = SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|p| p.unit_mut().set_health(10_000));
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_DRAIN_MANA_WARLOCK,
        mob_guid,
        triggered_meta(),
    )
    .await
    .unwrap();
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let (mob_mana, p_mana, pet_mana) = {
        let g = canonical.lock().unwrap();
        let m = g.find_map(0, 0).unwrap().map();
        (
            m.get_typed_creature(mob_guid)
                .unwrap()
                .unit()
                .get_power(PowerType::Mana),
            m.get_typed_player(player_guid)
                .unwrap()
                .unit()
                .get_power(PowerType::Mana),
            m.get_typed_pet(pet_guid)
                .unwrap()
                .creature()
                .unit()
                .get_power(PowerType::Mana),
        )
    };
    assert_eq!(mob_mana, 380);
    assert_eq!(p_mana, 1_120);
    assert_eq!(
        pet_mana, 260,
        "Warlock Mana Feed (32554) must grant 50% (60) mana to pet"
    );

    // 5. `POWER_BURN` (burns 100 mana -> deals 150 dmg with `SpellNonMeleeDamageLog` periodic=true).
    let mob_burn =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, MOB_ENTRY_DOT, 11);
    spawn_creature(
        &canonical,
        mob_burn,
        MOB_ENTRY_DOT,
        Position::new(6.0, 0.0, 0.0, 0.0),
        2_000,
        2_000,
        0,
    );
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_POWER_BURN,
        mob_burn,
        triggered_meta(),
    )
    .await
    .unwrap();
    let _ = drain_frames(&send_rx);
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let (burn_hp, burn_mana) = {
        let g = canonical.lock().unwrap();
        let c = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_burn)
            .unwrap();
        (c.unit().data().health, c.unit().get_power(PowerType::Mana))
    };
    assert_eq!(burn_mana, 400);
    assert_eq!(burn_hp, 1_850);
    assert!(
        drain_frames(&send_rx)
            .iter()
            .any(|f| opcode_of(f) == ServerOpcodes::SpellNonMeleeDamageLog as u16)
    );

    // 6. Lethal DoT kill via `tick_periodic_auras_and_finalize_kills_like_cpp` -> XP + quest credit + DeathState::Corpse.
    let quest_store = QuestStore::from_template_rows_like_cpp(vec![QuestTemplate {
        id: QUEST_KILL_DOT,
        quest_type: 2,
        quest_level: 70,
        quest_max_scaling_level: 80,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id: 0,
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
        log_title: "DoT Kill".into(),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives: vec![QuestObjective {
            id: 1,
            quest_id: QUEST_KILL_DOT,
            obj_type: 0,
            order: 0,
            storage_index: 0,
            object_id: MOB_ENTRY_DOT as i32,
            amount: 1,
            flags: 0,
            flags2: 0,
            progress_bar_weight: 0.0,
            description: "Slay mob with DoT".into(),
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
    }]);
    wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session)
        .quests
        .store = Some(Arc::new(quest_store));
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.gameplay_state_mut().quests.insert_status_like_cpp(
            QUEST_KILL_DOT,
            PlayerQuestStatusRecord {
                quest_id: QUEST_KILL_DOT,
                status: 3,
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: vec![0],
                slot: 0,
            },
        );
        p.gameplay_state_mut()
            .quests
            .set_objective_counts_for_quest_like_cpp(QUEST_KILL_DOT, vec![0]);
    });
    let mob_kill =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, MOB_ENTRY_DOT, 12);
    spawn_creature(
        &canonical,
        mob_kill,
        MOB_ENTRY_DOT,
        Position::new(7.0, 0.0, 0.0, 0.0),
        400,
        400,
        0,
    );
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_LETHAL_DOT,
        mob_kill,
        triggered_meta(),
    )
    .await
    .unwrap();
    tick_periodic_auras_and_finalize_kills_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let (killed_state, player_xp, quest_count) = {
        let g = canonical.lock().unwrap();
        let m = g.find_map(0, 0).unwrap().map();
        let c = m.get_typed_creature(mob_kill).unwrap();
        let p = m.get_typed_player(player_guid).unwrap();
        let qcount = p
            .gameplay_state()
            .quests
            .status_like_cpp(QUEST_KILL_DOT)
            .and_then(|r| r.objective_counts.first().copied())
            .unwrap_or(0);
        (c.unit().death_state(), p.active_data().xp, qcount)
    };
    assert_eq!(
        killed_state,
        DeathState::Corpse,
        "Lethal DoT kill must transition creature to DeathState::Corpse"
    );
    assert!(
        player_xp > 0,
        "Lethal DoT kill must award creature XP (got {player_xp})"
    );
    assert_eq!(
        quest_count, 1,
        "Lethal DoT kill must award QUEST_OBJECTIVE_MONSTER kill credit"
    );
}

#[test]
fn map_wide_creature_periodic_aura_tick_broadcasts_and_deduplicates_like_cpp() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let observer_guid = ObjectGuid::create_player(0, 95_010);
    let handle = spawn_player(
        &canonical,
        observer_guid,
        Position::new(0.0, 0.0, 0.0, 0.0),
        80,
    );
    let (_session, send_rx) = attach_session(&canonical, &registry, observer_guid, handle, &stores);

    let healer_mob = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 95_810, 1);
    let victim_mob = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 95_811, 2);
    let player_dot_mob = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 95_812, 3);
    spawn_creature(
        &canonical,
        healer_mob,
        95_810,
        Position::new(5.0, 0.0, 0.0, 0.0),
        1_000,
        600,
        0,
    );
    spawn_creature(
        &canonical,
        victim_mob,
        95_811,
        Position::new(6.0, 0.0, 0.0, 0.0),
        250,
        250,
        0,
    );
    spawn_creature(
        &canonical,
        player_dot_mob,
        95_812,
        Position::new(7.0, 0.0, 0.0, 0.0),
        1_000,
        1_000,
        0,
    );

    insert_unit_aura(
        &canonical,
        healer_mob,
        0,
        SPELL_CREATURE_HOT,
        healer_mob,
        true,
        6_000,
        1,
        Some(aura_types::SPELL_AURA_PERIODIC_HEAL),
        150,
        0,
    );
    insert_unit_aura(
        &canonical,
        healer_mob,
        1,
        SPELL_OBS_MOD_POWER_MANA,
        healer_mob,
        true,
        6_000,
        1,
        Some(aura_types::SPELL_AURA_OBS_MOD_POWER),
        5,
        PowerType::Mana as i32,
    );
    insert_unit_aura(
        &canonical,
        victim_mob,
        0,
        SPELL_CREATURE_DOT,
        healer_mob,
        false,
        6_000,
        1,
        Some(aura_types::SPELL_AURA_PERIODIC_DAMAGE),
        300,
        0,
    );
    // Online player-cast DoT on player_dot_mob MUST be skipped by map-wide ticker!
    insert_unit_aura(
        &canonical,
        player_dot_mob,
        0,
        SPELL_CREATURE_DOT,
        observer_guid,
        false,
        6_000,
        1,
        Some(aura_types::SPELL_AURA_PERIODIC_DAMAGE),
        300,
        0,
    );
    let _ = drain_frames(&send_rx);

    let catalogs = CreatureTextCatalogsLikeCpp {
        spell_store: Some(Arc::clone(&stores.spell)),
        ..Default::default()
    };
    let delivered = tick_creature_periodic_auras_on_maps_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &|_| None,
        1_000,
    );
    assert!(
        delivered >= 5,
        "map-wide ticker must broadcast health updates and periodic logs (got {delivered})"
    );

    let (healer_hp, healer_mana, victim_hp, victim_state, player_mob_hp) = {
        let g = canonical.lock().unwrap();
        let m = g.find_map(0, 0).unwrap().map();
        let h = m.get_typed_creature(healer_mob).unwrap();
        let v = m.get_typed_creature(victim_mob).unwrap();
        let pm = m.get_typed_creature(player_dot_mob).unwrap();
        (
            h.unit().data().health,
            h.unit().get_power(PowerType::Mana),
            v.unit().data().health,
            v.unit().death_state(),
            pm.unit().data().health,
        )
    };
    assert_eq!(healer_hp, 750);
    assert_eq!(healer_mana, 550);
    assert_eq!(victim_hp, 0);
    assert_eq!(victim_state, DeathState::JustDied);
    assert_eq!(
        player_mob_hp, 1_000,
        "online player-cast DoT must NOT be double-ticked"
    );

    let periodic_logs: Vec<_> = drain_frames(&send_rx)
        .into_iter()
        .filter(|f| opcode_of(f) == ServerOpcodes::SpellPeriodicAuraLog as u16)
        .map(|f| read_periodic_log_effect(&f))
        .collect();
    assert_eq!(periodic_logs.len(), 3);
    assert!(
        periodic_logs
            .iter()
            .all(|(target, _, _, _, _, _)| *target != player_dot_mob)
    );
}
