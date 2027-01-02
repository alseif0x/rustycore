// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Passive talent aura application, prior-rank replacement, reset removal, and
//! immediate derived-stat recalculation tests (C++ `Player::AddSpell`,
//! `Player::RemoveSpell`, `SpellAuraEffects.cpp`).

use super::*;

fn make_passive_aura_spell_like_cpp(
    spell_id: i32,
    aura_type: i32,
    misc_value_1: i32,
    amount: i32,
) -> wow_data::SpellInfo {
    wow_data::SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_base_points: amount,
        effect_bonus_coefficient: 0.0,
        aura_type: Some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![wow_data::SpellEffectInfo {
            effect_index: 0,
            effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            effect_aura: aura_type,
            effect_base_points: amount,
            effect_misc_value_1: misc_value_1,
            ..Default::default()
        }],
    }
}

fn packet_has_server_opcode(raw: &[u8], expected: wow_constants::ServerOpcodes) -> bool {
    raw.len() >= 2 && u16::from_le_bytes([raw[0], raw[1]]) == expected as u16
}

fn setup_level80_warrior_talent_stat_session_like_cpp(
    guid_low: i64,
    talents: Vec<wow_data::TalentEntry>,
    spell_store: wow_data::SpellStore,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
    wow_data::TalentTabStore,
) {
    let (mut session, send_rx) = make_session_with_send_capacity(64);
    let player_guid = ObjectGuid::create_player(1, guid_low);
    session.set_player_guid(Some(player_guid));
    set_loaded_identity(&mut session, 1, 6, 1, 80, 0);
    session.set_player_stats(Arc::new(wow_data::PlayerStatsStore::from_entries([(
        (6, 1, 80),
        wow_data::PlayerLevelStats {
            strength: 189,
            agility: 109,
            stamina: 169,
            intellect: 32,
            spirit: 62,
            base_mana: 0,
        },
    )])));
    session.set_chr_classes_store(Arc::new(
        wow_data::character_progression::ChrClassesStore::from_entries([{
            let mut entry = wow_data::character_progression::ChrClassesEntry::default();
            entry.id = 1;
            entry.attack_power_per_strength = 2;
            entry
        }]),
    ));
    crate::canonical_player_access::install_canonical_player_owner_for_test(&mut session, 1, 0);
    set_loaded_identity(&mut session, 1, 6, 1, 80, 0);
    assert!(
        mutate_canonical_player(&session, |player| {
            player.unit_mut().set_can_parry_like_cpp(true);
            player.unit_mut().set_can_block_like_cpp(true);
        })
        .is_some()
    );
    let talent_tabs =
        install_test_talent_entries_with_spell_store_like_cpp(&mut session, talents, spell_store);
    mark_talents_loaded(&mut session);
    set_player_char_points(&mut session, 71);
    session.set_state(crate::session::SessionState::LoggedIn);
    let _ = session.send_stat_update();
    let _ = drain_sent_packets(&send_rx);
    (session, send_rx, player_guid, talent_tabs)
}

#[tokio::test]
async fn learn_passive_parry_talent_applies_aura_replaces_prior_rank_and_publishes_parry_stat_like_cpp()
 {
    // Real Warrior Deflection (talent 130, spells 16462..=16466): +1%..+5% Parry.
    let mut deflection = test_talent_entry_like_cpp(130, 0, 16_462);
    deflection.spell_rank = [16_462, 16_463, 16_464, 16_465, 16_466, 0, 0, 0, 0];

    let mut spell_store = crate::selected_spell_fixtures::canonical_spell_store([
        (16_462, 0),
        (16_463, 0),
        (16_464, 0),
        (16_465, 0),
        (16_466, 0),
    ]);
    let mut passive_attrs = [0_u32; 15];
    passive_attrs[0] = wow_data::spell::attributes::SPELL_ATTR0_PASSIVE;
    for (idx, spell_id) in [16_462, 16_463, 16_464, 16_465, 16_466]
        .into_iter()
        .enumerate()
    {
        spell_store.insert(
            spell_id,
            make_passive_aura_spell_like_cpp(
                spell_id,
                wow_data::spell::aura_types::SPELL_AURA_MOD_PARRY_PERCENT,
                0,
                (idx + 1) as i32,
            ),
        );
        spell_store.insert_spell_misc_attributes_like_cpp(spell_id, passive_attrs);
    }

    let (mut session, send_rx, _player_guid, talent_tabs) =
        setup_level80_warrior_talent_stat_session_like_cpp(91_301, vec![deflection], spell_store);

    let parry_pct = |session: &WorldSession| {
        canonical_effective_combat_stats(session)
            .expect("canonical warrior stats")
            .parry_pct
    };
    assert_eq!(parry_pct(&session), 5.0);

    // Learn Deflection Rank 1/5 (rank index 0 -> +1% Parry => 6.0%) without manual stat refresh.
    wow_world_spell::handle_learn_talent(&mut session, &talent_tabs, learn_talent_packet(130, 0))
        .await;
    let rank1_packets = drain_sent_packets(&send_rx);
    assert!(
        visible_aura_slot_for_spell(&session, 16_462).is_some(),
        "C++ Player::AddSpell casts passive talent spell 16462 immediately on learn"
    );
    assert_eq!(parry_pct(&session), 6.0);
    assert!(
        rank1_packets
            .iter()
            .any(|p| packet_has_server_opcode(p, wow_constants::ServerOpcodes::UpdateObject)),
        "learning passive Parry talent must immediately publish SMSG_UPDATE_OBJECT stats"
    );

    // Upgrade Deflection Rank 1/5 -> Rank 5/5 (rank index 4 -> +5% Parry => 10.0%, NOT 11.0%).
    wow_world_spell::handle_learn_talent(&mut session, &talent_tabs, learn_talent_packet(130, 4))
        .await;
    let rank5_packets = drain_sent_packets(&send_rx);
    assert!(
        visible_aura_slot_for_spell(&session, 16_462).is_none(),
        "C++ Player::RemoveSpell must remove prior rank passive aura 16462 on rank upgrade"
    );
    assert!(
        visible_aura_slot_for_spell(&session, 16_466).is_some(),
        "new rank passive aura 16466 must be active after upgrade"
    );
    assert_eq!(parry_pct(&session), 10.0);
    assert!(
        rank5_packets
            .iter()
            .any(|p| packet_has_server_opcode(p, wow_constants::ServerOpcodes::UpdateObject)),
        "upgrading passive Parry talent must publish updated SMSG_UPDATE_OBJECT stats"
    );

    // Reset talents -> owned passive aura 16466 is removed and Parry drops back to 5.0%.
    set_at_login_flags(&mut session, AT_LOGIN_RESET_TALENTS_LIKE_CPP);
    assert!(wow_world_spell::apply_represented_login_talent_reset_if_needed_like_cpp(&mut session));
    let reset_packets = drain_sent_packets(&send_rx);
    assert!(visible_aura_slot_for_spell(&session, 16_466).is_none());
    assert_eq!(parry_pct(&session), 5.0);
    assert!(
        reset_packets
            .iter()
            .any(|p| packet_has_server_opcode(p, wow_constants::ServerOpcodes::UpdateObject)),
        "resetting talents must publish stat recalculation after removing passive auras"
    );
}

#[tokio::test]
async fn learn_passive_dodge_block_crit_armor_talents_update_stats_and_unlearn_keeps_foreign_aura()
{
    let t_dodge = test_talent_entry_like_cpp(201, 0, 61_001);
    let t_block = test_talent_entry_like_cpp(202, 0, 61_002);
    let t_crit = test_talent_entry_like_cpp(203, 0, 61_003);
    let t_armor = test_talent_entry_like_cpp(204, 0, 61_004);
    let foreign_spell_id = 61_005_i32;

    let mut spell_store = crate::selected_spell_fixtures::canonical_spell_store([
        (61_001, 0),
        (61_002, 0),
        (61_003, 0),
        (61_004, 0),
        (61_005, 0),
    ]);
    let mut passive_attrs = [0_u32; 15];
    passive_attrs[0] = wow_data::spell::attributes::SPELL_ATTR0_PASSIVE;
    for (spell_id, aura_type, misc1, amount) in [
        (
            61_001,
            wow_data::spell::aura_types::SPELL_AURA_MOD_DODGE_PERCENT,
            0,
            5,
        ),
        (
            61_002,
            wow_data::spell::aura_types::SPELL_AURA_MOD_BLOCK_PERCENT,
            0,
            5,
        ),
        (
            61_003,
            wow_data::spell::aura_types::SPELL_AURA_MOD_WEAPON_CRIT_PERCENT,
            0,
            5,
        ),
        (
            61_004,
            wow_data::spell::aura_types::SPELL_AURA_MOD_RESISTANCE_PCT,
            1, // SPELL_SCHOOL_MASK_NORMAL (armor)
            10,
        ),
    ] {
        spell_store.insert(
            spell_id,
            make_passive_aura_spell_like_cpp(spell_id, aura_type, misc1, amount),
        );
        spell_store.insert_spell_misc_attributes_like_cpp(spell_id, passive_attrs);
    }
    spell_store.insert(
        foreign_spell_id,
        make_passive_aura_spell_like_cpp(
            foreign_spell_id,
            wow_data::spell::aura_types::SPELL_AURA_MOD_DODGE_PERCENT,
            0,
            2,
        ),
    );

    let (mut session, send_rx, _player_guid, talent_tabs) =
        setup_level80_warrior_talent_stat_session_like_cpp(
            91_302,
            vec![t_dodge, t_block, t_crit, t_armor],
            spell_store,
        );

    let baseline = canonical_effective_combat_stats(&session).expect("baseline stats");
    assert!((baseline.dodge_pct - 4.953_043_5).abs() < 1e-4);
    assert_eq!(baseline.block_pct, 5.0);
    assert!((baseline.crit_pct - 4.933_1).abs() < 1e-4);
    assert_eq!(baseline.armor, 218); // 109 Agility * 2

    for (talent_id, check_label) in [
        (201, "dodge"),
        (202, "block"),
        (203, "crit"),
        (204, "armor"),
    ] {
        wow_world_spell::handle_learn_talent(
            &mut session,
            &talent_tabs,
            learn_talent_packet(talent_id, 0),
        )
        .await;
        let packets = drain_sent_packets(&send_rx);
        assert!(
            packets
                .iter()
                .any(|p| packet_has_server_opcode(p, wow_constants::ServerOpcodes::UpdateObject)),
            "learning passive {check_label} talent must publish SMSG_UPDATE_OBJECT"
        );
    }

    let after = canonical_effective_combat_stats(&session).expect("updated stats");
    assert!((after.dodge_pct - (baseline.dodge_pct + 5.0)).abs() < 1e-4);
    assert_eq!(after.block_pct, 10.0);
    assert!((after.crit_pct - (baseline.crit_pct + 5.0)).abs() < 1e-4);
    assert_eq!(after.armor, 239); // int32(218 * 1.10) = 239

    // Negative check: C++ Player::RemoveSpell calls RemoveOwnedAura(spell_id, GetGUID()),
    // so an aura of `foreign_spell_id` cast by ANOTHER unit is preserved on unlearn.
    let other_caster = ObjectGuid::create_player(1, 99_999);
    wow_world_spell::learn_known_spell_like_cpp(&mut session, foreign_spell_id);
    apply_session_aura(&mut session, foreign_spell_id, other_caster, 30_000, 1)
        .expect("apply foreign caster aura");
    assert!(visible_aura_slot_for_spell(&session, foreign_spell_id).is_some());
    wow_world_spell::remove_known_spell_like_cpp(&mut session, foreign_spell_id);
    assert!(
        visible_aura_slot_for_spell(&session, foreign_spell_id).is_some(),
        "C++ RemoveOwnedAura(spell_id, GetGUID()) must not remove auras cast by another unit"
    );
}
