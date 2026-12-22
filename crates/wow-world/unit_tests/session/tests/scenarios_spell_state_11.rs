//! Session scenarios exercising represented spell-state responsibilities.
//!
//! Split out of `session_tests.rs` under #626. The root retains the shared
//! replacement-spell fixture; children group ownership and effect behavior.

use super::*;

#[path = "scenarios_spell_state_11/reputation.rs"]
mod reputation;
#[path = "scenarios_spell_state_11/spell_damage_base.rs"]
mod spell_damage_base;
#[path = "scenarios_spell_state_11/spell_damage_modifiers.rs"]
mod spell_damage_modifiers;
#[path = "scenarios_spell_state_11/spell_healing.rs"]
mod spell_healing;
#[path = "scenarios_spell_state_11/spell_state_ownership.rs"]
mod spell_state_ownership;

/// The represented replacement runtime this scenario installs and expects.
fn replacement_spell_runtime_like_cpp(
    replacement_row: wow_entities::PlayerKnownSpellRecord,
) -> wow_entities::PlayerSpellRuntimeState {
    let mut state = wow_entities::PlayerSpellRuntimeState::default();
    state.install_acquisition_snapshot_like_cpp(
        wow_entities::PlayerSpellAcquisitionSnapshotLikeCpp {
            known_spells: vec![900],
            rows: BTreeMap::from([(900, replacement_row)]),
            trait_definition_ids: BTreeMap::from([(900, 11)]),
            override_spells: BTreeMap::from([(800, BTreeSet::from([900]))]),
            ..Default::default()
        },
    );
    state
}

#[tokio::test]
async fn represented_spellclick_executes_owner_original_caster_when_owner_is_clicker_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let manager = shared_map_manager();
    let canonical = Arc::clone(&manager);
    let player_guid = ObjectGuid::create_player(1, 42);
    let creature_guid = test_creature_guid(229);
    let spell_id = 910_i32;

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "Tester".to_string(),
        Position::new(10.0, 0.0, 0.0, 0.0),
        571,
        1,
        1,
        80,
        0,
    ));
    // C++ always casts from a Player that is resident on the canonical map,
    // and login adopts its handle. The cast identity allocator fails closed
    // without both, so the fixture installs them like production does.
    add_canonical_test_player_on_map(
        &canonical,
        player_guid,
        Position::new(10.0, 0.0, 0.0, 0.0),
        571,
        0,
    );
    assert!(s12::adopt_player(&mut session));
    session
        .core
        .client_visible_guids_like_cpp
        .insert(creature_guid);
    session.set_canonical_map_manager(manager.clone());
    reg_creature(
        &mut session,
        571,
        Position::new(12.0, 0.0, 0.0, 0.0),
        test_creature_create_data(creature_guid, 9004, 40),
        3,
        5,
        20.0,
        0,
        0,
        0,
        0,
        None,
        0,
        0,
        0,
        0,
        -1,
    );
    add_canonical_test_creature_on_map_with_world_state_and_owner(
        &canonical,
        creature_guid,
        9004,
        Position::new(12.0, 0.0, 0.0, 0.0),
        UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32,
        571,
        0,
        true,
        Some(player_guid),
    );
    // The fixture's registered creature carries 40 health, so the one
    // incarnation carries it too instead of the canonical placeholder's 100
    // (F6-7 R7a: the gate applies the legacy representation to the canonical one).
    shape_canonical_test_incarnation_like_cpp(&canonical, creature_guid, 571, 0, |creature| {
        creature.unit_mut().set_max_health(40);
        creature.unit_mut().set_health(40);
    });
    adopt_canonical_test_incarnation_like_cpp(
        &manager,
        &canonical,
        creature_guid,
        (571, 0),
        (571, 0),
    );
    session.set_condition_store(Arc::new(ConditionEntriesByTypeStore::default()));
    session.set_npc_spell_click_store(Arc::new(NpcSpellClickStoreLikeCpp::from_rows_like_cpp(
        [wow_data::NpcSpellClickRowLikeCpp {
            npc_entry: 9004,
            spell_id: u32::try_from(spell_id).unwrap(),
            cast_flags: NPC_CLICK_CAST_CASTER_CLICKER_LIKE_CPP
                | NPC_CLICK_CAST_ORIG_CASTER_OWNER_LIKE_CPP,
            user_type: wow_data::SPELL_CLICK_USER_ANY_LIKE_CPP,
        }],
        |entry| entry == 9004,
        |spell| spell == u32::try_from(spell_id).unwrap(),
    )));
    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(
        spell_id,
        wow_data::SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 7,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: Vec::new(),
        },
    );
    session.set_spell_store(Arc::new(spell_store));

    let plan = spell_click_plan(&session, creature_guid);
    assert_eq!(
        plan.casts[0].original_caster,
        RepresentedSpellClickUnitRefLikeCpp::Owner
    );
    let outcome = exec_spell_click_plan(&mut session, creature_guid, &plan).await;

    assert_eq!(
        outcome,
        RepresentedSpellClickExecutionOutcomeLikeCpp {
            planned_casts: 1,
            executed_casts: 1,
            ai_on_spell_click_represented: true,
            ..Default::default()
        },
        "C++ GetOwnerGUID resolves to the clicker here, so Rust can use the player-caster rail without faking original caster"
    );
    let manager = manager.lock().unwrap();
    let world_creature = manager.find_creature(571, 0, creature_guid).unwrap();
    assert_eq!(world_creature.current_hp(), 33);
    assert_eq!(
        world_creature
            .creature
            .ai_ownership()
            .last_spell_click_inform,
        Some(wow_entities::CreatureSpellClickInform {
            clicker: player_guid,
            spell_click_handled: true,
        })
    );
    drop(manager);
    assert_eq!(
        drain_server_opcodes(&send_rx),
        vec![
            ServerOpcodes::SpellGo,
            ServerOpcodes::SpellNonMeleeDamageLog,
            ServerOpcodes::UpdateObject,
        ]
    );
}
#[tokio::test]
async fn represented_spellclick_preserves_owner_original_caster_for_other_owner_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 42);
    let other_owner_guid = ObjectGuid::create_player(1, 99);
    let creature_guid = test_creature_guid(230);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid, "Tester".to_string(), Position::new(10.0, 0.0, 0.0, 0.0), 571, 1, 1, 80, 0,
    ));
    add_canonical_test_player_on_map(&canonical, player_guid, Position::new(10.0, 0.0, 0.0, 0.0), 571, 0);
    assert!(s12::adopt_player(&mut session));
    add_canonical_test_creature_on_map_with_world_state_and_owner(
        &canonical, creature_guid, 9005, Position::new(12.0, 0.0, 0.0, 0.0),
        UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32, 571, 0, true, Some(other_owner_guid),
    );
    session.set_condition_store(Arc::new(ConditionEntriesByTypeStore::default()));
    session.set_npc_spell_click_store(Arc::new(NpcSpellClickStoreLikeCpp::from_rows_like_cpp(
        [wow_data::NpcSpellClickRowLikeCpp {
            npc_entry: 9005, spell_id: 911,
            cast_flags: NPC_CLICK_CAST_CASTER_CLICKER_LIKE_CPP | NPC_CLICK_CAST_ORIG_CASTER_OWNER_LIKE_CPP,
            user_type: wow_data::SPELL_CLICK_USER_ANY_LIKE_CPP,
        }],
        |entry| entry == 9005, |spell| spell == 911,
    )));
    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(911, wow_data::SpellInfo {
        spell_id: 911, cast_time_ms: 0, cooldown_ms: 0, recovery_time_ms: 0,
        effect_type: wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
        effect_base_points: 7, effect_bonus_coefficient: 0.0, aura_type: None,
        display_flags: 0, requires_spell_focus: 0, power_costs: Vec::new(), effects: Vec::new(),
    });
    session.set_spell_store(Arc::new(spell_store));

    let plan = spell_click_plan(&session, creature_guid);
    let outcome = exec_spell_click_plan(&mut session, creature_guid, &plan).await;
    assert_eq!(outcome, RepresentedSpellClickExecutionOutcomeLikeCpp {
        planned_casts: 1, executed_casts: 1, ai_on_spell_click_represented: true, ..Default::default()
    });
    assert!(!drain_server_packet_bytes(&send_rx).is_empty());
}
#[test]
fn represented_unit_values_update_filters_spellclick_npc_flags_delta_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 42);
    let creature_guid = test_creature_guid(125);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "Tester".to_string(),
        Position::new(10.0, 0.0, 0.0, 0.0),
        571,
        1,
        1,
        80,
        0,
    ));
    session.set_condition_store(Arc::new(ConditionEntriesByTypeStore::default()));
    session.set_npc_spell_click_store(Arc::new(NpcSpellClickStoreLikeCpp::from_rows_like_cpp(
        [],
        |entry| entry == 705,
        |_| false,
    )));
    add_canonical_test_creature(
        &canonical,
        creature_guid,
        705,
        Position::new(12.0, 0.0, 0.0, 0.0),
        (UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32) | wow_constants::unit::NPCFlags1::GOSSIP.bits(),
    );

    let mut mask = UpdateMask::new(UNIT_DATA_BITS);
    mask.set(113);
    mask.set(114);
    mask.set(115);
    let mut values = UnitDataValues::default();
    values.npc_flags = [
        (UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32) | wow_constants::unit::NPCFlags1::GOSSIP.bits(),
        0xA5A5_0001,
    ];
    let update = UnitValuesUpdate {
        changed_object_type_mask: 1 << TYPEID_UNIT,
        object_data: None,
        unit_data: Some(UnitDataUpdate {
            mask,
            values,
            aura_state: 0,
            aura_state_per_caster: Vec::new(),
        }),
    };

    let packet = wow_world_quest::unit_update_publication::represented_unit_values_update_to_update_object_like_cpp(&session, creature_guid, 571, &update)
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
