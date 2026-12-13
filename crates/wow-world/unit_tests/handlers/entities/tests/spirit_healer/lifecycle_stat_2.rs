// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

#[tokio::test]
async fn sickness_missing_planner_catalog_fails_before_aura_or_publication() {
    let (mut session, send_rx, _realm_rx, _port) = logged_in_released_ghost(43_902).await;
    let player_guid = session.player_guid().expect("canonical Player GUID");
    set_loaded_identity(&mut session, 571, 1, 1, 11, 0);
    set_race_sickness_spell(&mut session, SICKNESS_SPELL);
    install_sickness_data(&mut session, SICKNESS_SPELL, None);
    session.catalogs.player_stats = None;
    session.core.with_owned_player_mut_like_cpp(|player| {
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_max_health(500);
        player.unit_mut().set_health(300);
        player.clear_data_changes();
    });
    let effective_before = canonical_effective_combat_stats(&session)
        .expect("canonical effective stats before failed calculation");
    let pending_aura_updates_before = session
        .core
        .with_owned_player_like_cpp(|player| {
            player
                .unit()
                .subsystems()
                .auras
                .visible_auras_to_update
                .clone()
        })
        .expect("canonical Player aura owner");
    let _ = drain_packets(&send_rx);

    let result = session
        .player_aura_application_cx_like_cpp()
        .apply_aura_with_effect_mask_like_cpp(SICKNESS_SPELL, player_guid, 600_000, 0x15, 0x7);

    assert_eq!(
        result,
        Err("Unable to calculate stats for the race-selected sickness aura"),
        "missing PlayerStatsStore cannot silently claim an applied calculation"
    );
    assert_eq!(
        canonical_effective_combat_stats(&session),
        Some(effective_before),
        "failed planning leaves the canonical derived snapshot untouched"
    );
    assert!(visible_sickness_aura(&session, SICKNESS_SPELL).is_empty());
    assert_eq!(
        session
            .core
            .with_owned_player_like_cpp(|player| {
                player
                    .unit()
                    .subsystems()
                    .auras
                    .visible_auras_to_update
                    .clone()
            })
            .expect("canonical Player aura owner"),
        pending_aura_updates_before,
        "a failed sickness plan leaves pre-existing pending Aura updates unchanged"
    );
    let packets = drain_packets(&send_rx);
    assert!(
        packets
            .iter()
            .all(|bytes| packet_opcode(bytes) != ServerOpcodes::AuraUpdate as u16)
    );
    assert!(
        packets
            .iter()
            .all(|bytes| packet_opcode(bytes) != ServerOpcodes::UpdateObject as u16)
    );
}

#[tokio::test]
async fn sickness_replaces_foreign_or_mask_mismatched_application_before_fresh_cast() {
    for (guid, use_foreign_caster, old_mask) in [(43_905, true, 0b111), (43_906, false, 0b001)] {
        let (mut session, _send_rx, _realm_rx, _port) = logged_in_released_ghost(guid).await;
        let player_guid = session.player_guid().expect("canonical Player GUID");
        set_loaded_identity(&mut session, 571, 1, 1, 11, 0);
        set_race_sickness_spell(&mut session, SICKNESS_SPELL);
        install_sickness_data(&mut session, SICKNESS_SPELL, None);
        install_stats_catalog(&mut session, 10);
        let spell_info = session
            .catalogs
            .spell_store()
            .and_then(|store| store.get(SICKNESS_SPELL))
            .cloned()
            .expect("selected sickness SpellInfo");
        let old_caster = if use_foreign_caster {
            ObjectGuid::create_player(1, guid + 100)
        } else {
            player_guid
        };
        let old_provenance = wow_entities::AuraCastProvenanceLikeCpp {
            cast_id: ObjectGuid::create_world_object(
                wow_core::guid::HighGuid::Cast,
                3,
                1,
                571,
                0,
                SICKNESS_SPELL as u32,
                guid + 200,
            ),
            spell_visual_id: 245_039,
            caster_level: None,
        };
        session
            .player_aura_application_cx_like_cpp()
            .apply_resurrection_sickness_aura(
                SICKNESS_SPELL,
                old_caster,
                &spell_info,
                900_000,
                0,
                0x88,
                0,
                Ok((
                    if old_caster == player_guid {
                        0x0011
                    } else {
                        0x0010
                    },
                    old_provenance,
                    0,
                )),
                wow_entities::SpellCastMetadata::default(),
            )
            .expect("install old foreign or mask-mismatched selected Aura");
        let old = visible_sickness_aura(&session, SICKNESS_SPELL);
        assert_eq!(old.len(), 1);
        let old_slot = old[0].slot;
        if old_mask != 0b111 {
            session
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    let auras = &mut player.unit_mut().subsystems_mut().auras;
                    let snapshot = auras
                        .threat_snapshot_like_cpp(old_slot)
                        .cloned()
                        .expect("selected sickness effect snapshot");
                    let effects = snapshot
                        .effects()
                        .iter()
                        .copied()
                        .filter(|(bit, _, _, _)| old_mask & *bit != 0)
                        .collect::<Vec<_>>();
                    for index in 0..3 {
                        let bit = 1_u32 << index;
                        if old_mask & bit == 0 {
                            let applied = wow_entities::AppliedAuraRef::new(
                                SICKNESS_SPELL as u32,
                                old_caster,
                                old_slot,
                                bit,
                            );
                            auras.remove_applied(applied);
                        }
                    }
                    auras.insert_threat_snapshot_like_cpp(
                        old_slot,
                        wow_entities::AuraThreatSnapshotLikeCpp::new(
                            snapshot.interrupt_flags(),
                            effects,
                        ),
                    );
                    let application = auras
                        .runtime_application_mut_like_cpp(old_slot)
                        .expect("selected sickness AuraApplication");
                    application.effect_mask = old_mask;
                    let mut metadata = auras
                        .aura_persistence_metadata(old_slot)
                        .cloned()
                        .expect("selected sickness persistence metadata");
                    metadata.recalculate_mask &= old_mask;
                    metadata
                        .base_amounts
                        .retain(|(index, _)| old_mask & (1_u32 << u32::from(*index)) != 0);
                    assert!(auras.set_aura_persistence_metadata(old_slot, metadata));
                })
                .expect("canonical partial sickness owner");
        }

        let new_provenance = wow_entities::AuraCastProvenanceLikeCpp {
            cast_id: ObjectGuid::create_world_object(
                wow_core::guid::HighGuid::Cast,
                3,
                1,
                571,
                0,
                SICKNESS_SPELL as u32,
                guid + 300,
            ),
            spell_visual_id: 245_039,
            caster_level: None,
        };
        session
            .player_aura_application_cx_like_cpp()
            .apply_resurrection_sickness_aura(
                SICKNESS_SPELL,
                player_guid,
                &spell_info,
                600_000,
                0,
                0x88,
                0,
                Ok((0x0011, new_provenance, 0)),
                wow_entities::SpellCastMetadata::default(),
            )
            .expect("fresh selected application replaces the previous same-spell Aura");

        let current = visible_sickness_aura(&session, SICKNESS_SPELL);
        assert_eq!(current.len(), 1);
        assert_eq!(current[0].slot, old_slot, "removed Aura slot is reused");
        assert_eq!(current[0].caster_guid, player_guid);
        assert_eq!(current[0].effect_mask, 0b111);
        assert_eq!(
            session
                .core
                .with_owned_player_like_cpp(|player| {
                    player
                        .unit()
                        .subsystems()
                        .auras
                        .aura_cast_provenance_like_cpp(current[0].slot)
                })
                .expect("canonical new sickness provenance"),
            new_provenance
        );
        assert_ne!(new_provenance, old_provenance);
    }
}

fn forbidden_stats_calculator(
    _facts: &wow_world_core::session::PlayerStatFacts<'_>,
    _catalogs: &wow_world_core::session::PlayerStatCatalogs<'_>,
    _request: &wow_world_core::session::PlayerStatComputationRequest<'_>,
) -> Option<wow_world_core::session::PlayerStatComputation> {
    panic!("stats calculator must not run for a stale Player owner")
}

#[tokio::test]
async fn sickness_stale_owner_does_not_fall_back_or_mutate_retired_player() {
    let (mut session, send_rx, _realm_rx, _port) = logged_in_released_ghost(43_904).await;
    set_loaded_identity(&mut session, 571, 1, 1, 11, 0);
    set_race_sickness_spell(&mut session, SICKNESS_SPELL);
    install_sickness_data(&mut session, SICKNESS_SPELL, None);
    install_stats_catalog(&mut session, 10);
    let spell_info = session
        .catalogs
        .spell_store()
        .and_then(|store| store.get(SICKNESS_SPELL))
        .cloned()
        .expect("selected sickness SpellInfo");

    let handle = session
        .core
        .player_handle_like_cpp
        .expect("canonical Player owner handle");
    let manager = session
        .core
        .canonical_map_manager
        .clone()
        .expect("canonical map manager");
    let retired = manager
        .lock()
        .unwrap()
        .retire_player_like_cpp(handle)
        .expect("retire canonical Player to make the retained handle stale");
    let effective_before = *retired.effective_combat_stats_like_cpp();
    let vitals_before = (
        retired.unit().data().health,
        retired.unit().data().max_health,
    );
    let aura_count_before = retired
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .len();

    let stats = session.core.player_stats_access_with_fixture_refs_like_cpp(
        &session.catalogs,
        &session.config,
        &session.fixtures.identity.player_race,
        &session.fixtures.identity.player_class,
        &session.fixtures.identity.player_level,
        wow_world_core::session::StatsFixtureRefs::new_like_cpp(
            wow_world_core::session::StatsCombatFixtureRefs::new_like_cpp(
                &mut session.fixtures.combat.player_health_like_cpp,
                &mut session.fixtures.combat.player_max_health_like_cpp,
                &mut session.fixtures.combat.player_alive_like_cpp,
                &mut session.fixtures.combat.represented_player_powers_like_cpp[0],
                &mut session
                    .fixtures
                    .combat
                    .represented_player_max_powers_like_cpp[0],
                &mut session
                    .fixtures
                    .combat
                    .represented_player_base_mana_like_cpp,
            ),
            wow_world_core::session::StatsAuraFixtureRefs::new_like_cpp(
                &session.fixtures.auras.represented_shapeshift_form_like_cpp,
                &session
                    .fixtures
                    .auras
                    .player_aura_authority_complete_like_cpp,
                &session
                    .fixtures
                    .auras
                    .player_spell_hit_aura_authority_tombstoned_like_cpp,
                &session.fixtures.auras.visible_auras,
                &session
                    .fixtures
                    .auras
                    .canonical_threat_aura_snapshots_like_cpp,
            ),
        ),
    );
    let result = stats.calculate_and_apply_stats_for_values(
        forbidden_stats_calculator,
        &wow_world_core::session::PlayerStatComputationRequest::new(None, None),
        wow_world_core::session::PlayerStatApplicationCause::AllStats,
    );

    assert!(result.is_none(), "a stale handle remains unresolved");
    let _ = drain_packets(&send_rx);
    let player_guid = session.player_guid().expect("Player GUID");
    let aura_result = session
        .player_aura_application_cx_like_cpp()
        .apply_resurrection_sickness_aura(
            SICKNESS_SPELL,
            player_guid,
            &spell_info,
            600_000,
            0,
            0x88,
            0,
            Ok((
                0x0011,
                wow_entities::AuraCastProvenanceLikeCpp::default(),
                0,
            )),
            wow_entities::SpellCastMetadata::default(),
        );
    assert!(
        aura_result.is_err(),
        "a stale canonical handle cannot establish selected sickness ownership or fall back to fixtures"
    );
    assert_eq!(
        retired
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .len(),
        aura_count_before
    );
    assert!(
        drain_packets(&send_rx)
            .iter()
            .all(|bytes| packet_opcode(bytes) != ServerOpcodes::AuraUpdate as u16)
    );
    assert_eq!(
        *retired.effective_combat_stats_like_cpp(),
        effective_before,
        "the retired Player's canonical derived snapshot is untouched"
    );
    assert_eq!(
        (
            retired.unit().data().health,
            retired.unit().data().max_health
        ),
        vitals_before,
        "the retired Player's vitals are untouched"
    );
    assert_eq!(session.core.player_handle_like_cpp, Some(handle));
}

#[tokio::test]
async fn lifecycle_stat_total_stat_mask_without_low_bits_is_an_inert_aura_effect() {
    let (mut session, send_rx, _realm_rx, _port) = logged_in_released_ghost(43_903).await;
    let player_guid = session.player_guid().expect("canonical Player GUID");
    let spell_id = 43_903;
    let existing_spells = session.catalogs.spell_store().cloned();
    let mut exact_spell_keys = existing_spells
        .as_deref()
        .map(wow_data::SpellStore::spell_info_keys_in_order_like_cpp)
        .unwrap_or_default();
    exact_spell_keys.push((spell_id as u32, 0));
    let mut spell_store = crate::selected_spell_fixtures::canonical_spell_store(exact_spell_keys);
    if let Some(existing_spells) = existing_spells.as_deref() {
        for info in existing_spells.iter() {
            spell_store.insert(info.spell_id, info.clone());
            if let Some(attributes) =
                existing_spells.misc_attributes_for_exact_difficulty(info.spell_id, 0)
            {
                spell_store.insert_spell_misc_attributes_like_cpp(info.spell_id, attributes);
            }
        }
    }
    spell_store.insert(
        spell_id,
        wow_data::SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(wow_data::spell::aura_types::SPELL_AURA_MOD_TOTAL_STAT_PERCENTAGE),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOD_TOTAL_STAT_PERCENTAGE,
                effect_misc_value_2: 0x80,
                ..Default::default()
            }],
        },
    );
    session.set_spell_store(Arc::new(spell_store));
    let effective_before = canonical_effective_combat_stats(&session)
        .expect("canonical effective stats before inert aura");

    session
        .player_aura_application_cx_like_cpp()
        .apply_aura_with_effect_mask_like_cpp(spell_id, player_guid, 60_000, 0x1, 0x1)
        .expect("miscB with no selected stat bits does not reject the aura");

    assert_eq!(
        canonical_effective_combat_stats(&session),
        Some(effective_before),
        "C++'s 0..MAX_STATS loop selects no stat for this nonzero mask"
    );
    assert_eq!(visible_sickness_aura(&session, spell_id).len(), 1);
    let packets = drain_packets(&send_rx);
    assert!(
        packets
            .iter()
            .any(|bytes| packet_opcode(bytes) == ServerOpcodes::AuraUpdate as u16)
    );
    assert!(
        packets
            .iter()
            .all(|bytes| packet_opcode(bytes) != ServerOpcodes::UpdateObject as u16)
    );
}
