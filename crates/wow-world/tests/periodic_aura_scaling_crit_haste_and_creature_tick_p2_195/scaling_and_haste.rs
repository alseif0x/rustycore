use super::*;

#[tokio::test]
async fn periodic_spellpower_ap_crit_haste_armor_aoe_ceil_and_tick_immune_like_cpp() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let player_guid = ObjectGuid::create_player(0, 95_001);
    let mob_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, MOB_ENTRY_DOT, 1);
    let handle = spawn_player(
        &canonical,
        player_guid,
        Position::new(0.0, 0.0, 0.0, 0.0),
        80,
    );
    spawn_creature(
        &canonical,
        mob_guid,
        MOB_ENTRY_DOT,
        Position::new(5.0, 0.0, 0.0, 0.0),
        10_000,
        10_000,
        5_000,
    );
    let (mut session, send_rx) =
        attach_session(&canonical, &registry, player_guid, handle, &stores);
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    // Seed SpellPower (+200), AttackPower (1000), and 100% spell crit.
    {
        let mut guard = canonical.lock().unwrap();
        let p = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        let mut stats = *p.effective_combat_stats_like_cpp();
        stats.spell_power = 200;
        stats.mod_damage_done_pos = [0, 200, 200, 200, 200, 200, 200];
        stats.mod_damage_done_percent = [1.0; 7];
        stats.mod_healing_done_pos = 200;
        stats.mod_healing_done_percent = 1.0;
        stats.attack_power = 1_000;
        stats.spell_crit_pct = [100.0; 7];
        p.replace_effective_combat_stats_like_cpp(stats);
        p.unit_mut().set_health(5_000);
    }

    // 1. SpellPower (+200 * 0.5 = +100 -> 200) + WotLK 1.5x Periodic Crit (`SPELL_ATTR8_PERIODIC_CAN_CRIT`, 1.5x -> 300, crit=true).
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_SP_CRIT_DOT,
        mob_guid,
        triggered_meta(),
    )
    .await
    .unwrap();
    let _ = drain_frames(&send_rx);
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let mob_hp = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(mob_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(
        mob_hp,
        10_000 - 300,
        "DoT must apply SP (+100) and WotLK 1.5x periodic crit -> 300 dmg"
    );
    let crit_log = drain_frames(&send_rx)
        .into_iter()
        .find(|f| opcode_of(f) == ServerOpcodes::SpellPeriodicAuraLog as u16)
        .map(|f| read_periodic_log_effect(&f))
        .expect("periodic log");
    assert_eq!(crit_log.3, 300);
    assert!(
        crit_log.5,
        "SMSG_SPELL_PERIODIC_AURA_LOG crit bit must be true"
    );

    // 2. `SPELL_ATTR2_CANT_CRIT` suppresses periodic crit even with 100% crit & ATTR8_PERIODIC_CAN_CRIT.
    let mob2 = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, MOB_ENTRY_DOT, 2);
    spawn_creature(
        &canonical,
        mob2,
        MOB_ENTRY_DOT,
        Position::new(6.0, 0.0, 0.0, 0.0),
        10_000,
        10_000,
        0,
    );
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_CANT_CRIT_DOT,
        mob2,
        triggered_meta(),
    )
    .await
    .unwrap();
    let _ = drain_frames(&send_rx);
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let mob2_hp = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(mob2)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(
        mob2_hp,
        10_000 - 100,
        "SPELL_ATTR2_CANT_CRIT must prevent periodic crit"
    );
    let no_crit_log = drain_frames(&send_rx)
        .into_iter()
        .filter(|f| opcode_of(f) == ServerOpcodes::SpellPeriodicAuraLog as u16)
        .map(|f| read_periodic_log_effect(&f))
        .find(|(_, sid, _, _, _, _)| *sid == SPELL_CANT_CRIT_DOT)
        .expect("cant-crit periodic log");
    assert!(!no_crit_log.5);

    // 3. Periodic HoT with SpellPower (+200 * 0.5 = +100 -> 200) + WotLK 1.5x Periodic Crit (-> 300).
    insert_unit_aura(
        &canonical,
        player_guid,
        0,
        SPELL_SP_HOT,
        player_guid,
        true,
        6_000,
        1,
        Some(aura_types::SPELL_AURA_PERIODIC_HEAL),
        100,
        0,
    );
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let p_hp = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(
        p_hp, 5_300,
        "HoT must apply SpellPower (+100) and WotLK 1.5x periodic crit -> +300 HP"
    );
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(0);
    });

    // 4. Periodic Haste (`SpellModOp::Period = -500`, `mod_casting_speed = 0.5` -> 750ms),
    //    Melee Haste (`mod_haste = 0.5` -> 1000ms), and `SPELL_ATTR5_EXTRA_INITIAL_PERIOD` (1ms immediate tick).
    {
        let mut guard = canonical.lock().unwrap();
        let p = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.unit_mut().set_mod_casting_speed_like_cpp(0.5);
        p.unit_mut().set_mod_haste_like_cpp(0.5);
    }
    insert_unit_aura(
        &canonical,
        player_guid,
        1,
        SPELL_PERIOD_MOD_TALENT,
        player_guid,
        true,
        -1,
        1,
        None,
        -500,
        SpellModOp::Period as i32,
    );
    let mob3 = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, MOB_ENTRY_DOT, 3);
    spawn_creature(
        &canonical,
        mob3,
        MOB_ENTRY_DOT,
        Position::new(7.0, 0.0, 0.0, 0.0),
        10_000,
        10_000,
        0,
    );
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_HASTED_SPELL_DOT,
        mob3,
        triggered_meta(),
    )
    .await
    .unwrap();
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_HASTED_MELEE_DOT,
        mob3,
        triggered_meta(),
    )
    .await
    .unwrap();
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_EXTRA_INIT_DOT,
        mob3,
        triggered_meta(),
    )
    .await
    .unwrap();
    tick_periodic_auras_like_cpp(&mut session, 1, &item_gen, &spawns).await;
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob3)
            .unwrap()
            .unit()
            .data()
            .health,
        10_000 - 25
    );
    tick_periodic_auras_like_cpp(&mut session, 750, &item_gen, &spawns).await;
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob3)
            .unwrap()
            .unit()
            .data()
            .health,
        10_000 - 25 - 50
    );
    tick_periodic_auras_like_cpp(&mut session, 250, &item_gen, &spawns).await;
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob3)
            .unwrap()
            .unit()
            .data()
            .health,
        10_000 - 25 - 50 - 50 - 25
    );

    // 5. Physical DoT armor mitigation vs Bleed armor bypass + AP scaling (200 + 1000*0.1 = 300).
    let mob_armored =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, MOB_ENTRY_DOT, 4);
    spawn_creature(
        &canonical,
        mob_armored,
        MOB_ENTRY_DOT,
        Position::new(8.0, 0.0, 0.0, 0.0),
        10_000,
        10_000,
        15_232,
    );
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_PHYS_ARMOR_DOT,
        mob_armored,
        triggered_meta(),
    )
    .await
    .unwrap();
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let phys_dmg = 10_000
        - canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_armored)
            .unwrap()
            .unit()
            .data()
            .health;
    assert!(
        phys_dmg > 0 && phys_dmg < 120,
        "Physical non-bleed DoT must be mitigated by armor (got {phys_dmg})"
    );

    let mob_bleed =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, MOB_ENTRY_DOT, 5);
    spawn_creature(
        &canonical,
        mob_bleed,
        MOB_ENTRY_DOT,
        Position::new(9.0, 0.0, 0.0, 0.0),
        10_000,
        10_000,
        15_232,
    );
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_BLEED_DOT,
        mob_bleed,
        triggered_meta(),
    )
    .await
    .unwrap();
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let bleed_dmg = 10_000
        - canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_bleed)
            .unwrap()
            .unit()
            .data()
            .health;
    assert_eq!(
        bleed_dmg, 300,
        "Bleed DoT must bypass armor and scale with AP -> 300"
    );

    // 6. AoE Avoidance (-50%), `ceil` on `PERIODIC_DAMAGE_PERCENT` (ceil(10.5) = 11), and school/isolated `SendTickImmune`.
    let mob_aoe = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, MOB_ENTRY_DOT, 6);
    spawn_creature(
        &canonical,
        mob_aoe,
        MOB_ENTRY_DOT,
        Position::new(10.0, 0.0, 0.0, 0.0),
        105,
        105,
        0,
    );
    insert_unit_aura(
        &canonical,
        mob_aoe,
        20,
        SPELL_AOE_AVOID_BUFF,
        mob_aoe,
        true,
        -1,
        1,
        Some(aura_types::SPELL_AURA_MOD_AOE_DAMAGE_AVOIDANCE),
        -50,
        0x7F,
    );
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_AOE_DOT,
        mob_aoe,
        triggered_meta(),
    )
    .await
    .unwrap();
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_PCT_CEIL_DOT,
        mob_aoe,
        triggered_meta(),
    )
    .await
    .unwrap();
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_aoe)
            .unwrap()
            .unit()
            .data()
            .health,
        105 - 50 - 11
    );

    insert_unit_aura(
        &canonical,
        mob_aoe,
        21,
        SPELL_SCHOOL_IMMUNE_BUFF,
        mob_aoe,
        true,
        -1,
        1,
        Some(aura_types::SPELL_AURA_SCHOOL_IMMUNITY),
        0,
        0x20,
    );
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_creature_mut(mob_aoe)
        .unwrap()
        .unit_mut()
        .add_unit_state(UnitState::ISOLATED.bits());
    let _ = drain_frames(&send_rx);
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let immune_frames: Vec<_> = drain_frames(&send_rx)
        .into_iter()
        .filter(|f| opcode_of(f) == ServerOpcodes::SpellOrDamageImmune as u16)
        .collect();
    assert!(
        !immune_frames.is_empty(),
        "Immune/isolated periodic tick must emit SMSG_SPELL_OR_DAMAGE_IMMUNE"
    );
    assert_eq!(
        immune_frames[0][immune_frames[0].len() - 1],
        0x80,
        "is_periodic bit must be set"
    );
}
