//! Composition wiring order assertions for `world-static-data` loaders in
//! `world-server`'s `app` startup phases (moved alongside `app.rs` under `#1443` S2).

fn combined_app_static_data_sources() -> String {
    [
        include_str!("../app.rs"),
        include_str!("databases.rs"),
        include_str!("static_data_core.rs"),
        include_str!("static_data_items.rs"),
        include_str!("static_data_skills_spells.rs"),
        include_str!("static_data_world.rs"),
    ]
    .join("\n")
}

fn count_adapter_constructions(source: &str, adapter: &str) -> usize {
    let compact: String = source.chars().filter(|ch| !ch.is_whitespace()).collect();
    compact.matches(&format!("{adapter}::new(")).count()
        + compact.matches(&format!("mdb_adapter!({adapter},")).count()
}

#[test]
fn app_composes_one_gossip_adapter_for_startup_and_runtime() {
    let source = combined_app_static_data_sources();
    assert_eq!(
        count_adapter_constructions(&source, "MariaDbGossipCatalogPersistenceAdapterLikeCpp"),
        1
    );
    assert!(source.contains("load_gossip_startup_catalog_like_cpp"));
    assert!(source.contains("gossip_catalog_adapter"));
}

#[test]
fn app_composes_one_adapter_and_keeps_display_before_model() {
    let source = combined_app_static_data_sources();
    assert_eq!(
        count_adapter_constructions(
            &source,
            "MariaDbCreatureDisplayHotfixPersistenceAdapterLikeCpp",
        ),
        1
    );
    let display = source
        .find("load_creature_display_info_store_like_cpp")
        .unwrap();
    let model = source
        .find("load_creature_model_data_store_like_cpp")
        .unwrap();
    assert!(display < model);
}

#[test]
fn app_composes_one_adapter_at_the_existing_difficulty_publication_point() {
    let source = combined_app_static_data_sources();
    assert_eq!(
        count_adapter_constructions(&source, "MariaDbDifficultyHotfixPersistenceAdapterLikeCpp"),
        1
    );
    assert_eq!(source.matches("load_difficulty_store_like_cpp").count(), 1);
}

#[test]
fn app_composes_one_adapter_after_local_db2_and_before_ordered_stages() {
    let source = combined_app_static_data_sources();
    assert_eq!(
        count_adapter_constructions(
            &source,
            "MariaDbHotfixDeliveryMetadataPersistenceAdapterLikeCpp",
        ),
        1
    );
    let removals = source.find("load_db2_hotfix_removals_like_cpp").unwrap();
    let local_db2 = source.find("build_hotfix_blob_cache").unwrap();
    let staged_sql = source
        .find("load_hotfix_delivery_metadata_like_cpp")
        .unwrap();
    assert!(removals < local_db2);
    assert!(local_db2 < staged_sql);
}

#[test]
fn app_composes_one_adapter_at_the_existing_player_stats_stage() {
    let source = combined_app_static_data_sources();
    assert_eq!(
        count_adapter_constructions(&source, "MariaDbPlayerBaseStatsPersistenceAdapterLikeCpp"),
        1
    );
    assert_eq!(source.matches("load_player_base_stats_like_cpp").count(), 1);
}

#[test]
fn app_composes_one_adapter_and_keeps_the_three_existing_publication_points() {
    let source = combined_app_static_data_sources();
    assert_eq!(
        count_adapter_constructions(
            &source,
            "MariaDbPlayerCreationCatalogPersistenceAdapterLikeCpp",
        ),
        1
    );
    let base = source
        .find("load_player_create_info_store_like_cpp")
        .unwrap();
    let cast = source
        .find("load_player_create_cast_spell_store_like_cpp")
        .unwrap();
    let custom = source
        .find("load_player_create_custom_spell_store_like_cpp")
        .unwrap();
    assert!(base < cast && cast < custom);
}

#[test]
fn app_keeps_fishing_before_skill_tiers_with_one_adapter() {
    let source = combined_app_static_data_sources();
    assert_eq!(
        count_adapter_constructions(&source, "MariaDbSkillWorldRulesPersistenceAdapterLikeCpp"),
        1
    );
    let fishing = source
        .find("load_fishing_base_skill_store_like_cpp")
        .expect("fishing skill rules must remain composed");
    let tiers = source
        .find("load_skill_tiers_store_like_cpp")
        .expect("skill tiers must remain composed");
    assert!(fishing < tiers);
}
