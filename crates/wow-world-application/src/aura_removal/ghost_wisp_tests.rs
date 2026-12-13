// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for `aura_removal::ghost_wisp`.

use super::*;

struct FixedModelSelection {
    other_gender: bool,
}

impl wow_data::CreatureModelSelectionRandomLikeCpp for FixedModelSelection {
    fn weighted_model_roll_like_cpp(&mut self, _total_weight: f32) -> f32 {
        0.0
    }

    fn other_gender_roll_zero_like_cpp(&mut self) -> bool {
        self.other_gender
    }
}

#[test]
fn transform_display_uses_choose_display_id_without_gender_substitution() {
    let template = wow_data::CreatureTemplateLifecycleRecordLikeCpp {
        entry: 12_861,
        models: vec![wow_data::CreatureTemplateLifecycleModelLikeCpp {
            creature_display_id: 1_825,
            display_scale: 1.0,
            probability: 100.0,
        }],
        ..Default::default()
    };
    let model_info = wow_data::CreatureModelInfoStoreLikeCpp::from_entries([
        wow_data::CreatureModelInfoLikeCpp {
            display_id: 1_825,
            bounding_radius: 0.5,
            combat_reach: 1.5,
            display_id_other_gender: 1_826,
            is_trigger: false,
        },
        wow_data::CreatureModelInfoLikeCpp {
            display_id: 1_826,
            bounding_radius: 0.5,
            combat_reach: 1.5,
            display_id_other_gender: 0,
            is_trigger: false,
        },
    ]);
    let mut random = FixedModelSelection { other_gender: true };

    assert_eq!(
        choose_transform_template_display(&template, &model_info, &mut random),
        Some(1_825),
        "ObjectMgr::ChooseDisplayId does not apply spawn gender randomization"
    );
}

#[test]
fn transform_effect_snapshot_field_is_a_mask_not_an_index() {
    let mut snapshot = wow_entities::AuraSubsystem::default();
    snapshot.insert_threat_snapshot_like_cpp(
        0,
        wow_entities::AuraThreatSnapshotLikeCpp::new(
            [0, 0],
            vec![(
                0b100,
                wow_data::spell::aura_types::SPELL_AURA_TRANSFORM,
                0,
                12_861,
            )],
        ),
    );
    let aura = AuraApplicationLikeCpp {
        spell_id: WISP_SPELL,
        difficulty_id: 0,
        caster_guid: wow_core::ObjectGuid::EMPTY,
        slot: 0,
        duration_total: -1,
        duration_remaining: -1,
        stack_count: 1,
        aura_flags: 0,
        effect_mask: 0b111,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: std::time::Instant::now(),
    };

    assert_eq!(transform_misc_value(&snapshot, &aura), Some(12_861));
}

#[test]
fn transform_display_falls_back_to_first_invisible_model_when_no_random_model_exists() {
    let template = wow_data::CreatureTemplateLifecycleRecordLikeCpp::default();
    let model_info = wow_data::CreatureModelInfoStoreLikeCpp::from_entries([]);
    let mut random = FixedModelSelection {
        other_gender: false,
    };

    assert_eq!(
        choose_transform_template_display(&template, &model_info, &mut random),
        Some(wow_data::creature::DEFAULT_INVISIBLE_CREATURE_DISPLAY_ID_LIKE_CPP)
    );
}
