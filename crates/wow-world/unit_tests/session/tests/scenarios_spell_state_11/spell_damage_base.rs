//! Spell damage setup and base-calculation scenarios.

use super::*;
use crate::handlers::test_support::session_helpers::mutate_canonical_player;

fn install_always_hit_spell(session: &mut WorldSession, info: wow_data::SpellInfo) {
    let mut spell_store = wow_data::SpellStore::new();
    let mut attrs = [0u32; 15];
    attrs[7] = wow_data::spell::attributes::SPELL_ATTR7_NO_ATTACK_MISS;
    spell_store.insert_spell_misc_attributes_like_cpp(info.spell_id, attrs);
    spell_store.insert(info.spell_id, info);
    session.set_spell_store(Arc::new(spell_store));
}

fn spell_info(
    spell_id: i32,
    effect_type: u32,
    effect_base_points: i32,
    effect_bonus_coefficient: f32,
    effects: Vec<wow_data::SpellEffectInfo>,
) -> wow_data::SpellInfo {
    wow_data::SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type,
        effect_base_points,
        effect_bonus_coefficient,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects,
    }
}

#[tokio::test]
async fn spell_effect_school_damage_negative_amount_is_noop_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let manager = shared_map_manager();
    let spell_id = 723_i32;
    let guid = test_creature_guid(18_011);
    session.core.player_guid = Some(ObjectGuid::create_player(1, 54));
    let manager = session
        .core
        .canonical_map_manager
        .clone()
        .unwrap_or_else(|| manager.clone());
    register_test_creature(&mut session, manager.clone(), guid, 40);
    install_always_hit_spell(
        &mut session,
        spell_info(
            spell_id,
            wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            -10,
            0.0,
            Vec::new(),
        ),
    );

    exec_spell(&mut session, spell_id, guid)
        .await
        .expect("negative represented damage should execute as C++ no-op effect");

    let manager = manager.lock().unwrap();
    assert_eq!(manager.find_creature(0, 0, guid).unwrap().current_hp(), 40);
    assert_eq!(drain_server_opcodes(&send_rx), vec![ServerOpcodes::SpellGo]);
}
#[tokio::test]
async fn spell_direct_heal_and_damage_use_spell_effect_rows_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let manager = shared_map_manager();
    let spell_id = 724_i32;
    let guid = test_creature_guid(18_012);
    session.core.player_guid = Some(ObjectGuid::create_player(1, 55));
    session.core.client_visible_guids_like_cpp.insert(guid);
    let manager = session
        .core
        .canonical_map_manager
        .clone()
        .unwrap_or_else(|| manager.clone());
    register_test_creature(&mut session, manager.clone(), guid, 40);

    install_always_hit_spell(
        &mut session,
        spell_info(
            spell_id,
            0,
            0,
            0.0,
            vec![
                wow_data::SpellEffectInfo {
                    effect_index: 0,
                    effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    effect_base_points: 7,
                    ..Default::default()
                },
                wow_data::SpellEffectInfo {
                    effect_index: 1,
                    effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL,
                    effect_base_points: 5,
                    ..Default::default()
                },
            ],
        ),
    );

    exec_spell(&mut session, spell_id, guid)
        .await
        .expect("represented direct effects should execute per SpellEffectInfo row");

    let manager = manager.lock().unwrap();
    assert_eq!(
        manager.find_creature(0, 0, guid).unwrap().current_hp(),
        38,
        "C++ HandleEffects executes damage and heal rows in effect order"
    );
    assert_eq!(
        drain_server_opcodes(&send_rx),
        vec![
            ServerOpcodes::SpellGo,
            ServerOpcodes::SpellNonMeleeDamageLog,
            ServerOpcodes::UpdateObject,
            ServerOpcodes::SpellHealLog,
            ServerOpcodes::UpdateObject,
        ]
    );
}
#[tokio::test]
async fn spell_school_damage_applies_spell_power_coefficient_like_cpp() {
    let (mut session, _, _) = make_session();
    let manager = shared_map_manager();
    let spell_id = 725_i32;
    let guid = test_creature_guid(18_013);
    session.core.player_guid = Some(ObjectGuid::create_player(1, 56));
    session.core.client_visible_guids_like_cpp.insert(guid);
    crate::canonical_player_access::install_canonical_player_owner_for_test(&mut session, 0, 0);
    let manager = session
        .core
        .canonical_map_manager
        .clone()
        .unwrap_or_else(|| manager.clone());
    register_test_creature(&mut session, manager.clone(), guid, 1_000);
    // `GetBaseSpellPowerBonus()` 100 and the four stats the flat term can read.
    mutate_canonical_player(&session, |player| {
        player.replace_effective_combat_stats_like_cpp(
            wow_entities::PlayerEffectiveCombatStatsLikeCpp {
                spell_power: 100,
                stats: [10, 10, 10, 40, 30],
                ..Default::default()
            },
        );
    })
    .expect("canonical player owner");

    session.set_spell_misc_store(Arc::new(wow_data::SpellMiscStore::from_entries([
        wow_data::SpellMiscEntry {
            id: spell_id as u32,
            spell_id: spell_id as u32,
            school_mask: 1 << 1, // Holy.
            ..Default::default()
        },
    ])));
    install_always_hit_spell(
        &mut session,
        spell_info(
            spell_id,
            0,
            0,
            0.5, // `SpellEffectInfo::BonusCoefficient` in C++.
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 100,
                ..Default::default()
            }],
        ),
    );

    exec_spell(&mut session, spell_id, guid)
        .await
        .expect("represented school damage should scale with spell power");

    let current_hp = manager
        .lock()
        .unwrap()
        .find_creature(0, 0, guid)
        .unwrap()
        .current_hp();
    assert_eq!(
        current_hp, 850,
        "C++ SpellDamageBonusDone adds the advertised benefit times the coefficient"
    );
}

#[tokio::test]
async fn spell_school_damage_uses_max_damage_done_percent_like_cpp() {
    let (mut session, _, _) = make_session();
    let manager = shared_map_manager();
    let spell_id = 726_i32;
    let guid = test_creature_guid(18_014);
    session.core.player_guid = Some(ObjectGuid::create_player(1, 57));
    session.core.client_visible_guids_like_cpp.insert(guid);
    crate::canonical_player_access::install_canonical_player_owner_for_test(&mut session, 0, 0);
    let manager = session
        .core
        .canonical_map_manager
        .clone()
        .unwrap_or_else(|| manager.clone());
    register_test_creature(&mut session, manager.clone(), guid, 1_000);
    mutate_canonical_player(&session, |player| {
        player.replace_effective_combat_stats_like_cpp(
            wow_entities::PlayerEffectiveCombatStatsLikeCpp {
                mod_damage_done_percent: [1.0, 1.5, 2.5, 1.0, 1.0, 1.0, 1.0],
                ..Default::default()
            },
        );
    })
    .expect("canonical player owner");

    session.set_spell_misc_store(Arc::new(wow_data::SpellMiscStore::from_entries([
        wow_data::SpellMiscEntry {
            id: spell_id as u32,
            spell_id: spell_id as u32,
            school_mask: (1 << 1) | (1 << 2), // Holy | fire.
            ..Default::default()
        },
    ])));
    install_always_hit_spell(
        &mut session,
        spell_info(
            spell_id,
            0,
            0,
            0.0,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 100,
                ..Default::default()
            }],
        ),
    );

    exec_spell(&mut session, spell_id, guid)
        .await
        .expect("represented school damage should use the school percentage");

    let current_hp = manager
        .lock()
        .unwrap()
        .find_creature(0, 0, guid)
        .unwrap()
        .current_hp();
    assert_eq!(current_hp, 750);
}
