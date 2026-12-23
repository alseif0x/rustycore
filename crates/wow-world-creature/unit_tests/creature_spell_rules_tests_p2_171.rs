// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.171 creature-spell `SpellTargetRestrictions` and
//! `SpellCastingRequirements` live evaluation tests.

use super::*;

#[test]
fn p2_171_creature_spell_target_restrictions_creature_type_shapeshift_ignore_and_targets() {
    use wow_data::character_progression::{ChrRacesEntry, ChrRacesStore};
    use wow_data::spell_db2::{SpellShapeshiftFormEntry, SpellShapeshiftFormStore};

    const SPELL_ID: u32 = 71_100;
    const BEAST_CREATURE_TYPE_MASK: i16 = 1 << 0; // CREATURE_TYPE_BEAST (1) -> bit 0
    const TARGET_FLAG_UNIT_ALLY: i32 = 0x0000_0100;

    let mut config = p2_164_spell_config(SPELL_ID);
    config.spell_target_restrictions_store = Some(Arc::new(
        wow_data::SpellTargetRestrictionsStore::from_entries([
            wow_data::SpellTargetRestrictionsEntry {
                id: 1,
                difficulty_id: 0,
                cone_degrees: 0.0,
                max_targets: 0,
                max_target_level: 0,
                target_creature_type: BEAST_CREATURE_TYPE_MASK,
                targets: 0x0000_0002,
                width: 0.0,
                spell_id: SPELL_ID,
            },
        ]),
    ));

    // Without chr_races_store, creature-type restriction stays fail-closed.
    let (mut mgr_no_races, _, _) = spawn_p2_164_combat_pair(
        71_001,
        71_002,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    let out_no_races = run_p2_164_spell_tick(&mut mgr_no_races, &config);
    assert_eq!(out_no_races.spell_effects_unrepresented, 1);
    assert_eq!(out_no_races.casts_ready, 0);

    // Install ChrRaces (race 1 = Humanoid -> creature_type 7) and SpellShapeshiftForm (form 1 = Cat -> Beast 1).
    config.chr_races_store = Some(Arc::new(ChrRacesStore::from_entries([ChrRacesEntry {
        id: 1,
        client_prefix: "Hu".to_string(),
        client_file_string: "Human".to_string(),
        name: "Human".to_string(),
        flags: 0,
        male_display_id: 49,
        female_display_id: 50,
        high_res_male_display_id: 0,
        high_res_female_display_id: 0,
        res_sickness_spell_id: 15007,
        splash_sound_id: 0,
        create_screen_file_data_id: 0,
        select_screen_file_data_id: 0,
        low_res_screen_file_data_id: 0,
        altered_form_start_visual_kit_id: [0; 3],
        altered_form_finish_visual_kit_id: [0; 3],
        heritage_armor_achievement_id: 0,
        starting_level: 1,
        ui_display_order: 0,
        playable_race_bit: 0,
        female_skeleton_file_data_id: 0,
        male_skeleton_file_data_id: 0,
        helmet_anim_scaling_race_id: 0,
        transmogrify_disabled_slot_mask: 0,
        faction_id: 1,
        cinematic_sequence_id: 0,
        base_language: 7,
        creature_type: 7, // Humanoid
        alliance: 0,
        race_related: 0,
        unaltered_visual_race_id: 0,
        default_class_id: 1,
        neutral_race_id: 0,
    }])));
    config.spell_shapeshift_form_store = Some(Arc::new(SpellShapeshiftFormStore::from_entries([
        SpellShapeshiftFormEntry {
            id: 1, // CatForm
            name: "Cat Form".to_string(),
            creature_type: 1, // Beast
            flags: 0,
            attack_icon_file_id: 0,
            bonus_action_bar: 0,
            combat_round_time: 1000,
            damage_variance: 0.0,
            mount_type_id: 0,
            creature_display_id: [0; 4],
            preset_spell_id: [0; 8],
        },
    ])));

    // Unshifted Humanoid player: rejected by Beast-only spell.
    let (mut mgr_humanoid, _, p_guid) = spawn_p2_164_combat_pair(
        71_003,
        71_004,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    mgr_humanoid
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(p_guid)
        .unwrap()
        .unit_mut()
        .set_race(1);
    let out_humanoid = run_p2_164_spell_tick(&mut mgr_humanoid, &config);
    assert_eq!(out_humanoid.spell_effects_unrepresented, 0);
    assert_eq!(out_humanoid.canonical_cast_target_rejections, 1);
    assert_eq!(out_humanoid.casts_ready, 0);

    // Same player shifted into Cat Form (Beast): admitted!
    let (mut mgr_cat, _, p_cat_guid) = spawn_p2_164_combat_pair(
        71_005,
        71_006,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    {
        let p = mgr_cat
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(p_cat_guid)
            .unwrap();
        p.unit_mut().set_race(1);
        p.unit_mut()
            .set_shapeshift_form_like_cpp(wow_constants::ShapeShiftForm::CatForm);
    }
    let out_cat = run_p2_164_spell_tick(&mut mgr_cat, &config);
    assert_eq!(out_cat.spell_effects_unrepresented, 0);
    assert_eq!(out_cat.canonical_cast_target_rejections, 0);
    assert_eq!(out_cat.casts_ready, 1);

    // Unshifted Humanoid carrying SPELL_AURA_IGNORE_SPELL_CREATURE_TYPE_REQUIREMENTS: admitted!
    let (mut mgr_ignore, _, p_ign_guid) = spawn_p2_164_combat_pair(
        71_007,
        71_008,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    {
        let p = mgr_ignore
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(p_ign_guid)
            .unwrap();
        p.unit_mut().set_race(1);
        let _ = p
            .unit_mut()
            .subsystems_mut()
            .auras
            .add_self_cast_addon_aura_application_with_effects_slot_like_cpp(
                71_999,
                p_ign_guid,
                1,
                0x100,
                &[wow_entities::CreatureAddonAuraEffectLikeCpp {
                    aura_type:
                        wow_data::spell::aura_types::SPELL_AURA_IGNORE_SPELL_CREATURE_TYPE_REQUIREMENTS,
                    amount: 0,
                    misc_value: 0,
                    effect_index: 0,
                }],
            );
    }
    let out_ignore = run_p2_164_spell_tick(&mut mgr_ignore, &config);
    assert_eq!(out_ignore.spell_effects_unrepresented, 0);
    assert_eq!(out_ignore.canonical_cast_target_rejections, 0);
    assert_eq!(
        out_ignore.casts_ready + out_ignore.spell_hit_results_unrepresented,
        1,
        "victim with SPELL_AURA_IGNORE_SPELL_CREATURE_TYPE_REQUIREMENTS must pass CheckTargetCreatureType: out_ignore={out_ignore:?}"
    );

    // TARGET_FLAG_UNIT_ALLY on a living hostile enemy player is rejected live (not unrepresented).
    let mut ally_config = config.clone();
    ally_config.spell_target_restrictions_store = Some(Arc::new(
        wow_data::SpellTargetRestrictionsStore::from_entries([
            wow_data::SpellTargetRestrictionsEntry {
                id: 2,
                difficulty_id: 0,
                cone_degrees: 0.0,
                max_targets: 0,
                max_target_level: 0,
                target_creature_type: 0,
                targets: TARGET_FLAG_UNIT_ALLY,
                width: 0.0,
                spell_id: SPELL_ID,
            },
        ]),
    ));
    let (mut mgr_ally, _, _) = spawn_p2_164_combat_pair(
        71_009,
        71_010,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    let out_ally = run_p2_164_spell_tick(&mut mgr_ally, &ally_config);
    assert_eq!(out_ally.spell_effects_unrepresented, 0);
    assert_eq!(out_ally.canonical_cast_target_rejections, 1);
    assert_eq!(out_ally.casts_ready, 0);
}

#[test]
fn p2_171_creature_spell_casting_requirements_required_area_and_spell_focus_aura() {
    const AREA_SPELL_ID: u32 = 71_200;
    const FOCUS_SPELL_ID: u32 = 71_201;

    let mut area_config = p2_164_spell_config(AREA_SPELL_ID);
    area_config.area_table_store = Some(Arc::new(
        wow_data::AreaTableStore::from_entries([
            wow_data::AreaTableEntry {
                id: 12,
                continent_id: 0,
                parent_area_id: 0,
                area_bit: 1,
                exploration_level: 1,
                mount_flags: 0,
                flags: 0,
            },
            wow_data::AreaTableEntry {
                id: 1201,
                continent_id: 0,
                parent_area_id: 12,
                area_bit: 2,
                exploration_level: 1,
                mount_flags: 0,
                flags: 0,
            },
            wow_data::AreaTableEntry {
                id: 99,
                continent_id: 0,
                parent_area_id: 0,
                area_bit: 3,
                exploration_level: 1,
                mount_flags: 0,
                flags: 0,
            },
        ])
        .with_area_group_members_like_cpp([(50, 12)]),
    ));
    area_config.spell_casting_requirements_store = Some(Arc::new(
        wow_data::SpellCastingRequirementsStore::from_entries([
            wow_data::SpellCastingRequirementsEntry {
                id: 1,
                spell_id: AREA_SPELL_ID as i32,
                facing_caster_flags: 0,
                min_faction_id: 0,
                min_reputation: 0,
                required_areas_id: 50,
                required_aura_vision: 0,
                requires_spell_focus: 0,
            },
        ]),
    ));

    // Area 99 is outside AreaGroup 50 -> rejected cleanly (not unrepresented).
    let (mut mgr_outside, c_outside, _) = spawn_p2_164_combat_pair(
        71_020,
        71_021,
        "CombatAI",
        AREA_SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    mgr_outside
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(c_outside, |c| {
            c.unit_mut().world_mut().set_zone_and_area(99, 99);
        });
    let out_outside = run_p2_164_spell_tick(&mut mgr_outside, &area_config);
    assert_eq!(out_outside.spell_casting_requirements_unrepresented, 0);
    assert_eq!(out_outside.casts_ready, 0);

    // Area 1201 is a child of area 12 (member of AreaGroup 50) -> admitted via parent walk!
    let (mut mgr_inside, c_inside, _) = spawn_p2_164_combat_pair(
        71_022,
        71_023,
        "CombatAI",
        AREA_SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    mgr_inside
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(c_inside, |c| {
            c.unit_mut().world_mut().set_zone_and_area(12, 1201);
        });
    let out_inside = run_p2_164_spell_tick(&mut mgr_inside, &area_config);
    assert_eq!(out_inside.spell_casting_requirements_unrepresented, 0);
    assert_eq!(out_inside.casts_ready, 1);

    // Unknown area_id (0) stays fail-closed.
    let (mut mgr_unknown_area, _, _) = spawn_p2_164_combat_pair(
        71_024,
        71_025,
        "CombatAI",
        AREA_SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    let out_unknown_area = run_p2_164_spell_tick(&mut mgr_unknown_area, &area_config);
    assert_eq!(out_unknown_area.spell_casting_requirements_unrepresented, 1);
    assert_eq!(out_unknown_area.casts_ready, 0);

    // RequiresSpellFocus (181): fail-closed without aura, admitted with SPELL_AURA_PROVIDE_SPELL_FOCUS(181).
    let mut focus_config = p2_164_spell_config(FOCUS_SPELL_ID);
    let mut focus_spell = creature_ai_test_spell_info_like_cpp(FOCUS_SPELL_ID as i32, 6, 0);
    focus_spell.requires_spell_focus = 181;
    Arc::get_mut(focus_config.spell_store.as_mut().unwrap())
        .unwrap()
        .insert(FOCUS_SPELL_ID as i32, focus_spell);
    focus_config.spell_casting_requirements_store = Some(Arc::new(
        wow_data::SpellCastingRequirementsStore::from_entries([
            wow_data::SpellCastingRequirementsEntry {
                id: 2,
                spell_id: FOCUS_SPELL_ID as i32,
                facing_caster_flags: 0,
                min_faction_id: 0,
                min_reputation: 0,
                required_areas_id: 0,
                required_aura_vision: 0,
                requires_spell_focus: 181,
            },
        ]),
    ));
    let (mut mgr_no_focus, _, _) = spawn_p2_164_combat_pair(
        71_026,
        71_027,
        "CombatAI",
        FOCUS_SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    let out_no_focus = run_p2_164_spell_tick(&mut mgr_no_focus, &focus_config);
    // P2.183: nearby SpellFocus GO scan is now represented, so missing focus rejects cleanly.
    assert_eq!(out_no_focus.spell_casting_requirements_unrepresented, 0);
    assert_eq!(out_no_focus.casts_ready, 0);

    let (mut mgr_focus, c_focus, _) = spawn_p2_164_combat_pair(
        71_028,
        71_029,
        "CombatAI",
        FOCUS_SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    mgr_focus
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(c_focus, |c| {
            let _ = c
                .unit_mut()
                .subsystems_mut()
                .auras
                .add_self_cast_addon_aura_application_with_effects_slot_like_cpp(
                    71_888,
                    c_focus,
                    1,
                    0x100,
                    &[wow_entities::CreatureAddonAuraEffectLikeCpp {
                        aura_type: wow_data::spell::aura_types::SPELL_AURA_PROVIDE_SPELL_FOCUS,
                        amount: 0,
                        misc_value: 181,
                        effect_index: 0,
                    }],
                );
        });
    let out_focus = run_p2_164_spell_tick(&mut mgr_focus, &focus_config);
    assert_eq!(out_focus.spell_casting_requirements_unrepresented, 0);
    assert_eq!(
        out_focus.casts_ready + out_focus.spell_hit_results_unrepresented,
        1,
        "caster with SPELL_AURA_PROVIDE_SPELL_FOCUS(181) must clear RequiresSpellFocus: out_focus={out_focus:?}"
    );
}
