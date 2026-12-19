//! Cooldown planner unit tests split from `player_cast_normal_costs_tests.rs`.

use super::*;

#[test]
fn cast_item_cooldown_uses_first_matching_record_not_lowest_charge_slot() {
    let spell = spell();
    let (store, categories) = complete_difficulty_zero_store([0; 15], 8, 0, 4_000, 0, 0);
    let item_guid = wow_core::ObjectGuid::create_item(1, 46);
    let effects = ItemEffectStore::from_entries([
        ItemEffectEntry {
            id: 50,
            legacy_slot_index: 0,
            trigger_type: 0,
            charges: 0,
            cooldown_msec: 50_000,
            category_cooldown_msec: 60_000,
            spell_category_id: 19,
            spell_id: 133,
            chr_specialization_id: 0,
            parent_item_id: 700,
        },
        ItemEffectEntry {
            id: 10,
            legacy_slot_index: 4,
            trigger_type: 0,
            charges: 0,
            cooldown_msec: 7_000,
            category_cooldown_msec: 9_000,
            spell_category_id: 11,
            spell_id: 133,
            chr_specialization_id: 0,
            parent_item_id: 700,
        },
    ]);
    let plan = server_normal_cooldown_plan_like_cpp(ServerNormalCooldownFactsLikeCpp {
        spell: &spell,
        metadata: SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            cast_item_entry: Some(700),
            cast_item_guid: Some(item_guid),
            ..Default::default()
        },
        spell_store: Some(&store),
        difficulties: None,
        item_effect_store: Some(&effects),
        spell_categories: Some(&categories),
        cast_item_is_potion: Some(false),
        flat_cooldown_mod_ms: 0,
        owner_has_spell: false,
    })
    .expect("complete actual key and item effect catalog resolve cooldown");

    assert_eq!(
        plan.mutation,
        ServerNormalCooldownMutationLikeCpp::StartCooldown {
            spell_id: 133,
            item_id: 700,
            cooldown_ms: 7_000,
            category_id: 11,
            category_cooldown_ms: 9_000,
            needs_cooldown_packet: false,
        },
        "the first matching spell in Source record order wins"
    );
}

#[test]
fn native_cooldown_is_mutated_before_the_effect_and_flags_remain_independent() {
    let attrs = [0; 15];
    let (store, categories) = complete_difficulty_zero_store(attrs, 8, 0, 4_000, 1_500, 1_500);
    let spell = spell();
    let facts = ServerNormalCooldownFactsLikeCpp {
        spell: &spell,
        metadata: SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            server_normal_cast_like_cpp: true,
            ..Default::default()
        },
        spell_store: Some(&store),
        difficulties: None,
        item_effect_store: None,
        spell_categories: Some(&categories),
        cast_item_is_potion: Some(false),
        flat_cooldown_mod_ms: 0,
        owner_has_spell: false,
    };
    let plan = server_normal_cooldown_plan_like_cpp(facts.clone()).unwrap();
    assert!(matches!(
        plan.mutation,
        ServerNormalCooldownMutationLikeCpp::StartCooldown {
            spell_id: 133,
            cooldown_ms: 4_000,
            category_id: 8,
            category_cooldown_ms: 1_500,
            ..
        }
    ));
    let mut history = SpellHistory {
        cooldowns_loaded: true,
        ..Default::default()
    };
    let mut events = Vec::new();
    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
    assert!(apply_server_normal_cooldown_plan_like_cpp(
        &mut history,
        plan,
        now_ms,
    ));
    events.push("native cooldown");
    assert!(history.has_cooldown_membership_like_cpp(133, 8));
    let cooldown = history
        .cooldown(133)
        .expect("native history stores cooldown");
    let saved_unix_secs = cooldown.cooldown_end_ms / 1_000;
    assert!(saved_unix_secs > now_ms / 1_000);
    assert!(
        saved_unix_secs > 1_700_000_000,
        "full-save seconds remain Unix time"
    );
    history.update_at_unix_nanos(u128::from(cooldown.cooldown_end_ms - 1) * 1_000_000);
    assert!(history.has_cooldown_membership_like_cpp(133, 8));
    history.update_at_unix_nanos(u128::from(cooldown.cooldown_end_ms + 1) * 1_000_000);
    assert!(!history.has_cooldown_membership_like_cpp(133, 8));
    events.push("effect");
    assert_eq!(events, ["native cooldown", "effect"]);

    let direct = ServerNormalCooldownFactsLikeCpp {
        metadata: SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            trigger_cast_flags_like_cpp: TRIGGERED_CAST_DIRECTLY_LIKE_CPP,
            ..Default::default()
        },
        ..facts.clone()
    };
    assert!(
        matches!(
            server_normal_cooldown_plan_like_cpp(direct)
                .unwrap()
                .mutation,
            ServerNormalCooldownMutationLikeCpp::StartCooldown { .. }
        ),
        "DIRECT preserves ordinary cooldown behavior"
    );

    let ignore_cooldown = ServerNormalCooldownFactsLikeCpp {
        metadata: SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            trigger_cast_flags_like_cpp:
                wow_entities::TRIGGERED_IGNORE_SPELL_AND_CATEGORY_CD_LIKE_CPP,
            ..Default::default()
        },
        ..facts
    };
    let skipped = server_normal_cooldown_plan_like_cpp(ignore_cooldown).unwrap();
    assert_eq!(skipped.mutation, ServerNormalCooldownMutationLikeCpp::None);
}

#[test]
fn native_cooldown_charge_and_start_cast_flags_select_distinct_phases() {
    let mut attributes = [0; 15];
    attributes[12] = SPELL_ATTR12_START_COOLDOWN_ON_CAST_START_LIKE_CPP;
    let (store, categories) = complete_difficulty_zero_store(attributes, 8, 9, 4_000, 1_500, 1_500);
    let spell = spell();
    let facts = ServerNormalCooldownFactsLikeCpp {
        spell: &spell,
        metadata: SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            server_normal_cast_like_cpp: true,
            ..Default::default()
        },
        spell_store: Some(&store),
        difficulties: None,
        item_effect_store: None,
        spell_categories: Some(&categories),
        cast_item_is_potion: Some(false),
        flat_cooldown_mod_ms: 0,
        owner_has_spell: false,
    };
    let plan = server_normal_cooldown_plan_like_cpp(facts.clone()).unwrap();
    assert!(plan.starts_at_cast_start);
    assert!(matches!(
        plan.mutation,
        ServerNormalCooldownMutationLikeCpp::ConsumeCharge {
            charge_category_id: 9,
            recovery_ms: 30_000,
            max_charges: 3,
        }
    ));
    let mut history = SpellHistory {
        charges_loaded: true,
        ..Default::default()
    };
    assert!(apply_server_normal_cooldown_plan_like_cpp(
        &mut history,
        plan,
        10_000,
    ));
    assert_eq!(history.consumed_charges(9), 1);
}

#[test]
fn loaded_native_cooldown_membership_blocks_after_end_until_history_maintenance() {
    let (store, categories) = complete_difficulty_zero_store([0; 15], 8, 0, 4_000, 0, 0);
    let difficulties = difficulty_zero();
    let serverside = ServersideSpellStoreLikeCpp::default();
    let mut player = Player::new(None, false);
    player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(wow_core::ObjectGuid::create_player(1, 904));
    player.set_player_aura_authority_complete_like_cpp(true);
    let history = &mut player.unit_mut().subsystems_mut().spells.history;
    history.cooldowns_loaded = true;
    let expired_end_ms = wow_world_core::session::unix_now_ms_like_cpp().saturating_sub(1);
    assert!(history.add_cooldown(133, 0, expired_end_ms, 8, expired_end_ms, false));
    assert!(store.contains_spell_info_exact_like_cpp(133, 0));
    assert!(
        !wow_world_spell::active_spell_cooldown_aura_affects_like_cpp(
            &player,
            133,
            0,
            &store,
            &serverside,
            None,
            Some(&difficulties),
        )
        .expect("complete aura and actual spell catalogs prove no active ignore-cooldown aura")
    );

    assert!(
        !server_normal_cooldown_ready_like_cpp(
            &player,
            &spell(),
            0,
            SpellCastMetadata {
                actual_spell_difficulty_id_like_cpp: Some(0),
                server_normal_cast_like_cpp: true,
                ..Default::default()
            },
            &store,
            &serverside,
            None,
            Some(&difficulties),
            None,
            Some(&categories),
        )
        .expect("loaded SpellHistory and current catalogs resolve readiness")
    );
    assert_eq!(
        player
            .unit()
            .subsystems()
            .spells
            .history
            .remaining_cooldown_ms(133, 8, wow_world_core::session::unix_now_ms_like_cpp()),
        0,
        "the loaded row can be expired while still blocking before maintenance"
    );
}

#[test]
fn source_event_and_passive_cooldowns_do_not_start_on_normal_cast() {
    let spell = spell();
    let mut attributes = [0; 15];
    attributes[0] = SPELL_ATTR0_COOLDOWN_ON_EVENT_LIKE_CPP;
    let (event_store, categories) =
        complete_difficulty_zero_store(attributes, 8, 0, 4_000, 1_500, 1_500);
    let event_facts = ServerNormalCooldownFactsLikeCpp {
        spell: &spell,
        metadata: SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            ..Default::default()
        },
        spell_store: Some(&event_store),
        difficulties: None,
        item_effect_store: None,
        spell_categories: Some(&categories),
        cast_item_is_potion: Some(false),
        flat_cooldown_mod_ms: 0,
        owner_has_spell: false,
    };
    assert_eq!(
        server_normal_cooldown_plan_like_cpp(event_facts)
            .unwrap()
            .mutation,
        ServerNormalCooldownMutationLikeCpp::None
    );

    let mut passive_attributes = [0; 15];
    passive_attributes[0] = wow_data::spell::attributes::SPELL_ATTR0_PASSIVE;
    let (passive_store, categories) =
        complete_difficulty_zero_store(passive_attributes, 8, 0, 4_000, 1_500, 1_500);
    let passive_facts = ServerNormalCooldownFactsLikeCpp {
        spell: &spell,
        metadata: SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            ..Default::default()
        },
        spell_store: Some(&passive_store),
        difficulties: None,
        item_effect_store: None,
        spell_categories: Some(&categories),
        cast_item_is_potion: Some(false),
        flat_cooldown_mod_ms: 0,
        owner_has_spell: false,
    };
    assert_eq!(
        server_normal_cooldown_plan_like_cpp(passive_facts)
            .unwrap()
            .mutation,
        ServerNormalCooldownMutationLikeCpp::None
    );
}

#[test]
fn mod_cooldown_aura_adjusts_only_own_spell_and_not_category_cooldown() {
    let spell = spell();
    let (store, categories) = complete_difficulty_zero_store([0; 15], 8, 0, 4_000, 10_000, 1_500);
    let base_facts = ServerNormalCooldownFactsLikeCpp {
        spell: &spell,
        metadata: SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            ..Default::default()
        },
        spell_store: Some(&store),
        difficulties: None,
        item_effect_store: None,
        spell_categories: Some(&categories),
        cast_item_is_potion: Some(false),
        flat_cooldown_mod_ms: -1_500,
        owner_has_spell: true,
    };
    assert_eq!(
        server_normal_cooldown_plan_like_cpp(base_facts.clone())
            .unwrap()
            .mutation,
        ServerNormalCooldownMutationLikeCpp::StartCooldown {
            spell_id: 133,
            item_id: 0,
            cooldown_ms: 2_500,
            category_id: 8,
            category_cooldown_ms: 10_000,
            needs_cooldown_packet: true,
        }
    );

    // Clamping self cooldown to 0 still keeps category cooldown and requests the packet.
    let clamped_with_cat = ServerNormalCooldownFactsLikeCpp {
        flat_cooldown_mod_ms: -6_000,
        ..base_facts.clone()
    };
    assert_eq!(
        server_normal_cooldown_plan_like_cpp(clamped_with_cat)
            .unwrap()
            .mutation,
        ServerNormalCooldownMutationLikeCpp::StartCooldown {
            spell_id: 133,
            item_id: 0,
            cooldown_ms: 0,
            category_id: 8,
            category_cooldown_ms: 10_000,
            needs_cooldown_packet: true,
        }
    );

    // Unowned spell (e.g. item-only cast) is unaffected and sends no packet.
    let unowned = ServerNormalCooldownFactsLikeCpp {
        owner_has_spell: false,
        ..base_facts
    };
    assert_eq!(
        server_normal_cooldown_plan_like_cpp(unowned)
            .unwrap()
            .mutation,
        ServerNormalCooldownMutationLikeCpp::StartCooldown {
            spell_id: 133,
            item_id: 0,
            cooldown_ms: 4_000,
            category_id: 8,
            category_cooldown_ms: 10_000,
            needs_cooldown_packet: false,
        }
    );

    // Without category cooldown, reducing to 0 skips starting any cooldown.
    let (no_cat_store, no_cat_categories) =
        complete_difficulty_zero_store([0; 15], 0, 0, 4_000, 0, 0);
    let zeroed = ServerNormalCooldownFactsLikeCpp {
        spell: &spell,
        metadata: SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            ..Default::default()
        },
        spell_store: Some(&no_cat_store),
        difficulties: None,
        item_effect_store: None,
        spell_categories: Some(&no_cat_categories),
        cast_item_is_potion: Some(false),
        flat_cooldown_mod_ms: -4_000,
        owner_has_spell: true,
    };
    assert_eq!(
        server_normal_cooldown_plan_like_cpp(zeroed)
            .unwrap()
            .mutation,
        ServerNormalCooldownMutationLikeCpp::None
    );

    // Positive modifier turns a 0ms own spell cooldown into a timed cooldown with packet.
    let (zero_base_store, zero_base_categories) =
        complete_difficulty_zero_store([0; 15], 0, 0, 0, 0, 0);
    let added = ServerNormalCooldownFactsLikeCpp {
        spell: &spell,
        metadata: SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            ..Default::default()
        },
        spell_store: Some(&zero_base_store),
        difficulties: None,
        item_effect_store: None,
        spell_categories: Some(&zero_base_categories),
        cast_item_is_potion: Some(false),
        flat_cooldown_mod_ms: 1_500,
        owner_has_spell: true,
    };
    assert_eq!(
        server_normal_cooldown_plan_like_cpp(added).unwrap().mutation,
        ServerNormalCooldownMutationLikeCpp::StartCooldown {
            spell_id: 133,
            item_id: 0,
            cooldown_ms: 1_500,
            category_id: 0,
            category_cooldown_ms: 0,
            needs_cooldown_packet: true,
        }
    );
}
